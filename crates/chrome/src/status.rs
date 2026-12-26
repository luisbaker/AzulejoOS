// SPDX-License-Identifier: MIT
//! Non-blocking system status reader for the top status bar.

use std::{fs, path::Path};

use serde_json::Value;

const MODEM_STATE_PATH: &str = "/run/azulejo-modem/state.json";
const POWER_SUPPLY_DIR: &str = "/sys/class/power_supply";
const PROC_WIRELESS_PATH: &str = "/proc/net/wireless";

/// Battery charge percentage and charging state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// Mobile cellular signal and network technology.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mobile {
    /// 0 to 5 signal bars.
    pub bars: u8,
    /// Short display label: "5G+", "5G", "4G", "3G", "2G", or "".
    pub network: String,
    /// True when the cellular radio is powered off (e.g. aeroplane mode).
    pub radio_off: bool,
}

/// Snapshot of everything rendered in the top status bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub mobile: Option<Mobile>,
    /// Wi-Fi signal strength (1 to 4 bars) when connected.
    pub wifi: Option<u8>,
    pub battery: Option<Battery>,
    /// Local wall-clock time formatted as `HH:MM`.
    pub time: String,
    /// The owner has the light theme.
    pub light: bool,
}

/// Reads the live system status without blocking or spawning subprocesses.
pub fn read_status() -> Status {
    let mobile = fs::read_to_string(MODEM_STATE_PATH)
        .ok()
        .and_then(|text| parse_modem_state(&text));
    let wifi = read_wifi_from(Path::new(PROC_WIRELESS_PATH));
    let battery = read_battery_from(Path::new(POWER_SUPPLY_DIR));
    Status {
        mobile,
        wifi,
        battery,
        time: current_time(),
        light: read_light(),
    }
}

/// From the start screen's settings.
fn read_light() -> bool {
    let of = |var: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    let config = of("XDG_CONFIG_HOME").unwrap_or_else(|| of("HOME").unwrap_or_default().join(".config"));
    fs::read_to_string(config.join("azulejo/start.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v["light"] == true)
}

/// Returns the current local time as `HH:MM`.
pub fn current_time() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

/// Maps a modem percentage (`0..=100`) to `0..=5` signal bars.
pub fn signal_to_bars(signal: u8) -> u8 {
    match signal {
        0 => 0,
        1..=20 => 1,
        21..=40 => 2,
        41..=60 => 3,
        61..=80 => 4,
        _ => 5,
    }
}

/// Maps modem network names from `azulejo-modemd` to compact status-bar labels.
pub fn map_network_label(network: &str, nsa: bool) -> &'static str {
    match network.trim() {
        "5G SA" | "5G+" | "NR" | "NR-SA" => "5G+",
        "5G NSA" | "5G" | "NR-NSA" => "5G",
        "4G" | "LTE" | "LTE-CA" | "LTE+" => {
            if nsa {
                "5G"
            } else {
                "4G"
            }
        }
        "3G" | "UMTS" | "HSPA" | "HSPA+" | "WCDMA" => "3G",
        "2G" | "GSM" | "EDGE" | "GPRS" => "2G",
        _ => {
            if nsa {
                "5G"
            } else {
                ""
            }
        }
    }
}

/// Parses `/run/azulejo-modem/state.json` into a `Mobile` status snapshot.
pub fn parse_modem_state(json_str: &str) -> Option<Mobile> {
    let root: Value = serde_json::from_str(json_str).ok()?;
    let modem = root.get("modem")?;
    if modem.get("present").and_then(Value::as_bool) == Some(false) {
        return None;
    }

    let radio_off = modem.get("radio").and_then(Value::as_str) == Some("off");
    if radio_off {
        return Some(Mobile {
            bars: 0,
            network: String::new(),
            radio_off: true,
        });
    }

    let registration = modem
        .get("registration")
        .and_then(Value::as_str)
        .unwrap_or("");
    let state = modem.get("state").and_then(Value::as_str).unwrap_or("");
    let signal = modem
        .get("signal")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(100) as u8;
    let on_network = state == "registered"
        || matches!(registration, "home" | "roaming")
        || signal > 0;

    if !on_network {
        return Some(Mobile {
            bars: 0,
            network: String::new(),
            radio_off: false,
        });
    }

    let raw_network = modem.get("network").and_then(Value::as_str).unwrap_or("");
    let nsa = modem.get("nsa").and_then(Value::as_bool).unwrap_or(false);
    let label = map_network_label(raw_network, nsa);

    Some(Mobile {
        bars: signal_to_bars(signal),
        network: label.to_owned(),
        radio_off: false,
    })
}

/// Reads battery percentage and charging state from a single sysfs supply directory.
pub fn parse_battery_dir(dir: &Path) -> Option<Battery> {
    if let Ok(kind) = fs::read_to_string(dir.join("type")) {
        let kind = kind.trim();
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("Battery") {
            return None;
        }
    }
    let cap_text = fs::read_to_string(dir.join("capacity")).ok()?;
    let percent = cap_text.trim().parse::<u8>().ok()?.min(100);
    let charging = fs::read_to_string(dir.join("status"))
        .ok()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("Charging"));
    Some(Battery { percent, charging })
}

/// Scans a power-supply root directory (e.g. `/sys/class/power_supply`) for a battery.
pub fn read_battery_from(root: &Path) -> Option<Battery> {
    let mut entries: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    entries.iter().find_map(|dir| parse_battery_dir(dir))
}

