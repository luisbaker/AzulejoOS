// SPDX-License-Identifier: MIT
//! Pure Pro Camera model: capture modes, lens selection, framing grids,
//! manual Pro dials (WB, Focus, ISO, Shutter, EV), persisted settings,
//! and deterministic capture file naming.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// Still photo or video recording mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    #[default]
    Photo,
    Video,
}

impl CaptureMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Photo => Self::Video,
            Self::Video => Self::Photo,
        }
    }
}

/// Physical camera lens reported by the hardware backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lens {
    #[default]
    Rear,
    Front,
    Ultrawide,
    Telephoto,
}

impl Lens {
    /// Cycles to the next available lens from `available`, falling back to Rear/Front.
    pub fn next_in(self, available: &[Lens]) -> Lens {
        if available.is_empty() {
            return match self {
                Self::Rear => Self::Front,
                _ => Self::Rear,
            };
        }
        match available.iter().position(|&l| l == self) {
            Some(i) => available[(i + 1) % available.len()],
            None => available[0],
        }
    }
}

/// Flash behavior for still captures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlashMode {
    #[default]
    Auto,
    On,
    Off,
}

impl FlashMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::On,
            Self::On => Self::Off,
            Self::Off => Self::Auto,
        }
    }
}

/// Self-timer countdown before capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerMode {
    #[default]
    Off,
    Sec3,
    Sec10,
}

impl TimerMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Sec3,
            Self::Sec3 => Self::Sec10,
            Self::Sec10 => Self::Off,
        }
    }

    pub fn seconds(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Sec3 => 3,
            Self::Sec10 => 10,
        }
    }
}

/// Viewfinder framing grid overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridMode {
    #[default]
    Off,
    Thirds,
    Golden,
    Square,
}

impl GridMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Thirds,
            Self::Thirds => Self::Golden,
            Self::Golden => Self::Square,
            Self::Square => Self::Off,
        }
    }

    pub fn as_index(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Thirds => 1,
            Self::Golden => 2,
            Self::Square => 3,
        }
    }
}

/// Still capture aspect ratio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectRatio {
    #[default]
    FourThree,
    SixteenNine,
}

impl AspectRatio {
    pub fn toggle(self) -> Self {
        match self {
            Self::FourThree => Self::SixteenNine,
            Self::SixteenNine => Self::FourThree,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FourThree => "4:3",
            Self::SixteenNine => "16:9",
        }
    }
}

/// Manual white balance preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhiteBalance {
    #[default]
    Auto,
    Daylight,
    Cloudy,
    Tungsten,
    Fluorescent,
}

impl WhiteBalance {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Daylight,
        Self::Cloudy,
        Self::Tungsten,
        Self::Fluorescent,
    ];

    pub fn is_manual(self) -> bool {
        self != Self::Auto
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Auto)
    }

    pub fn awb_arg(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Daylight => Some("daylight"),
            Self::Cloudy => Some("cloudy"),
            Self::Tungsten => Some("tungsten"),
            Self::Fluorescent => Some("fluorescent"),
        }
    }
}

/// Manual focus control: Auto or 0 (Macro) ..= 100 (Infinity).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    #[default]
    Auto,
    Manual(u8),
}

impl FocusMode {
    /// Discrete focus steps offered on the Pro dial scrubber.
    pub const DIAL_STEPS: [Self; 7] = [
        Self::Auto,
        Self::Manual(0),
        Self::Manual(20),
        Self::Manual(40),
        Self::Manual(60),
        Self::Manual(80),
        Self::Manual(100),
    ];

    pub fn manual(value: u8) -> Self {
        Self::Manual(value.min(100))
    }

    pub fn is_manual(self) -> bool {
        matches!(self, Self::Manual(_))
    }

    pub fn dial_index(self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Manual(v) => {
                let clamped = v.min(100);
                // Closest 20-unit step in 1..=6.
                1 + ((clamped as usize + 10) / 20).min(5)
            }
        }
    }

    pub fn from_dial_index(i: usize) -> Self {
        Self::DIAL_STEPS.get(i).copied().unwrap_or(Self::Auto)
    }
}

/// Manual ISO sensitivity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IsoSetting {
    #[default]
    Auto,
    Iso100,
    Iso200,
    Iso400,
    Iso800,
    Iso1600,
    Iso3200,
}

impl IsoSetting {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::Iso100,
        Self::Iso200,
        Self::Iso400,
        Self::Iso800,
        Self::Iso1600,
        Self::Iso3200,
    ];

    pub fn is_manual(self) -> bool {
        self != Self::Auto
    }

    pub fn value(self) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Iso100 => Some(100),
            Self::Iso200 => Some(200),
            Self::Iso400 => Some(400),
            Self::Iso800 => Some(800),
            Self::Iso1600 => Some(1600),
            Self::Iso3200 => Some(3200),
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Auto)
    }
}

