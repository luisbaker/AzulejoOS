// SPDX-License-Identifier: MIT
//! Linux RTC wakealarm interface (`/sys/class/rtc/rtc0/wakealarm`).
//!
//! Follows the standard Linux RTC protocol: clears the previous wakealarm by
//! writing `0` before writing the new Unix epoch timestamp. Gracefully reports
//! unavailable and no-ops when the sysfs node is absent or unwritable (such as
//! in CI containers or `systemd-nspawn`).

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub const DEFAULT_RTC_WAKEALARM: &str = "/sys/class/rtc/rtc0/wakealarm";

#[derive(Clone, Debug)]
pub struct RtcWake {
    path: PathBuf,
    available: bool,
    last_programmed: Option<u64>,
}

impl RtcWake {
    /// Probes `path` for writability. If missing or unwritable, marks `available = false`.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let available = is_writable(&path);
        Self {
            path,
            available,
            last_programmed: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_available(&self) -> bool {
        self.available
    }

    pub fn last_programmed(&self) -> Option<u64> {
        self.last_programmed
    }

    /// Programs the RTC wakealarm to `epoch_s` (or clears it when `None`).
    /// Always clears with `"0\n"` first per the Linux RTC sysfs protocol.
    /// Returns `true` if the RTC is available and was updated (or already matched).
    pub fn program(&mut self, epoch_s: Option<u64>) -> bool {
        if self.last_programmed == epoch_s && self.available {
            return true;
        }
        if !self.available {
            // Re-probe in case the RTC device appeared late during boot.
            self.available = is_writable(&self.path);
            if !self.available {
                return false;
            }
        }

        if write_value(&self.path, "0\n").is_err() {
            self.available = false;
            return false;
        }
        if let Some(epoch) = epoch_s {
            if write_value(&self.path, &format!("{epoch}\n")).is_err() {
                self.available = false;
                return false;
            }
        }
        self.last_programmed = epoch_s;
        true
    }
}

fn is_writable(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    OpenOptions::new().write(true).open(path).is_ok()
}

fn write_value(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(text.as_bytes())?;
    file.flush()
}

/// Reads the current value from a wakealarm file (useful for diagnostics and tests).
pub fn read_wakealarm(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_rtc_is_gracefully_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let mut rtc = RtcWake::open(dir.path().join("no-such-wakealarm"));
        assert!(!rtc.is_available());
        assert!(!rtc.program(Some(1_800_000_000)));
        assert!(!rtc.is_available());
    }

    #[test]
    fn programs_and_clears_rtc_wakealarm_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wakealarm");
        fs::write(&path, "").unwrap();

        let mut rtc = RtcWake::open(&path);
        assert!(rtc.is_available());

        assert!(rtc.program(Some(1_800_000_123)));
        assert_eq!(read_wakealarm(&path).as_deref(), Some("1800000123"));
        assert_eq!(rtc.last_programmed(), Some(1_800_000_123));

        // Clearing writes "0"
        assert!(rtc.program(None));
        assert_eq!(read_wakealarm(&path).as_deref(), Some("0"));
        assert_eq!(rtc.last_programmed(), None);
    }
}
