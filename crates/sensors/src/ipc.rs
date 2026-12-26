// SPDX-License-Identifier: MIT
//! Internal IPC protocol (`docs/INTERNAL-API.md`) and Unix stream socket server
//! for `azulejo-sensord`.

use std::{
    path::PathBuf,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    config::DeviceCalibration,
    hardware::DiscoveredHardware,
    policy::{
        call_active_from_modem_json, AutoBrightnessPolicy, HapticPattern, Orientation,
        OrientationPolicy, ProximityAction, ProximityPolicy,
    },
};

pub const DEFAULT_RUN_DIR: &str = "/run/azulejo-sensors";
pub const DEFAULT_MODEM_STATE: &str = "/run/azulejo-modem/state.json";
pub const MAX_LINE_BYTES: usize = 1024 * 1024;
pub const MAX_SUBSCRIBERS: usize = 16;

/// Public state snapshot written atomically to `/run/azulejo-sensors/state.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SensorState {
    pub present: bool,
    pub near: bool,
    pub lux: f64,
    pub orientation: Orientation,
    pub auto_brightness: bool,
    pub rotation_lock: bool,
    pub vibrator_available: bool,
}

impl Default for SensorState {
    fn default() -> Self {
        Self {
            present: false,
            near: false,
            lux: 0.0,
            orientation: Orientation::Portrait,
            auto_brightness: true,
            rotation_lock: false,
            vibrator_available: false,
        }
    }
}

/// Reply outcome for a single IPC request.
pub enum Reply {
    Json(Value),
    Subscribe,
}

/// Stateful service combining hardware access, pure policies, and IPC dispatch.
pub struct SensorService {
    pub hardware: DiscoveredHardware,
    pub calibration: DeviceCalibration,
    pub proximity: ProximityPolicy,
    pub auto_brightness: AutoBrightnessPolicy,
    pub orientation: OrientationPolicy,
    pub state: SensorState,
}

impl SensorService {
    pub fn new(hardware: DiscoveredHardware, calibration: DeviceCalibration) -> Self {
        let state = SensorState {
            present: hardware.has_any_sensor(),
            near: false,
            lux: 0.0,
            orientation: Orientation::Portrait,
            auto_brightness: true,
            rotation_lock: false,
            vibrator_available: hardware.vibrator_available(),
        };
        Self {
            hardware,
            calibration,
            proximity: ProximityPolicy::new(),
            auto_brightness: AutoBrightnessPolicy::new(true),
            orientation: OrientationPolicy::new(false),
            state,
        }
    }

    pub fn state_value(&self) -> Value {
        serde_json::to_value(&self.state).unwrap_or_else(|_| json!({}))
    }

    /// Samples sensors, evaluates policies, and applies hardware outputs.
    pub fn poll_sensors(&mut self, modem_state_text: Option<&str>, now: Duration) {
        let call_active = modem_state_text.is_some_and(call_active_from_modem_json);

        if let Some(near) = self.hardware.read_near(&self.calibration) {
            self.state.near = near;
        }
        if let Some(action) = self.proximity.update(call_active, self.state.near, now) {
            match action {
                ProximityAction::BlankNear => self.hardware.set_call_blank(true),
                ProximityAction::UnblankFar => self.hardware.set_call_blank(false),
            }
        }

        if let Some(lux) = self.hardware.read_lux(&self.calibration) {
            // Round to 1 decimal place to avoid noisy state.json rewrites.
            self.state.lux = (lux * 10.0).round() / 10.0;
            if let Some(fraction) = self.auto_brightness.update(lux) {
                let _ = self.hardware.set_backlight_fraction(fraction);
            }
        }

        if let Some((ax, ay, az)) = self.hardware.read_accel(&self.calibration) {
            if let Some(next) = self.orientation.update(ax, ay, az) {
                self.state.orientation = next;
            }
        }
    }