/// Manual shutter speed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShutterSpeed {
    #[default]
    Auto,
    S1_4000,
    S1_1000,
    S1_250,
    S1_60,
    S1_15,
    S1_4,
    S1,
    S4,
}

impl ShutterSpeed {
    pub const ALL: [Self; 9] = [
        Self::Auto,
        Self::S1_4000,
        Self::S1_1000,
        Self::S1_250,
        Self::S1_60,
        Self::S1_15,
        Self::S1_4,
        Self::S1,
        Self::S4,
    ];

    pub fn is_manual(self) -> bool {
        self != Self::Auto
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::S1_4000 => "1/4000",
            Self::S1_1000 => "1/1000",
            Self::S1_250 => "1/250",
            Self::S1_60 => "1/60",
            Self::S1_15 => "1/15",
            Self::S1_4 => "1/4",
            Self::S1 => "1s",
            Self::S4 => "4s",
        }
    }

    pub fn microseconds(self) -> Option<u64> {
        match self {
            Self::Auto => None,
            Self::S1_4000 => Some(250),
            Self::S1_1000 => Some(1_000),
            Self::S1_250 => Some(4_000),
            Self::S1_60 => Some(16_667),
            Self::S1_15 => Some(66_667),
            Self::S1_4 => Some(250_000),
            Self::S1 => Some(1_000_000),
            Self::S4 => Some(4_000_000),
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Self::Auto)
    }
}

/// Exposure compensation in 0.5 EV steps from -3.0 EV (-6) to +3.0 EV (+6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvCompensation(i8);

impl EvCompensation {
    pub const MIN_HALF_STEPS: i8 = -6;
    pub const MAX_HALF_STEPS: i8 = 6;
    pub const ALL: [Self; 13] = [
        Self(-6),
        Self(-5),
        Self(-4),
        Self(-3),
        Self(-2),
        Self(-1),
        Self(0),
        Self(1),
        Self(2),
        Self(3),
        Self(4),
        Self(5),
        Self(6),
    ];

    pub fn from_half_steps(steps: i8) -> Self {
        Self(steps.clamp(Self::MIN_HALF_STEPS, Self::MAX_HALF_STEPS))
    }

    pub fn half_steps(self) -> i8 {
        self.0.clamp(Self::MIN_HALF_STEPS, Self::MAX_HALF_STEPS)
    }

    pub fn value(self) -> f32 {
        f32::from(self.half_steps()) * 0.5
    }

    pub fn is_manual(self) -> bool {
        self.half_steps() != 0
    }

    pub fn label(self) -> String {
        let h = self.half_steps();
        if h == 0 {
            return "0.0".into();
        }
        let sign = if h > 0 { "+" } else { "-" };
        let abs = h.unsigned_abs();
        format!("{sign}{}.{}", abs / 2, (abs % 2) * 5)
    }

    pub fn index(self) -> usize {
        (self.half_steps() - Self::MIN_HALF_STEPS) as usize
    }

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or_default()
    }
}

/// Which Pro manual dial is currently expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProDial {
    Wb,
    Focus,
    Iso,
    Shutter,
    Ev,
}

impl ProDial {
    pub fn from_index(i: i32) -> Option<Self> {
        match i {
            0 => Some(Self::Wb),
            1 => Some(Self::Focus),
            2 => Some(Self::Iso),
            3 => Some(Self::Shutter),
            4 => Some(Self::Ev),
            _ => None,
        }
    }

    pub fn as_index(self) -> i32 {
        match self {
            Self::Wb => 0,
            Self::Focus => 1,
            Self::Iso => 2,
            Self::Shutter => 3,
            Self::Ev => 4,
        }
    }
}

/// All five Pro manual camera controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProSettings {
    #[serde(default)]
    pub wb: WhiteBalance,
    #[serde(default)]
    pub focus: FocusMode,
    #[serde(default)]
    pub iso: IsoSetting,
    #[serde(default)]
    pub shutter: ShutterSpeed,
    #[serde(default)]
    pub ev: EvCompensation,
}

impl ProSettings {
    /// Restores all five Pro controls to Auto / 0.0 EV.
    pub fn reset_auto(&mut self) {
        *self = Self::default();
    }

