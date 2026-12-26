// SPDX-License-Identifier: MIT
//! Optional per-device sensor calibration overrides.
//!
//! Loaded from `/usr/share/azulejo/device/sensors.json` (or `AZULEJO_SENSORS_CONFIG`)
//! when present; all fields have safe hardware-agnostic defaults.

use std::{fs, path::Path};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CONFIG_PATH: &str = "/usr/share/azulejo/device/sensors.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceCalibration {
    /// Threshold used to interpret IIO proximity values.
    pub proximity_threshold: f64,
    /// When true, values >= `proximity_threshold` mean near (IR reflection sensors).
    /// When false, values <= `proximity_threshold` mean near (distance sensors).
    pub proximity_near_above: bool,
    /// Multiplier applied to raw/input illuminance readings to obtain lux.
    pub lux_scale: f64,
    /// Offset added after `lux_scale` (clamped at 0.0).
    pub lux_offset: f64,
    /// Per-axis sign multipliers `[x, y, z]` applied to accelerometer readings.
    pub accel_sign: [f64; 3],
    /// Swap X and Y accelerometer axes before orientation calculation.
    pub accel_swap_xy: bool,
    /// Optional explicit sysfs backlight directory override.
    pub backlight_path: Option<String>,
}

impl Default for DeviceCalibration {
    fn default() -> Self {
        Self {
            proximity_threshold: 5.0,
            proximity_near_above: false,
            lux_scale: 1.0,
            lux_offset: 0.0,
            accel_sign: [1.0, 1.0, 1.0],
            accel_swap_xy: false,
            backlight_path: None,
        }
    }
}

impl DeviceCalibration {
    /// Loads calibration from `path`, falling back to defaults if absent or invalid.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Evaluates whether a raw proximity value means the object is near.
    pub fn is_near(&self, value: f64) -> bool {
        if self.proximity_near_above {
            value >= self.proximity_threshold
        } else {
            value <= self.proximity_threshold
        }
    }

    /// Applies lux scale and offset, clamped to non-negative values.
    pub fn calibrate_lux(&self, raw_lux: f64) -> f64 {
        (raw_lux * self.lux_scale + self.lux_offset).max(0.0)
    }

    /// Applies axis swap and sign corrections to accelerometer readings.
    pub fn orient_accel(&self, ax: f64, ay: f64, az: f64) -> (f64, f64, f64) {
        let (x, y) = if self.accel_swap_xy { (ay, ax) } else { (ax, ay) };
        (
            x * self.accel_sign[0],
            y * self.accel_sign[1],
            az * self.accel_sign[2],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_calibration_math() {
        let cal = DeviceCalibration::default();
        assert!(cal.is_near(2.0));
        assert!(!cal.is_near(10.0));
        assert!((cal.calibrate_lux(120.0) - 120.0).abs() < 1e-9);
        assert_eq!(cal.orient_accel(1.0, -2.0, 9.8), (1.0, -2.0, 9.8));

        let inverted = DeviceCalibration {
            proximity_threshold: 100.0,
            proximity_near_above: true,
            lux_scale: 1.5,
            lux_offset: -10.0,
            accel_sign: [-1.0, 1.0, 1.0],
            accel_swap_xy: true,
            backlight_path: None,
        };
        assert!(inverted.is_near(150.0));
        assert!(!inverted.is_near(50.0));
        assert_eq!(inverted.calibrate_lux(2.0), 0.0);
        assert!((inverted.calibrate_lux(100.0) - 140.0).abs() < 1e-9);
        assert_eq!(inverted.orient_accel(1.0, 2.0, 9.8), (-2.0, 1.0, 9.8));
    }

    #[test]
    fn loads_partial_json_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sensors.json");
        fs::write(&path, r#"{"proximity_threshold": 42, "proximity_near_above": true}"#).unwrap();
        let cal = DeviceCalibration::load(&path);
        assert_eq!(cal.proximity_threshold, 42.0);
        assert!(cal.proximity_near_above);
        assert_eq!(cal.lux_scale, 1.0);
        assert_eq!(cal.accel_sign, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let cal = DeviceCalibration::load(&dir.path().join("missing.json"));
        assert_eq!(cal, DeviceCalibration::default());
    }
}