    /// Handles one parsed JSON request according to `docs/INTERNAL-API.md`.
    pub fn handle_request(&mut self, req: &Value, privileged: bool) -> Reply {
        let Some(action) = req.get("action").and_then(Value::as_str) else {
            return Reply::Json(err("Missing action"));
        };
        match action {
            "status" => Reply::Json(ok(self.state_value())),
            "subscribe" => Reply::Subscribe,
            "vibrate" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let Some(name) = req.get("pattern").and_then(Value::as_str) else {
                    return Reply::Json(err("Missing vibration pattern"));
                };
                let Some(pattern) = HapticPattern::parse(name) else {
                    return Reply::Json(err("Unknown vibration pattern (expected tap, notify, ring, or alarm)"));
                };
                match self.hardware.vibrate(pattern) {
                    Ok(()) => Reply::Json(ok(json!({ "pattern": pattern.as_str() }))),
                    Err(e) => Reply::Json(err(&e.to_string())),
                }
            }
            "set-auto-brightness" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let enabled = req
                    .get("enabled")
                    .or_else(|| req.get("on"))
                    .and_then(Value::as_bool);
                let Some(enabled) = enabled else {
                    return Reply::Json(err("Missing boolean 'enabled' field"));
                };
                self.auto_brightness.set_enabled(enabled);
                self.state.auto_brightness = enabled;
                Reply::Json(ok(json!({ "auto_brightness": enabled })))
            }
            "set-rotation-lock" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let locked = req
                    .get("enabled")
                    .or_else(|| req.get("locked"))
                    .or_else(|| req.get("on"))
                    .and_then(Value::as_bool);
                let Some(locked) = locked else {
                    return Reply::Json(err("Missing boolean 'enabled' field"));
                };
                self.orientation.set_rotation_lock(locked);
                self.state.rotation_lock = locked;
                Reply::Json(ok(json!({ "rotation_lock": locked })))
            }
            _ => Reply::Json(err("Unknown action")),
        }
    }
}

fn ok(result: Value) -> Value {
    json!({ "ok": true, "result": result })
}

fn err(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

/// Configuration for running the Unix socket server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub run_dir: PathBuf,
    pub sys_root: PathBuf,
    pub dev_input_root: PathBuf,
    pub config_path: PathBuf,
    pub modem_state_path: PathBuf,
    pub poll_interval: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            run_dir: PathBuf::from(DEFAULT_RUN_DIR),
            sys_root: PathBuf::from("/sys"),
            dev_input_root: PathBuf::from("/dev/input"),
            config_path: PathBuf::from(crate::config::DEFAULT_CONFIG_PATH),
            modem_state_path: PathBuf::from(DEFAULT_MODEM_STATE),
            poll_interval: Duration::from_millis(200),
        }
    }
}

#[cfg(unix)]
pub fn run_server(
    config: ServerConfig,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<()> {
    use std::{
        fs,
        io::{Read, Write},
        os::{
            fd::{AsRawFd, RawFd},
            unix::{
                fs::PermissionsExt,
                net::{UnixListener, UnixStream},
            },
        },
        sync::atomic::Ordering,
        time::Instant,
    };

    use crate::store::replace;

    fs::create_dir_all(&config.run_dir)?;
    fs::set_permissions(&config.run_dir, fs::Permissions::from_mode(0o755))?;

    let state_path = config.run_dir.join("state.json");
    let socket_path = config.run_dir.join("socket");
    let _ = fs::remove_file(&socket_path);

    let calibration = DeviceCalibration::load(&config.config_path);
    let hardware = DiscoveredHardware::discover(&config.sys_root, &config.dev_input_root, &calibration);
    let mut service = SensorService::new(hardware, calibration);

    let listener = UnixListener::bind(&socket_path)?;
    fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o660))?;
    set_socket_group(&socket_path);
    listener.set_nonblocking(true)?;

    let start = Instant::now();
    let mut subscribers: Vec<UnixStream> = Vec::new();
    let mut last_broadcast = String::new();

    // Write initial state.json immediately so clients never see ENOENT after socket bind.
    let mut last_snapshot = service.state_value();
    replace(&state_path, last_snapshot.to_string().as_bytes(), 0o644)?;

    let poll_ms = config.poll_interval.as_millis().clamp(20, 1000) as i32;

    while !stop.load(Ordering::Relaxed) {
        let modem_text = fs::read_to_string(&config.modem_state_path).ok();
        service.poll_sensors(modem_text.as_deref(), start.elapsed());

        let snapshot = service.state_value();
        if snapshot != last_snapshot {
            let _ = replace(&state_path, snapshot.to_string().as_bytes(), 0o644);
            last_snapshot = snapshot;
        }

        if !subscribers.is_empty() {
            let line = json!({ "event": "status", "status": &last_snapshot }).to_string();
            if line != last_broadcast {
                let wire = format!("{line}\n");
                subscribers.retain(|c| (&*c).write_all(wire.as_bytes()).is_ok());
                last_broadcast = line;
            }
        }

        let mut fds: Vec<libc::pollfd> = std::iter::once(listener.as_raw_fd())
            .chain(subscribers.iter().map(AsRawFd::as_raw_fd))
            .map(|fd: RawFd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();

        let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, poll_ms) };
        if rc < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }

        if fds[1..].iter().any(|f| f.revents != 0) {
            subscribers.retain(|c| !matches!((&*c).read(&mut [0u8; 64]), Ok(0)));
        }

        while let Ok((client, _)) = listener.accept() {
            if let Err(e) = handle_client(client, &mut service, &mut subscribers) {
                eprintln!("azulejo-sensord: client error: {}", e.kind());
            }
        }
    }

    let _ = fs::remove_file(&socket_path);
    let _ = fs::remove_file(&state_path);
    Ok(())
}