    /// True if any of the five Pro controls is currently set manually.
    pub fn is_manual(&self) -> bool {
        self.wb.is_manual()
            || self.focus.is_manual()
            || self.iso.is_manual()
            || self.shutter.is_manual()
            || self.ev.is_manual()
    }
}

/// Hardware & permission availability state of the camera subsystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraState {
    Ready,
    NoCamera,
    PermissionDenied,
}

impl CameraState {
    pub fn as_code(self) -> i32 {
        match self {
            Self::Ready => 0,
            Self::NoCamera => 1,
            Self::PermissionDenied => 2,
        }
    }
}

/// Persisted user camera preferences stored in `camera.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraSettings {
    #[serde(default)]
    pub mode: CaptureMode,
    #[serde(default)]
    pub lens: Lens,
    #[serde(default)]
    pub flash: FlashMode,
    #[serde(default)]
    pub timer: TimerMode,
    #[serde(default)]
    pub grid: GridMode,
    #[serde(default)]
    pub aspect: AspectRatio,
    #[serde(default)]
    pub pro_open: bool,
    #[serde(default)]
    pub pro: ProSettings,
}

impl CameraSettings {
    pub fn default_path() -> PathBuf {
        azulejo::paths::app_data()
            .join("azulejo.camera")
            .join("camera.json")
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        azulejo::paths::write_atomic(path, &json)
    }

    pub fn load() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::default_path())
    }

    fn sanitized(mut self) -> Self {
        if let FocusMode::Manual(v) = self.pro.focus {
            self.pro.focus = FocusMode::manual(v);
        }
        self.pro.ev = EvCompensation::from_half_steps(self.pro.ev.half_steps());
        self
    }
}

