// SPDX-License-Identifier: MIT
//! Pure sans-I/O Bluetooth state model, MAC redaction, and BlueZ output parsers.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// High-level category of a Bluetooth peripheral.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Audio,
    Phone,
    Watch,
    Input,
    #[default]
    Other,
}

/// Known or discovered Bluetooth device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothDevice {
    pub address: String,
    pub name: String,
    #[serde(default)]
    pub kind: DeviceKind,
    #[serde(default)]
    pub paired: bool,
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub connected: bool,
    #[serde(default)]
    pub battery: Option<u8>,
}

/// Public state snapshot exposed via `state.json` and IPC `status`/`subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BluetoothState {
    pub present: bool,
    pub powered: bool,
    pub discovering: bool,
    #[serde(default)]
    pub devices: Vec<BluetoothDevice>,
}

impl BluetoothState {
    /// Returns the safe state when no Bluetooth adapter is present.
    pub fn absent() -> Self {
        Self {
            present: false,
            powered: false,
            discovering: false,
            devices: Vec::new(),
        }
    }

    /// Sorts devices deterministically: connected first, then paired, then by name and address.
    pub fn sort_devices(&mut self) {
        self.devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.paired.cmp(&a.paired))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.address.cmp(&b.address))
        });
    }
}

/// Parsed summary of `bluetoothctl show`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ControllerInfo {
    pub present: bool,
    pub powered: bool,
    pub discovering: bool,
}

/// Strips ANSI CSI escape sequences from terminal tool output.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else if ch != '\r' {
            out.push(ch);
        }
    }
    out
}

/// Validates and normalizes a 48-bit Bluetooth MAC address to uppercase `AA:BB:CC:DD:EE:FF`.
pub fn normalize_mac(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 6 {
        return None;
    }
    for part in &parts {
        if part.len() != 2 || !part.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
    }
    Some(trimmed.to_ascii_uppercase())
}

/// Redacts a Bluetooth MAC address for safe logging without leaking real hardware addresses.
pub fn redact_mac(raw: &str) -> String {
    match normalize_mac(raw) {
        Some(mac) => format!("**:**:**:**:{}", &mac[12..17]),
        None => "<redacted>".to_string(),
    }
}

/// Checks `/sys/class/bluetooth` directory entry names for at least one `hciN` adapter.
pub fn has_sysfs_adapter<S: AsRef<str>>(entries: &[S]) -> bool {
    entries.iter().any(|entry| {
        let name = entry.as_ref();
        name.strip_prefix("hci")
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    })
}

/// Parses `bluetoothctl show` output into adapter presence, power, and discovery state.
pub fn parse_controller_show(raw: &str) -> ControllerInfo {
    let clean = strip_ansi(raw);
    let mut info = ControllerInfo::default();
    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.contains("No default controller available") {
            return ControllerInfo::default();
        }
        if trimmed.starts_with("Controller ") {
            info.present = true;
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("Powered:") {
            info.present = true;
            info.powered = parse_yes_no(val);
        } else if let Some(val) = trimmed.strip_prefix("Discovering:") {
            info.present = true;
            info.discovering = parse_yes_no(val);
        }
    }
    info
}

/// Parses `bluetoothctl devices` output into `(address, display_name)` pairs.
pub fn parse_devices_list(raw: &str) -> Vec<(String, String)> {
    let clean = strip_ansi(raw);
    let mut devices = Vec::new();
    for line in clean.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("Device ") else {
            continue;
        };
        let mut split = rest.splitn(2, ' ');
        let Some(addr_raw) = split.next() else {
            continue;
        };
        let Some(address) = normalize_mac(addr_raw) else {
            continue;
        };
        let name = split
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&address)
            .to_string();
        if !devices.iter().any(|(existing, _)| existing == &address) {
            devices.push((address, name));
        }
    }
    devices
}

/// Parses BlueZ battery percentage formats such as `"0x55 (85)"`, `"85"`, or `"0x55"`.
pub fn parse_battery_percentage(raw: &str) -> Option<u8> {
    let trimmed = raw.trim();
    if let (Some(start), Some(end)) = (trimmed.find('('), trimmed.find(')')) {
        if start < end {
            if let Ok(val) = trimmed[start + 1..end].trim().parse::<u8>() {
                return (val <= 100).then_some(val);
            }
        }
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        let token = hex.split_whitespace().next().unwrap_or("");
        if let Ok(val) = u8::from_str_radix(token, 16) {
            return (val <= 100).then_some(val);
        }
    }
    let token = trimmed.split_whitespace().next().unwrap_or("");
    token.parse::<u8>().ok().filter(|&v| v <= 100)
}

