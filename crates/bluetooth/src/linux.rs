// SPDX-License-Identifier: MIT
//! Linux BlueZ backend talking to `/sys/class/bluetooth` and `bluetoothctl`.

#![cfg(target_os = "linux")]

use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::backend::BluetoothBackend;
use crate::state::{
    classify_device, has_sysfs_adapter, normalize_mac, parse_controller_show, parse_device_info,
    parse_devices_list, BluetoothDevice, BluetoothState,
};

const CMD_TIMEOUT: Duration = Duration::from_secs(10);
const SCAN_TIMEOUT_SECS: &str = "15";

/// Standard Linux BlueZ backend.
///
/// Gracefully reports `present: false` when no `/sys/class/bluetooth/hci*` adapter
/// or `bluetoothctl` binary is available (e.g. inside `systemd-nspawn` or CI).
pub struct LinuxBluezBackend {
    sysfs_dir: PathBuf,
    bluetoothctl: String,
    scan_child: Option<Child>,
    /// Where the owner's last choice of on or off is kept, over a restart.
    kept_power: PathBuf,
    /// Whether that choice was put in place since the start.
    power_restored: bool,
}

impl Default for LinuxBluezBackend {
    fn default() -> Self {
        Self::from_env()
    }
}

impl LinuxBluezBackend {
    pub fn from_env() -> Self {
        let sysfs_dir = env::var_os("AZULEJO_BLUETOOTH_SYSFS")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/sys/class/bluetooth"));
        let bluetoothctl = env::var("AZULEJO_BLUETOOTHCTL")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "bluetoothctl".to_string());
        Self {
            sysfs_dir,
            bluetoothctl,
            scan_child: None,
            kept_power: env::var_os("AZULEJO_BLUETOOTH_STORE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/var/lib/azulejo-bluetooth/power")),
            power_restored: false,
        }
    }

    fn has_adapter(&self) -> bool {
        let Ok(read_dir) = fs::read_dir(&self.sysfs_dir) else {
            return false;
        };
        let entries: Vec<String> = read_dir
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        has_sysfs_adapter(&entries)
    }

    fn reap_scan(&mut self) -> bool {
        if let Some(child) = self.scan_child.as_mut() {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    self.scan_child = None;
                    false
                }
                Ok(None) => true,
            }
        } else {
            false
        }
    }

    fn stop_scan_child(&mut self) {
        if let Some(mut child) = self.scan_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn run_cmd(&self, args: &[&str], timeout: Duration) -> Result<Option<String>, String> {
        let mut child = match Command::new(&self.bluetoothctl)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(format!("Failed to start bluetoothctl: {err}")),
        };

        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => {
                    let output = child
                        .wait_with_output()
                        .map_err(|err| format!("Failed to read bluetoothctl output: {err}"))?;
                    if output.status.success() {
                        return Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()));
                    }
                    return Err("Bluetooth command failed".to_string());
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("Bluetooth command timed out".to_string());
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Failed waiting for bluetoothctl: {err}"));
                }
            }
        }
    }

    fn require_mac(address: &str) -> Result<String, String> {
        normalize_mac(address).ok_or_else(|| "Invalid Bluetooth device address".to_string())
    }
}

impl Drop for LinuxBluezBackend {
    fn drop(&mut self) {
        self.stop_scan_child();
    }
}

impl BluetoothBackend for LinuxBluezBackend {
    fn refresh(&mut self) -> Result<BluetoothState, String> {
        let scanning_local = self.reap_scan();
        if !self.has_adapter() {
            self.stop_scan_child();
            return Ok(BluetoothState::absent());
        }

        let Some(show_out) = self.run_cmd(&["show"], CMD_TIMEOUT)? else {
            return Ok(BluetoothState::absent());
        };
        let mut controller = parse_controller_show(&show_out);
        if !controller.present {
            return Ok(BluetoothState::absent());
        }
        // BlueZ turns every adapter on as it starts, also when the owner had it off.
        if !self.power_restored {
            self.power_restored = true;
            let wanted = match fs::read_to_string(&self.kept_power).as_deref().map(str::trim) {
                Ok("on") => Some(true),
                Ok("off") => Some(false),
                _ => None,
            };
            if let Some(on) = wanted.filter(|on| *on != controller.powered) {
                let arg = if on { "on" } else { "off" };
                if matches!(self.run_cmd(&["power", arg], CMD_TIMEOUT), Ok(Some(_))) {
                    controller.powered = on;
                }
            }
        }

        let mut devices = Vec::new();
        if let Ok(Some(dev_out)) = self.run_cmd(&["devices"], CMD_TIMEOUT) {
            for (address, fallback_name) in parse_devices_list(&dev_out) {
                let parsed = self
                    .run_cmd(&["info", &address], CMD_TIMEOUT)
                    .ok()
                    .flatten()
                    .and_then(|raw| parse_device_info(&address, &raw));
                if let Some(dev) = parsed {
                    devices.push(dev);
                } else {
                    let kind = classify_device(None, &fallback_name, &[]);
                    devices.push(BluetoothDevice {
                        address,
                        name: fallback_name,
                        kind,
                        paired: false,
                        trusted: false,
                        connected: false,
                        battery: None,
                    });
                }
            }
        }

        let mut state = BluetoothState {
            present: true,
            powered: controller.powered,
            discovering: controller.discovering || scanning_local,
            devices,
        };
        state.sort_devices();
        Ok(state)
    }