/// Parses `/proc/net/wireless` and returns `1..=4` Wi-Fi bars if a wireless link is active.
pub fn parse_proc_wireless(text: &str) -> Option<u8> {
    for line in text.lines().skip(2) {
        let Some((_, rest)) = line.split_once(':') else {
            continue;
        };
        let mut fields = rest.split_whitespace();
        let _status = fields.next()?;
        let quality_raw = fields.next()?.trim_end_matches('.');
        let quality: f32 = quality_raw.parse().ok()?;
        if quality > 0.0 {
            let pct = (quality / 70.0).clamp(0.0, 1.0);
            let bars = if pct <= 0.25 {
                1
            } else if pct <= 0.50 {
                2
            } else if pct <= 0.75 {
                3
            } else {
                4
            };
            return Some(bars);
        }
    }
    None
}

/// Reads Wi-Fi link quality from `/proc/net/wireless` (or a test path).
pub fn read_wifi_from(path: &Path) -> Option<u8> {
    let text = fs::read_to_string(path).ok()?;
    parse_proc_wireless(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("azulejo-chrome-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn network_label_mapping() {
        assert_eq!(map_network_label("5G NSA", true), "5G");
        assert_eq!(map_network_label("5G NSA", false), "5G");
        assert_eq!(map_network_label("5G SA", false), "5G+");
        assert_eq!(map_network_label("4G", false), "4G");
        assert_eq!(map_network_label("4G", true), "5G");
        assert_eq!(map_network_label("3G", false), "3G");
        assert_eq!(map_network_label("2G", false), "2G");
        assert_eq!(map_network_label("unknown", false), "");
        assert_eq!(map_network_label("", false), "");
    }

    #[test]
    fn signal_percent_maps_to_five_bars() {
        assert_eq!(signal_to_bars(0), 0);
        assert_eq!(signal_to_bars(1), 1);
        assert_eq!(signal_to_bars(20), 1);
        assert_eq!(signal_to_bars(35), 2);
        assert_eq!(signal_to_bars(55), 3);
        assert_eq!(signal_to_bars(75), 4);
        assert_eq!(signal_to_bars(81), 5);
        assert_eq!(signal_to_bars(100), 5);
    }

    #[test]
    fn parse_modem_json_5g_nsa_and_sa() {
        let nsa_json = r#"{
            "modem": {
                "present": true,
                "radio": "on",
                "registration": "home",
                "state": "registered",
                "network": "5G NSA",
                "nsa": true,
                "signal": 78
            }
        }"#;
        assert_eq!(
            parse_modem_state(nsa_json),
            Some(Mobile {
                bars: 4,
                network: "5G".into(),
                radio_off: false,
            })
        );

        let sa_json = r#"{
            "modem": {
                "present": true,
                "radio": "on",
                "registration": "roaming",
                "state": "registered",
                "network": "5G SA",
                "nsa": false,
                "signal": 92
            }
        }"#;
        assert_eq!(
            parse_modem_state(sa_json),
            Some(Mobile {
                bars: 5,
                network: "5G+".into(),
                radio_off: false,
            })
        );
    }

    #[test]
    fn parse_modem_json_radio_off_and_absent() {
        let off = r#"{"modem": {"present": true, "radio": "off", "signal": 80, "network": "4G"}}"#;
        assert_eq!(
            parse_modem_state(off),
            Some(Mobile {
                bars: 0,
                network: String::new(),
                radio_off: true,
            })
        );

        let absent = r#"{"modem": {"present": false}}"#;
        assert_eq!(parse_modem_state(absent), None);
        assert_eq!(parse_modem_state("not json"), None);
    }

    #[test]
    fn battery_reading_from_sysfs_layout() {
        let root = temp_dir("battery");
        let usb = root.join("usb");
        let bat = root.join("battery");
        fs::create_dir_all(&usb).unwrap();
        fs::create_dir_all(&bat).unwrap();

        fs::write(usb.join("type"), "USB\n").unwrap();
        fs::write(usb.join("capacity"), "100\n").unwrap();

        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("capacity"), "82\n").unwrap();
        fs::write(bat.join("status"), "Charging\n").unwrap();

        assert_eq!(
            read_battery_from(&root),
            Some(Battery {
                percent: 82,
                charging: true,
            })
        );

        fs::write(bat.join("status"), "Discharging\n").unwrap();
        assert_eq!(
            read_battery_from(&root),
            Some(Battery {
                percent: 82,
                charging: false,
            })
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn battery_missing_is_none() {
        let missing = Path::new("/nonexistent/azulejo-power-supply");
        assert_eq!(read_battery_from(missing), None);
    }

    #[test]
    fn parse_wifi_from_proc_wireless() {
        let sample = "\
Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
 wlan0: 0000   58.  -52.  -256        0      0      0      0      0        0
";
        assert_eq!(parse_proc_wireless(sample), Some(4));

        let empty = "\
Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
";
        assert_eq!(parse_proc_wireless(empty), None);
    }

    #[test]
    fn current_time_format_is_hh_mm() {
        let t = current_time();
        assert_eq!(t.len(), 5);
        assert_eq!(&t[2..3], ":");
        assert!(t[0..2].chars().all(|c| c.is_ascii_digit()));
        assert!(t[3..5].chars().all(|c| c.is_ascii_digit()));
    }
}
