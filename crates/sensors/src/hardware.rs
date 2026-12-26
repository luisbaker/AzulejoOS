// SPDX-License-Identifier: MIT
//! Hardware-agnostic Linux sensor and haptic actuator discovery and I/O.
//!
//! Dynamically discovers standard IIO sensors, input proximity switches
//! (`SW_FRONT_PROXIMITY`), force-feedback vibrators (`FF_RUMBLE`), LED
//! vibrators (`/sys/class/leds/vibrator*`), and display backlights
//! (`/sys/class/backlight/*`). Zero device-specific paths are hardcoded.

use std::{
    fs,
    io,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

use crate::{
    config::DeviceCalibration,
    policy::{HapticPattern, HapticStep},
};

/// Linux `SW_FRONT_PROXIMITY` switch code (`0x0b`).
pub const SW_FRONT_PROXIMITY: usize = 0x0b;
/// Linux `FF_RUMBLE` force-feedback code (`0x50`).
pub const FF_RUMBLE: usize = 0x50;

/// Checks whether bit `bit` is set in a sysfs hex bitmap (e.g. `capabilities/sw`).
pub fn has_capability_bit(hex_bitmap: &str, bit: usize) -> bool {
    let word_bits = usize::BITS as usize;
    let words: Vec<usize> = hex_bitmap
        .split_whitespace()
        .filter_map(|w| usize::from_str_radix(w, 16).ok())
        .collect();
    let idx = bit / word_bits;
    if idx >= words.len() {
        return false;
    }
    let word = words[words.len() - 1 - idx];
    (word & (1usize << (bit % word_bits))) != 0
}

#[derive(Clone, Debug)]
pub struct IioIlluminance {
    pub value_path: PathBuf,
    pub scale_path: Option<PathBuf>,
    pub offset_path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum ProximitySource {
    Iio(PathBuf),
    InputSwitch(PathBuf),
}

#[derive(Clone, Debug)]
pub struct IioAccel {
    pub x_path: PathBuf,
    pub y_path: PathBuf,
    pub z_path: PathBuf,
    pub scale_path: Option<PathBuf>,
    pub x_scale_path: Option<PathBuf>,
    pub y_scale_path: Option<PathBuf>,
    pub z_scale_path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum VibratorDevice {
    /// Timed LED vibrator (`duration` + `activate` sysfs files).
    LedTimed {
        duration_path: PathBuf,
        activate_path: PathBuf,
    },
    /// Brightness-controlled LED vibrator (`brightness` + optional `max_brightness`).
    LedBrightness {
        brightness_path: PathBuf,
        max_brightness: u32,
    },
    /// Linux input force-feedback (`FF_RUMBLE`) device node (`/dev/input/event*`).
    InputForceFeedback(PathBuf),
}

#[derive(Clone, Debug)]
pub struct BacklightDevice {
    pub brightness_path: PathBuf,
    pub max_brightness: u32,
    pub bl_power_path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct DiscoveredHardware {
    pub illuminance: Option<IioIlluminance>,
    pub proximity: Option<ProximitySource>,
    pub accel: Option<IioAccel>,
    pub vibrator: Option<VibratorDevice>,
    pub backlight: Option<BacklightDevice>,
}

impl DiscoveredHardware {
    /// Discovers all standard Linux sensors and actuators under `sys_root` (typically `/sys`).
    pub fn discover(sys_root: &Path, dev_input_root: &Path, cal: &DeviceCalibration) -> Self {
        let mut hw = Self::default();
        hw.discover_iio(sys_root);
        hw.discover_input(sys_root, dev_input_root);
        hw.discover_led_vibrator(sys_root);
        hw.discover_backlight(sys_root, cal);
        hw
    }

    /// True if at least one sensor (light, proximity, or accelerometer) was found.
    pub fn has_any_sensor(&self) -> bool {
        self.illuminance.is_some() || self.proximity.is_some() || self.accel.is_some()
    }

    pub fn vibrator_available(&self) -> bool {
        self.vibrator.is_some()
    }

    fn discover_iio(&mut self, sys_root: &Path) {
        let iio_dir = sys_root.join("bus/iio/devices");
        let Ok(entries) = fs::read_dir(&iio_dir) else {
            return;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("iio:device"))
            })
            .collect();
        dirs.sort();

        for dev in dirs {
            if self.illuminance.is_none() {
                if let Some(p) = first_existing(&dev, &["in_illuminance_input", "in_illuminance0_input"]) {
                    self.illuminance = Some(IioIlluminance {
                        value_path: p,
                        scale_path: None,
                        offset_path: None,
                    });
                } else if let Some(p) = first_existing(&dev, &["in_illuminance_raw", "in_illuminance0_raw"]) {
                    self.illuminance = Some(IioIlluminance {
                        value_path: p,
                        scale_path: first_existing(&dev, &["in_illuminance_scale", "in_illuminance0_scale"]),
                        offset_path: first_existing(&dev, &["in_illuminance_offset", "in_illuminance0_offset"]),
                    });
                }
            }

            if self.proximity.is_none() {
                if let Some(p) = first_existing(
                    &dev,
                    &["in_proximity_input", "in_proximity_raw", "in_proximity0_raw"],
                ) {
                    self.proximity = Some(ProximitySource::Iio(p));
                }
            }

            if self.accel.is_none() {
                let x = dev.join("in_accel_x_raw");
                let y = dev.join("in_accel_y_raw");
                let z = dev.join("in_accel_z_raw");
                if x.exists() && y.exists() && z.exists() {
                    self.accel = Some(IioAccel {
                        x_path: x,
                        y_path: y,
                        z_path: z,
                        scale_path: first_existing(&dev, &["in_accel_scale"]),
                        x_scale_path: first_existing(&dev, &["in_accel_x_scale"]),
                        y_scale_path: first_existing(&dev, &["in_accel_y_scale"]),
                        z_scale_path: first_existing(&dev, &["in_accel_z_scale"]),
                    });
                }
            }
        }
    }

    fn discover_input(&mut self, sys_root: &Path, dev_input_root: &Path) {
        let input_dir = sys_root.join("class/input");
        let Ok(entries) = fs::read_dir(&input_dir) else {
            return;
        };
        let mut events: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("event"))
            })
            .collect();
        events.sort();

        for ev in events {
            let Some(name) = ev.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let dev_node = dev_input_root.join(name);

            if self.proximity.is_none() {
                if let Ok(sw_caps) = fs::read_to_string(ev.join("device/capabilities/sw")) {
                    if has_capability_bit(&sw_caps, SW_FRONT_PROXIMITY) {
                        self.proximity = Some(ProximitySource::InputSwitch(dev_node.clone()));
                    }
                }
            }

            if self.vibrator.is_none() {
                if let Ok(ff_caps) = fs::read_to_string(ev.join("device/capabilities/ff")) {
                    if has_capability_bit(&ff_caps, FF_RUMBLE) {
                        self.vibrator = Some(VibratorDevice::InputForceFeedback(dev_node));
                    }
                }
            }
        }
    }

    fn discover_led_vibrator(&mut self, sys_root: &Path) {
        let leds_dir = sys_root.join("class/leds");
        let Ok(entries) = fs::read_dir(&leds_dir) else {
            return;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| {
                        let lower = n.to_ascii_lowercase();
                        lower.contains("vibrator") || lower.contains("haptic")
                    })
            })
            .collect();
        dirs.sort();

        for dev in dirs {
            let duration = dev.join("duration");
            let activate = dev.join("activate");
            if duration.exists() && activate.exists() {
                // Prefer standard timed LED vibrator over fallback if found.
                self.vibrator = Some(VibratorDevice::LedTimed {
                    duration_path: duration,
                    activate_path: activate,
                });
                return;
            }
            let brightness = dev.join("brightness");
            if brightness.exists() && self.vibrator.is_none() {
                let max_brightness = read_u32(&dev.join("max_brightness")).unwrap_or(1).max(1);
                self.vibrator = Some(VibratorDevice::LedBrightness {
                    brightness_path: brightness,
                    max_brightness,
                });
            }
        }
    }

    fn discover_backlight(&mut self, sys_root: &Path, cal: &DeviceCalibration) {
        let candidate = if let Some(ref custom) = cal.backlight_path {
            Some(PathBuf::from(custom))
        } else {
            let bl_dir = sys_root.join("class/backlight");
            fs::read_dir(&bl_dir).ok().and_then(|entries| {
                let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
                dirs.sort();
                dirs.into_iter().next()
            })
        };

        if let Some(dev) = candidate {
            let brightness_path = dev.join("brightness");
            if brightness_path.exists() {
                let max_brightness = read_u32(&dev.join("max_brightness")).unwrap_or(255).max(1);
                let bl_power = dev.join("bl_power");
                self.backlight = Some(BacklightDevice {
                    brightness_path,
                    max_brightness,
                    bl_power_path: bl_power.exists().then_some(bl_power),
                });
            }
        }
    }

    /// Reads calibrated ambient light in lux, if an illuminance sensor is present.
    pub fn read_lux(&self, cal: &DeviceCalibration) -> Option<f64> {
        let sensor = self.illuminance.as_ref()?;
        let raw = read_f64(&sensor.value_path)?;
        let scale = sensor
            .scale_path
            .as_ref()
            .and_then(|p| read_f64(p))
            .unwrap_or(1.0);
        let offset = sensor
            .offset_path
            .as_ref()
            .and_then(|p| read_f64(p))
            .unwrap_or(0.0);
        Some(cal.calibrate_lux((raw + offset) * scale))
    }

    /// Reads proximity (`true` = near, `false` = far), if a proximity sensor is present.
    pub fn read_near(&self, cal: &DeviceCalibration) -> Option<bool> {
        match self.proximity.as_ref()? {
            ProximitySource::Iio(path) => read_f64(path).map(|v| cal.is_near(v)),
            ProximitySource::InputSwitch(dev_node) => read_sw_front_proximity(dev_node),
        }
    }

    /// Reads calibrated accelerometer `(ax, ay, az)`, if an accelerometer is present.
    pub fn read_accel(&self, cal: &DeviceCalibration) -> Option<(f64, f64, f64)> {
        let acc = self.accel.as_ref()?;
        let shared = acc.scale_path.as_ref().and_then(|p| read_f64(p)).unwrap_or(1.0);
        let sx = acc.x_scale_path.as_ref().and_then(|p| read_f64(p)).unwrap_or(shared);
        let sy = acc.y_scale_path.as_ref().and_then(|p| read_f64(p)).unwrap_or(shared);
        let sz = acc.z_scale_path.as_ref().and_then(|p| read_f64(p)).unwrap_or(shared);
        let ax = read_f64(&acc.x_path)? * sx;
        let ay = read_f64(&acc.y_path)? * sy;
        let az = read_f64(&acc.z_path)? * sz;
        Some(cal.orient_accel(ax, ay, az))
    }

    /// Writes normalized brightness (`0.05..=1.0`) to the discovered backlight.
    pub fn set_backlight_fraction(&self, fraction: f64) -> io::Result<()> {
        let Some(bl) = self.backlight.as_ref() else {
            return Ok(());
        };
        let clamped = fraction.clamp(0.05, 1.0);
        let value = ((bl.max_brightness as f64) * clamped).round().max(1.0) as u32;
        fs::write(&bl.brightness_path, format!("{value}\n"))
    }

    /// Plays a haptic vibration pattern on the discovered vibrator device.
    pub fn vibrate(&self, pattern: HapticPattern) -> io::Result<()> {
        let Some(dev) = self.vibrator.as_ref() else {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "No vibrator hardware available",
            ));
        };
        let steps = pattern.steps();
        match dev {
            VibratorDevice::LedTimed {
                duration_path,
                activate_path,
            } => {
                for step in steps {
                    match step {
                        HapticStep::Pulse { duration_ms, .. } => {
                            fs::write(duration_path, format!("{duration_ms}\n"))?;
                            fs::write(activate_path, "1\n")?;
                            thread::sleep(Duration::from_millis(duration_ms as u64));
                        }
                        HapticStep::Pause { duration_ms } => {
                            thread::sleep(Duration::from_millis(duration_ms as u64));
                        }
                    }
                }
                Ok(())
            }
            VibratorDevice::LedBrightness {
                brightness_path,
                max_brightness,
            } => {
                for step in steps {
                    match step {
                        HapticStep::Pulse {
                            duration_ms,
                            strength,
                        } => {
                            let level = ((*max_brightness as f32) * strength.clamp(0.1, 1.0))
                                .round()
                                .max(1.0) as u32;
                            fs::write(brightness_path, format!("{level}\n"))?;
                            thread::sleep(Duration::from_millis(duration_ms as u64));
                            fs::write(brightness_path, "0\n")?;
                        }
                        HapticStep::Pause { duration_ms } => {
                            thread::sleep(Duration::from_millis(duration_ms as u64));
                        }
                    }
                }
                Ok(())
            }
            VibratorDevice::InputForceFeedback(dev_node) => play_ff_rumble(dev_node, &steps),
        }
    }

    /// Blanks or unblanks the display for ear proximity during an active call.
    /// Delegates to `azulejo-power off`/`on` when available, falling back to `bl_power`.
    pub fn set_call_blank(&self, blank: bool) {
        let arg = if blank { "off" } else { "on" };
        if let Ok(status) = Command::new("azulejo-power").arg(arg).status() {
            if status.success() {
                return;
            }
        }
        if let Some(bl_power) = self
            .backlight
            .as_ref()
            .and_then(|b| b.bl_power_path.as_ref())
        {
            // Linux FB_BLANK_POWERDOWN = 4, FB_BLANK_UNBLANK = 0
            let _ = fs::write(bl_power, if blank { "4\n" } else { "0\n" });
        }
    }
}