#[cfg(unix)]
fn handle_client(
    client: std::os::unix::net::UnixStream,
    service: &mut SensorService,
    subscribers: &mut Vec<std::os::unix::net::UnixStream>,
) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Read, Write};

    client.set_nonblocking(false)?;
    client.set_read_timeout(Some(Duration::from_secs(2)))?;
    client.set_write_timeout(Some(Duration::from_secs(2)))?;

    let mut line = String::new();
    BufReader::new((&client).take(MAX_LINE_BYTES as u64)).read_line(&mut line)?;
    let req: Value = match serde_json::from_str(&line) {
        Ok(v) => v,
        Err(_) => {
            return writeln!(&client, "{}", err("Invalid JSON request"));
        }
    };

    let privileged = peer_is_privileged(&client);
    match service.handle_request(&req, privileged) {
        Reply::Json(answer) => writeln!(&client, "{answer}"),
        Reply::Subscribe => {
            if subscribers.len() >= MAX_SUBSCRIBERS {
                return writeln!(&client, "{}", err("Too many subscribers"));
            }
            writeln!(&client, "{}", ok(json!({ "subscribed": true })))?;
            let event = json!({ "event": "status", "status": service.state_value() });
            writeln!(&client, "{event}")?;
            client.set_nonblocking(true)?;
            subscribers.push(client);
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
fn peer_is_privileged(stream: &std::os::unix::net::UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return false;
    }
    let my_uid = unsafe { libc::geteuid() };
    if cred.uid == 0 || cred.uid == my_uid {
        return true;
    }
    // Also allow members of the socket's configured group (default "wheel").
    let group_name = std::env::var("AZULEJO_SENSORS_GROUP").unwrap_or_else(|_| "wheel".into());
    if let Ok(cname) = std::ffi::CString::new(group_name) {
        unsafe {
            let grp = libc::getgrnam(cname.as_ptr());
            if !grp.is_null() && cred.gid == (*grp).gr_gid {
                return true;
            }
        }
    }
    false
}

#[cfg(all(unix, not(target_os = "linux")))]
fn peer_is_privileged(_stream: &std::os::unix::net::UnixStream) -> bool {
    true
}

#[cfg(unix)]
fn set_socket_group(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    let group_name = std::env::var("AZULEJO_SENSORS_GROUP").unwrap_or_else(|_| "wheel".into());
    let (Ok(cname), Ok(cpath)) = (
        std::ffi::CString::new(group_name),
        std::ffi::CString::new(path.as_os_str().as_bytes()),
    ) else {
        return;
    };
    unsafe {
        let grp = libc::getgrnam(cname.as_ptr());
        if !grp.is_null() {
            libc::chown(cpath.as_ptr(), u32::MAX, (*grp).gr_gid);
        }
    }
}