    fn set_power(&mut self, enabled: bool) -> Result<BluetoothState, String> {
        if !self.has_adapter() {
            return Err("No Bluetooth adapter available".to_string());
        }
        if !enabled {
            self.stop_scan_child();
        }
        let arg = if enabled { "on" } else { "off" };
        match self.run_cmd(&["power", arg], CMD_TIMEOUT)? {
            Some(_) => {
                self.power_restored = true;
                if let Some(dir) = self.kept_power.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                if let Err(err) = fs::write(&self.kept_power, arg) {
                    eprintln!("azulejo-btd: on or off isn't kept for the next start: {err}");
                }
                self.refresh()
            }
            None => Err("Bluetooth service tool is unavailable".to_string()),
        }
    }

    fn set_scan(&mut self, enabled: bool) -> Result<BluetoothState, String> {
        if !self.has_adapter() {
            return Err("No Bluetooth adapter available".to_string());
        }
        if enabled {
            let current = self.refresh()?;
            if !current.present {
                return Err("No Bluetooth adapter available".to_string());
            }
            if !current.powered {
                return Err("Bluetooth adapter is powered off".to_string());
            }
            self.stop_scan_child();
            let child = Command::new(&self.bluetoothctl)
                .args(["--timeout", SCAN_TIMEOUT_SECS, "scan", "on"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|err| format!("Failed to start Bluetooth scan: {err}"))?;
            self.scan_child = Some(child);
            let mut state = self.refresh()?;
            state.discovering = true;
            Ok(state)
        } else {
            self.stop_scan_child();
            let _ = self.run_cmd(&["scan", "off"], CMD_TIMEOUT);
            self.refresh()
        }
    }

    fn pair(&mut self, address: &str) -> Result<BluetoothState, String> {
        let mac = Self::require_mac(address)?;
        if !self.has_adapter() {
            return Err("No Bluetooth adapter available".to_string());
        }
        eprintln!("azulejo-btd: pairing a device");
        // The owner asked for this one. A device that wants a code typed can't be paired yet.
        match self.run_cmd(&["--agent", "NoInputNoOutput", "pair", &mac], Duration::from_secs(20))? {
            Some(_) => {
                let _ = self.run_cmd(&["trust", &mac], CMD_TIMEOUT);
                self.refresh()
            }
            None => Err("Bluetooth service tool is unavailable".to_string()),
        }
    }

    fn connect(&mut self, address: &str) -> Result<BluetoothState, String> {
        let mac = Self::require_mac(address)?;
        if !self.has_adapter() {
            return Err("No Bluetooth adapter available".to_string());
        }
        eprintln!("azulejo-btd: connecting a device");
        match self.run_cmd(&["connect", &mac], Duration::from_secs(15))? {
            Some(_) => self.refresh(),
            None => Err("Bluetooth service tool is unavailable".to_string()),
        }
    }

    fn disconnect(&mut self, address: &str) -> Result<BluetoothState, String> {
        let mac = Self::require_mac(address)?;
        if !self.has_adapter() {
            return Err("No Bluetooth adapter available".to_string());
        }
        eprintln!("azulejo-btd: disconnecting a device");
        match self.run_cmd(&["disconnect", &mac], CMD_TIMEOUT)? {
            Some(_) => self.refresh(),
            None => Err("Bluetooth service tool is unavailable".to_string()),
        }
    }

    fn forget(&mut self, address: &str) -> Result<BluetoothState, String> {
        let mac = Self::require_mac(address)?;
        if !self.has_adapter() {
            return Err("No Bluetooth adapter available".to_string());
        }
        eprintln!("azulejo-btd: removing a device");
        match self.run_cmd(&["remove", &mac], CMD_TIMEOUT)? {
            Some(_) => self.refresh(),
            None => Err("Bluetooth service tool is unavailable".to_string()),
        }
    }
}