/// Output directory for saved photos and videos (`AZULEJO_CAMERA_DIR` or `~/Pictures/Camera`).
pub fn capture_dir() -> PathBuf {
    env::var_os("AZULEJO_CAMERA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| azulejo::paths::home().join("Pictures").join("Camera"))
}

/// Current UNIX timestamp in seconds.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Deterministic filename: `IMG_YYYYMMDD_HHMMSS.jpg` or `VID_YYYYMMDD_HHMMSS.mp4` (UTC).
pub fn capture_filename(mode: CaptureMode, unix_secs: u64) -> String {
    let (year, month, day, hour, min, sec) = utc_ymd_hms(unix_secs);
    let (prefix, ext) = match mode {
        CaptureMode::Photo => ("IMG", "jpg"),
        CaptureMode::Video => ("VID", "mp4"),
    };
    format!("{prefix}_{year:04}{month:02}{day:02}_{hour:02}{min:02}{sec:02}.{ext}")
}

/// Picks a non-colliding capture path inside `dir`.
pub fn next_capture_path(dir: &Path, mode: CaptureMode, unix_secs: u64) -> PathBuf {
    let base_name = capture_filename(mode, unix_secs);
    let candidate = dir.join(&base_name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = base_name.rsplit_once('.').unwrap_or((&base_name, "jpg"));
    for suffix in 1u32..10_000 {
        let next = dir.join(format!("{stem}_{suffix}.{ext}"));
        if !next.exists() {
            return next;
        }
    }
    candidate
}

/// Formats elapsed video recording time as `MM:SS`.
pub fn format_elapsed(seconds: u32) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// Converts UNIX epoch seconds to UTC `(year, month, day, hour, minute, second)`
/// using the civil-from-days algorithm (zero external dependencies).
fn utc_ymd_hms(unix_secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (unix_secs / 86_400) as i64;
    let secs_of_day = (unix_secs % 86_400) as u32;
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32, hour, min, sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pro_settings_manual_detection_and_reset() {
        let mut pro = ProSettings::default();
        assert!(!pro.is_manual());

        pro.wb = WhiteBalance::Cloudy;
        assert!(pro.is_manual());
        pro.reset_auto();
        assert!(!pro.is_manual());

        pro.focus = FocusMode::manual(45);
        assert!(pro.is_manual());
        pro.reset_auto();
        assert!(!pro.is_manual());

        pro.iso = IsoSetting::Iso800;
        assert!(pro.is_manual());
        pro.reset_auto();
        assert!(!pro.is_manual());

        pro.shutter = ShutterSpeed::S1_250;
        assert!(pro.is_manual());
        pro.reset_auto();
        assert!(!pro.is_manual());

        pro.ev = EvCompensation::from_half_steps(3);
        assert!(pro.is_manual());
        assert_eq!(pro.ev.label(), "+1.5");
        pro.reset_auto();
        assert!(!pro.is_manual());
        assert_eq!(pro.ev.label(), "0.0");
    }

    #[test]
    fn ev_and_focus_clamp_properly() {
        assert_eq!(EvCompensation::from_half_steps(-20).value(), -3.0);
        assert_eq!(EvCompensation::from_half_steps(-20).label(), "-3.0");
        assert_eq!(EvCompensation::from_half_steps(20).value(), 3.0);
        assert_eq!(EvCompensation::from_half_steps(20).label(), "+3.0");
        assert_eq!(EvCompensation::from_half_steps(-1).label(), "-0.5");
        assert_eq!(EvCompensation::from_half_steps(1).label(), "+0.5");
        assert_eq!(FocusMode::manual(250), FocusMode::Manual(100));
    }

    #[test]
    fn cycling_modes_and_lenses() {
        assert_eq!(FlashMode::Auto.next(), FlashMode::On);
        assert_eq!(FlashMode::On.next(), FlashMode::Off);
        assert_eq!(FlashMode::Off.next(), FlashMode::Auto);

        assert_eq!(TimerMode::Off.next(), TimerMode::Sec3);
        assert_eq!(TimerMode::Sec3.seconds(), 3);
        assert_eq!(TimerMode::Sec3.next(), TimerMode::Sec10);
        assert_eq!(TimerMode::Sec10.seconds(), 10);
        assert_eq!(TimerMode::Sec10.next(), TimerMode::Off);

        assert_eq!(GridMode::Off.next(), GridMode::Thirds);
        assert_eq!(GridMode::Thirds.next(), GridMode::Golden);
        assert_eq!(GridMode::Golden.next(), GridMode::Square);
        assert_eq!(GridMode::Square.next(), GridMode::Off);

        assert_eq!(AspectRatio::FourThree.toggle(), AspectRatio::SixteenNine);
        assert_eq!(AspectRatio::SixteenNine.toggle(), AspectRatio::FourThree);

        let triple = [Lens::Rear, Lens::Ultrawide, Lens::Telephoto, Lens::Front];
        assert_eq!(Lens::Rear.next_in(&triple), Lens::Ultrawide);
        assert_eq!(Lens::Front.next_in(&triple), Lens::Rear);
    }

    #[test]
    fn settings_round_trip_and_corrupt_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("camera.json");

        let mut s = CameraSettings::default();
        s.mode = CaptureMode::Video;
        s.lens = Lens::Front;
        s.flash = FlashMode::On;
        s.timer = TimerMode::Sec3;
        s.grid = GridMode::Golden;
        s.aspect = AspectRatio::SixteenNine;
        s.pro_open = true;
        s.pro.wb = WhiteBalance::Tungsten;
        s.pro.focus = FocusMode::manual(80);
        s.pro.iso = IsoSetting::Iso1600;
        s.pro.shutter = ShutterSpeed::S1_60;
        s.pro.ev = EvCompensation::from_half_steps(-4);

        s.save_to(&file).unwrap();
        let loaded = CameraSettings::load_from(&file);
        assert_eq!(loaded, s);

        fs::write(&file, "{not valid json").unwrap();
        assert_eq!(CameraSettings::load_from(&file), CameraSettings::default());
    }

    #[test]
    fn deterministic_filenames_and_collision_avoidance() {
        // 2026-12-26 03:04:05 UTC = 1798254245
        let ts = 1_798_254_245u64;
        assert_eq!(
            capture_filename(CaptureMode::Photo, ts),
            "IMG_20261226_030405.jpg"
        );
        assert_eq!(
            capture_filename(CaptureMode::Video, ts),
            "VID_20261226_030405.mp4"
        );
        assert_eq!(
            capture_filename(CaptureMode::Photo, 0),
            "IMG_19700101_000000.jpg"
        );

        let dir = tempfile::tempdir().unwrap();
        let first = next_capture_path(dir.path(), CaptureMode::Photo, ts);
        assert_eq!(first.file_name().unwrap(), "IMG_20261226_030405.jpg");
        fs::write(&first, b"a").unwrap();

        let second = next_capture_path(dir.path(), CaptureMode::Photo, ts);
        assert_eq!(second.file_name().unwrap(), "IMG_20261226_030405_1.jpg");
        fs::write(&second, b"b").unwrap();

        let third = next_capture_path(dir.path(), CaptureMode::Photo, ts);
        assert_eq!(third.file_name().unwrap(), "IMG_20261226_030405_2.jpg");
    }

    #[test]
    fn elapsed_formatting() {
        assert_eq!(format_elapsed(0), "00:00");
        assert_eq!(format_elapsed(9), "00:09");
        assert_eq!(format_elapsed(65), "01:05");
        assert_eq!(format_elapsed(600), "10:00");
    }
}