fn first_existing(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names.iter().map(|n| dir.join(n)).find(|p| p.exists())
}

fn read_f64(path: &Path) -> Option<f64> {
    fs::read_to_string(path).ok()?.trim().parse::<f64>().ok()
}

fn read_u32(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse::<u32>().ok()
}

#[cfg(target_os = "linux")]
fn read_sw_front_proximity(dev_node: &Path) -> Option<bool> {
    use std::os::fd::AsRawFd;
    let file = fs::File::open(dev_node).ok()?;
    let mut bits = [0u8; 8];
    // EVIOCGSW(len) = _IOC(_IOC_READ, 'E', 0x1b, len)
    const EVIOCGSW_8: libc::c_ulong = (2u64 << 30 | (8u64 << 16) | (b'E' as u64) << 8 | 0x1b) as _;
    let rc = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGSW_8 as _, bits.as_mut_ptr()) };
    if rc < 0 {
        return None;
    }
    Some((bits[SW_FRONT_PROXIMITY / 8] & (1 << (SW_FRONT_PROXIMITY % 8))) != 0)
}

#[cfg(not(target_os = "linux"))]
fn read_sw_front_proximity(_dev_node: &Path) -> Option<bool> {
    None
}

#[cfg(target_os = "linux")]
fn play_ff_rumble(dev_node: &Path, steps: &[HapticStep]) -> io::Result<()> {
    use std::{io::Write, os::fd::AsRawFd};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FfReplay {
        length: u16,
        delay: u16,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FfTrigger {
        button: u16,
        interval: u16,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FfRumbleEffect {
        strong_magnitude: u16,
        weak_magnitude: u16,
    }
    #[repr(C)]
    struct FfEffect {
        kind: u16,
        id: i16,
        direction: u16,
        trigger: FfTrigger,
        replay: FfReplay,
        u: [u8; 32],
    }

    const EV_FF: u16 = 0x15;
    const EVIOCSFF: libc::c_ulong =
        (1u64 << 30 | ((std::mem::size_of::<FfEffect>() as u64) << 16) | (b'E' as u64) << 8 | 0x80) as _;
    const EVIOCRMFF: libc::c_ulong = (1u64 << 30 | (4u64 << 16) | (b'E' as u64) << 8 | 0x81) as _;

    let mut file = fs::OpenOptions::new().read(true).write(true).open(dev_node)?;
    for step in steps {
        match *step {
            HapticStep::Pulse {
                duration_ms,
                strength,
            } => {
                let mag = ((u16::MAX as f32) * strength.clamp(0.1, 1.0)) as u16;
                let rumble = FfRumbleEffect {
                    strong_magnitude: mag,
                    weak_magnitude: mag / 2,
                };
                let mut effect = FfEffect {
                    kind: FF_RUMBLE as u16,
                    id: -1,
                    direction: 0,
                    trigger: FfTrigger {
                        button: 0,
                        interval: 0,
                    },
                    replay: FfReplay {
                        length: duration_ms.min(u16::MAX as u32) as u16,
                        delay: 0,
                    },
                    u: [0; 32],
                };
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        (&raw const rumble).cast::<u8>(),
                        effect.u.as_mut_ptr(),
                        std::mem::size_of::<FfRumbleEffect>(),
                    );
                    if libc::ioctl(file.as_raw_fd(), EVIOCSFF as _, &raw mut effect) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                let ev = libc::input_event {
                    time: libc::timeval {
                        tv_sec: 0,
                        tv_usec: 0,
                    },
                    type_: EV_FF,
                    code: effect.id as u16,
                    value: 1,
                };
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        (&raw const ev).cast::<u8>(),
                        std::mem::size_of::<libc::input_event>(),
                    )
                };
                file.write_all(bytes)?;
                thread::sleep(Duration::from_millis(duration_ms as u64));
                unsafe {
                    libc::ioctl(file.as_raw_fd(), EVIOCRMFF as _, effect.id as libc::c_int);
                }
            }
            HapticStep::Pause { duration_ms } => {
                thread::sleep(Duration::from_millis(duration_ms as u64));
            }
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn play_ff_rumble(_dev_node: &Path, _steps: &[HapticStep]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Force-feedback vibration is only supported on Linux",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_bitmap_parsing() {
        // SW_FRONT_PROXIMITY = 11 -> 1 << 11 = 0x800
        assert!(has_capability_bit("800", SW_FRONT_PROXIMITY));
        assert!(!has_capability_bit("400", SW_FRONT_PROXIMITY));
        // Multi-word bitmap for FF_RUMBLE = 80
        // On 64-bit: word 1 bit 16 -> 0x10000 0
        // On 32-bit: word 2 bit 16 -> 0x10000 0 0
        if usize::BITS == 64 {
            assert!(has_capability_bit("10000 0", FF_RUMBLE));
            assert!(!has_capability_bit("20000 0", FF_RUMBLE));
        }
    }

    #[test]
    fn discovers_iio_led_vibrator_and_backlight_from_sysfs() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("sys");
        let dev = dir.path().join("dev/input");

        // Simulated IIO device with light, proximity, and accelerometer
        let iio = sys.join("bus/iio/devices/iio:device0");
        fs::create_dir_all(&iio).unwrap();
        fs::write(iio.join("in_illuminance_input"), "250\n").unwrap();
        fs::write(iio.join("in_proximity_raw"), "2\n").unwrap();
        fs::write(iio.join("in_accel_x_raw"), "0\n").unwrap();
        fs::write(iio.join("in_accel_y_raw"), "9800\n").unwrap();
        fs::write(iio.join("in_accel_z_raw"), "0\n").unwrap();
        fs::write(iio.join("in_accel_scale"), "0.001\n").unwrap();

        // Simulated timed LED vibrator
        let vib = sys.join("class/leds/vibrator");
        fs::create_dir_all(&vib).unwrap();
        fs::write(vib.join("duration"), "0\n").unwrap();
        fs::write(vib.join("activate"), "0\n").unwrap();

        // Simulated backlight
        let bl = sys.join("class/backlight/panel0");
        fs::create_dir_all(&bl).unwrap();
        fs::write(bl.join("brightness"), "100\n").unwrap();
        fs::write(bl.join("max_brightness"), "1000\n").unwrap();

        let cal = DeviceCalibration::default();
        let hw = DiscoveredHardware::discover(&sys, &dev, &cal);

        assert!(hw.has_any_sensor());
        assert!(hw.vibrator_available());
        assert_eq!(hw.read_lux(&cal), Some(250.0));
        assert_eq!(hw.read_near(&cal), Some(true));
        let (ax, ay, az) = hw.read_accel(&cal).unwrap();
        assert!((ax - 0.0).abs() < 1e-6);
        assert!((ay - 9.8).abs() < 1e-6);
        assert!((az - 0.0).abs() < 1e-6);

        hw.set_backlight_fraction(0.5).unwrap();
        assert_eq!(fs::read_to_string(bl.join("brightness")).unwrap().trim(), "500");

        hw.vibrate(HapticPattern::Tap).unwrap();
        assert_eq!(fs::read_to_string(vib.join("duration")).unwrap().trim(), "15");
        assert_eq!(fs::read_to_string(vib.join("activate")).unwrap().trim(), "1");
    }

    #[test]
    fn empty_sysfs_reports_not_present_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let cal = DeviceCalibration::default();
        let hw = DiscoveredHardware::discover(&dir.path().join("sys"), &dir.path().join("dev"), &cal);
        assert!(!hw.has_any_sensor());
        assert!(!hw.vibrator_available());
        assert_eq!(hw.read_lux(&cal), None);
        assert_eq!(hw.read_near(&cal), None);
        assert_eq!(hw.read_accel(&cal), None);
        assert!(hw.vibrate(HapticPattern::Tap).is_err());
    }
}