/// Classifies a Bluetooth device using its BlueZ icon, advertised UUIDs, and display name.
pub fn classify_device(icon: Option<&str>, name: &str, uuids: &[&str]) -> DeviceKind {
    if let Some(icon) = icon {
        let icon_l = icon.trim().to_ascii_lowercase();
        if icon_l.starts_with("audio-") || icon_l == "multimedia-player" {
            return DeviceKind::Audio;
        }
        if icon_l == "phone" {
            return DeviceKind::Phone;
        }
        if icon_l.contains("watch") {
            return DeviceKind::Watch;
        }
        if icon_l.starts_with("input-") {
            return DeviceKind::Input;
        }
    }

    for uuid in uuids {
        let u = uuid.to_ascii_lowercase();
        if u.contains("audio sink")
            || u.contains("headset")
            || u.contains("handsfree")
            || u.contains("0000110b")
            || u.contains("00001108")
            || u.contains("0000111e")
        {
            return DeviceKind::Audio;
        }
        if u.contains("human interface") || u.contains("00001124") || u.contains("00001812") {
            return DeviceKind::Input;
        }
    }

    let name_l = name.to_ascii_lowercase();
    if name_l.contains("watch") || name_l.contains("band") {
        DeviceKind::Watch
    } else if name_l.contains("headphone")
        || name_l.contains("headset")
        || name_l.contains("earbud")
        || name_l.contains("buds")
        || name_l.contains("pods")
        || name_l.contains("speaker")
        || name_l.contains("car ")
        || name_l.ends_with(" car")
        || name_l.contains("audio")
    {
        DeviceKind::Audio
    } else if name_l.contains("keyboard")
        || name_l.contains("mouse")
        || name_l.contains("gamepad")
        || name_l.contains("controller")
    {
        DeviceKind::Input
    } else if name_l.contains("phone") {
        DeviceKind::Phone
    } else {
        DeviceKind::Other
    }
}

/// Parses `bluetoothctl info <MAC>` output into a `BluetoothDevice`.
pub fn parse_device_info(address: &str, raw: &str) -> Option<BluetoothDevice> {
    let address = normalize_mac(address)?;
    let clean = strip_ansi(raw);
    if clean.contains("not available") {
        return None;
    }

    let mut name: Option<String> = None;
    let mut alias: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut uuids: Vec<String> = Vec::new();
    let mut paired = false;
    let mut trusted = false;
    let mut connected = false;
    let mut battery = None;
    let mut saw_device_field = false;

    for line in clean.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Device ") {
            saw_device_field = true;
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("Name:") {
            saw_device_field = true;
            let v = val.trim();
            if !v.is_empty() {
                name = Some(v.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("Alias:") {
            saw_device_field = true;
            let v = val.trim();
            if !v.is_empty() {
                alias = Some(v.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("Icon:") {
            saw_device_field = true;
            let v = val.trim();
            if !v.is_empty() {
                icon = Some(v.to_string());
            }
        } else if let Some(val) = trimmed.strip_prefix("UUID:") {
            saw_device_field = true;
            uuids.push(val.trim().to_string());
        } else if let Some(val) = trimmed.strip_prefix("Paired:") {
            saw_device_field = true;
            paired = parse_yes_no(val);
        } else if let Some(val) = trimmed.strip_prefix("Trusted:") {
            saw_device_field = true;
            trusted = parse_yes_no(val);
        } else if let Some(val) = trimmed.strip_prefix("Connected:") {
            saw_device_field = true;
            connected = parse_yes_no(val);
        } else if let Some(val) = trimmed.strip_prefix("Battery Percentage:") {
            saw_device_field = true;
            battery = parse_battery_percentage(val);
        }
    }

    if !saw_device_field {
        return None;
    }

    let display_name = alias.or(name).unwrap_or_else(|| address.clone());
    let uuid_refs: Vec<&str> = uuids.iter().map(String::as_str).collect();
    let kind = classify_device(icon.as_deref(), &display_name, &uuid_refs);

    Some(BluetoothDevice {
        address,
        name: display_name,
        kind,
        paired,
        trusted,
        connected,
        battery,
    })
}

fn parse_yes_no(val: &str) -> bool {
    matches!(val.trim().to_ascii_lowercase().as_str(), "yes" | "true" | "1")
}

/// Atomically writes `state.json` to `path` via a sibling temporary file and rename.
///
/// Everybody can read that file, so it says nothing of the devices but how many are connected:
/// names and addresses are only told over the socket.
pub fn write_state_atomic(path: &Path, state: &BluetoothState) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let public = serde_json::json!({
        "present": state.present,
        "powered": state.powered,
        "discovering": state.discovering,
        "connected": state.devices.iter().filter(|d| d.connected).count(),
    });
    let bytes = serde_json::to_vec_pretty(&public)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    let mut file = fs::File::create(&tmp_path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp_path, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_normalization_and_redaction_never_leak_full_address() {
        assert_eq!(
            normalize_mac("aa:bb:cc:dd:ee:ff"),
            Some("AA:BB:CC:DD:EE:FF".to_string())
        );
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE"), None);
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE:GG"), None);
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE:FF; rm -rf /"), None);

        let redacted = redact_mac("aa:bb:cc:dd:ee:ff");
        assert_eq!(redacted, "**:**:**:**:EE:FF");
        assert!(!redacted.contains("AA:BB"));
        assert_eq!(redact_mac("not-a-mac"), "<redacted>");
    }

    #[test]
    fn sysfs_adapter_detection_matches_hci_nodes_only() {
        assert!(!has_sysfs_adapter::<&str>(&[]));
        assert!(!has_sysfs_adapter(&["README", "hci", "hci0:12"]));
        assert!(has_sysfs_adapter(&["hci0"]));
        assert!(has_sysfs_adapter(&["other", "hci1"]));
    }

    #[test]
    fn parses_controller_show_present_and_absent() {
        let missing = "No default controller available\n";
        assert_eq!(parse_controller_show(missing), ControllerInfo::default());

        let present = "\x1b[0;94mController AA:BB:CC:DD:EE:FF (public)\x1b[0m\n\
            \tName: azulejo\n\
            \tPowered: yes\n\
            \tDiscoverable: no\n\
            \tDiscovering: yes\n";
        assert_eq!(
            parse_controller_show(present),
            ControllerInfo {
                present: true,
                powered: true,
                discovering: true,
            }
        );
    }

    #[test]
    fn parses_devices_list_and_deduplicates() {
        let output = "\
Device 11:22:33:44:55:66 Studio Headphones
Device aa:bb:cc:dd:ee:ff Trail Watch
Device 11:22:33:44:55:66 Studio Headphones
Device invalid-mac Ignored
";
        let list = parse_devices_list(output);
        assert_eq!(
            list,
            vec![
                (
                    "11:22:33:44:55:66".to_string(),
                    "Studio Headphones".to_string()
                ),
                ("AA:BB:CC:DD:EE:FF".to_string(), "Trail Watch".to_string()),
            ]
        );
    }

    #[test]
    fn parses_device_info_with_battery_and_kind() {
        let info = "\
Device 11:22:33:44:55:66 (public)
\tName: Studio Headphones
\tAlias: Work Headphones
\tIcon: audio-headphones
\tPaired: yes
\tTrusted: yes
\tConnected: yes
\tUUID: Audio Sink                (0000110b-0000-1000-8000-00805f9b34fb)
\tBattery Percentage: 0x55 (85)
";
        let dev = parse_device_info("11:22:33:44:55:66", info).expect("parsed device");
        assert_eq!(dev.address, "11:22:33:44:55:66");
        assert_eq!(dev.name, "Work Headphones");
        assert_eq!(dev.kind, DeviceKind::Audio);
        assert!(dev.paired);
        assert!(dev.trusted);
        assert!(dev.connected);
        assert_eq!(dev.battery, Some(85));
    }

    #[test]
    fn parses_battery_variants_and_rejects_out_of_range() {
        assert_eq!(parse_battery_percentage("0x64 (100)"), Some(100));
        assert_eq!(parse_battery_percentage("0x32"), Some(50));
        assert_eq!(parse_battery_percentage("42"), Some(42));
        assert_eq!(parse_battery_percentage("150"), None);
    }

    #[test]
    fn classifies_all_device_kinds() {
        assert_eq!(
            classify_device(Some("audio-headset"), "Any", &[]),
            DeviceKind::Audio
        );
        assert_eq!(classify_device(Some("phone"), "Any", &[]), DeviceKind::Phone);
        assert_eq!(
            classify_device(Some("input-keyboard"), "Any", &[]),
            DeviceKind::Input
        );
        assert_eq!(
            classify_device(None, "Runner Watch", &[]),
            DeviceKind::Watch
        );
        assert_eq!(
            classify_device(None, "Family Car", &["Handsfree (0000111e)"]),
            DeviceKind::Audio
        );
        assert_eq!(
            classify_device(None, "Mystery Gadget", &[]),
            DeviceKind::Other
        );
    }

    #[test]
    fn sorts_connected_then_paired_then_alphabetical() {
        let mut state = BluetoothState {
            present: true,
            powered: true,
            discovering: false,
            devices: vec![
                BluetoothDevice {
                    address: "00:00:00:00:00:03".into(),
                    name: "Zeta Speaker".into(),
                    kind: DeviceKind::Audio,
                    paired: false,
                    trusted: false,
                    connected: false,
                    battery: None,
                },
                BluetoothDevice {
                    address: "00:00:00:00:00:02".into(),
                    name: "Beta Watch".into(),
                    kind: DeviceKind::Watch,
                    paired: true,
                    trusted: true,
                    connected: false,
                    battery: Some(90),
                },
                BluetoothDevice {
                    address: "00:00:00:00:00:01".into(),
                    name: "Car Audio".into(),
                    kind: DeviceKind::Audio,
                    paired: true,
                    trusted: true,
                    connected: true,
                    battery: None,
                },
            ],
        };
        state.sort_devices();
        let names: Vec<&str> = state.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["Car Audio", "Beta Watch", "Zeta Speaker"]);
    }
}
