// SPDX-License-Identifier: MIT
//! Thermal throttling with hysteresis and hardware-agnostic GPU/CPU frequency
//! ceiling selection. Only the decisions and formatting: `phone` reads sysfs
//! and writes the chosen ceilings.

use std::time::Duration;

/// How often temperatures are sampled.
pub const THERMAL_POLL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Normal,
    Warm,
    Hot,
    Critical,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Normal => "normal",
            Level::Warm => "warm",
            Level::Hot => "hot",
            Level::Critical => "critical",
        }
    }
}

/// Temperatures in millidegrees Celsius.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Temps {
    pub soc_mc: Option<i32>,
    pub battery_mc: Option<i32>,
}

impl Temps {
    pub fn soc_c(self) -> Option<i32> { self.soc_mc.map(round_c) }
    pub fn battery_c(self) -> Option<i32> { self.battery_mc.map(round_c) }
}

fn round_c(mc: i32) -> i32 {
    if mc >= 0 { (mc + 500) / 1000 } else { (mc - 500) / 1000 }
}

/// Splits thermal zone readings `(type, temp_mc)` into the hottest SoC zone
/// and hottest battery zone. Ignores implausible readings.
pub fn classify_zones<'a>(zones: impl IntoIterator<Item = (&'a str, i32)>) -> Temps {
    let mut out = Temps::default();
    for (kind, mc) in zones {
        if !(-40_000..=150_000).contains(&mc) { continue }
        let lower = kind.to_ascii_lowercase();
        let target = if lower.contains("batt") || lower == "bms" {
            &mut out.battery_mc
        } else {
            &mut out.soc_mc
        };
        *target = Some(target.map_or(mc, |prev| prev.max(mc)));
    }
    out
}

/// Thermal state machine with hysteresis bands so ceilings never flap:
/// - Warm:     trip >= 65 C SoC or >= 39 C battery; clear < 60 C and < 37 C
/// - Hot:      trip >= 75 C SoC or >= 42 C battery; clear < 70 C and < 40 C
/// - Critical: trip >= 85 C SoC or >= 45 C battery; clear < 80 C and < 43 C
#[derive(Clone, Debug, Default)]
pub struct Thermal {
    level: Level,
}

impl Thermal {
    pub fn level(&self) -> Level { self.level }

    /// Updates the thermal level; returns `true` when the level changed.
    pub fn update(&mut self, t: Temps) -> bool {
        let soc = t.soc_mc.unwrap_or(i32::MIN);
        let bat = t.battery_mc.unwrap_or(i32::MIN);
        let tripped = if soc >= 85_000 || bat >= 45_000 {
            Level::Critical
        } else if soc >= 75_000 || bat >= 42_000 {
            Level::Hot
        } else if soc >= 65_000 || bat >= 39_000 {
            Level::Warm
        } else {
            Level::Normal
        };
        let next = if tripped > self.level {
            tripped
        } else {
            let mut cur = self.level;
            if cur == Level::Critical && soc < 80_000 && bat < 43_000 { cur = Level::Hot; }
            if cur == Level::Hot && soc < 70_000 && bat < 40_000 { cur = Level::Warm; }
            if cur == Level::Warm && soc < 60_000 && bat < 37_000 { cur = Level::Normal; }
            cur
        };
        let changed = next != self.level;
        self.level = next;
        changed
    }
}

/// GPU ceiling percentage of max frequency; dark screen always clamps to min (0%).
pub fn gpu_pct(level: Level, dark: bool) -> u32 {
    if dark { return 0 }
    match level {
        Level::Normal => 100,
        Level::Warm => 55,
        Level::Hot => 30,
        Level::Critical => 0,
    }
}

/// CPU ceiling percentage of max frequency; at Warm only big/mid clusters throttle.
pub fn cpu_pct(level: Level, is_little: bool) -> u32 {
    match level {
        Level::Normal => 100,
        Level::Warm => if is_little { 100 } else { 75 },
        Level::Hot => 55,
        Level::Critical => 40,
    }
}

/// Parses whitespace-separated frequencies from sysfs, sorted ascending.
pub fn parse_freqs(text: &str) -> Vec<u64> {
    let mut freqs: Vec<u64> = text.split_whitespace().filter_map(|w| w.parse::<u64>().ok()).collect();
    freqs.sort_unstable();
    freqs.dedup();
    freqs
}

/// Picks the closest available frequency to `pct`% of `max` within `[min, max]`.
/// When `available` is empty, returns the clamped target directly.
pub fn pick_freq(available: &[u64], min: u64, max: u64, pct: u32) -> u64 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    let target = if pct == 0 {
        lo
    } else if pct >= 100 {
        hi
    } else {
        ((hi as u128 * pct as u128) / 100) as u64
    }.clamp(lo, hi);
    if available.is_empty() { return target }
    if pct == 0 { return available[0] }
    if pct >= 100 { return *available.last().unwrap() }
    // On a tie, prefer the lower OPP so thermal ceilings are respected.
    available.iter().copied().min_by_key(|&f| (f.abs_diff(target), f)).unwrap_or(target)
}

/// Formats the runtime status snapshot written to `$XDG_RUNTIME_DIR/azulejo-power-state.json`.
pub fn state_json(dark: bool, level: Level, temps: Temps, gpu_hz: Option<u64>) -> String {
    let v = serde_json::json!({
        "screen": if dark { "off" } else { "on" },
        "thermal": level.name(),
        "soc_c": temps.soc_c(),
        "battery_c": temps.battery_c(),
        "gpu_mhz": gpu_hz.map(|hz| (hz + 500_000) / 1_000_000),
    });
    format!("{v}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEETAH_GPU: [u64; 12] = [
        151_000_000, 202_000_000, 251_000_000, 302_000_000, 351_000_000, 400_000_000,
        471_000_000, 510_000_000, 572_000_000, 701_000_000, 762_000_000, 848_000_000,
    ];

    #[test]
    fn thermal_hysteresis_soc_and_battery() {
        let mut t = Thermal::default();
        assert_eq!(t.level(), Level::Normal);
        // Below Warm threshold stays Normal.
        assert!(!t.update(Temps { soc_mc: Some(64_900), battery_mc: Some(38_900) }));
        assert_eq!(t.level(), Level::Normal);
        // SoC >= 65 C trips Warm.
        assert!(t.update(Temps { soc_mc: Some(65_000), battery_mc: Some(35_000) }));
        assert_eq!(t.level(), Level::Warm);
        // Inside hysteresis band (60..65 C) stays Warm.
        assert!(!t.update(Temps { soc_mc: Some(60_000), battery_mc: Some(35_000) }));
        assert_eq!(t.level(), Level::Warm);
        // Below 60 C and battery < 37 C clears to Normal.
        assert!(t.update(Temps { soc_mc: Some(59_900), battery_mc: Some(36_900) }));
        assert_eq!(t.level(), Level::Normal);

        // Battery alone can drive Hot and Critical.
        assert!(t.update(Temps { soc_mc: Some(50_000), battery_mc: Some(42_000) }));
        assert_eq!(t.level(), Level::Hot);
        assert!(!t.update(Temps { soc_mc: Some(50_000), battery_mc: Some(40_500) }));
        assert_eq!(t.level(), Level::Hot);
        assert!(t.update(Temps { soc_mc: Some(50_000), battery_mc: Some(45_000) }));
        assert_eq!(t.level(), Level::Critical);
        // Dropping to 42.9 C clears Critical -> Hot, but 42.9 >= 40 stays Hot.
        assert!(t.update(Temps { soc_mc: Some(50_000), battery_mc: Some(42_900) }));
        assert_eq!(t.level(), Level::Hot);
        // Dropping to 36 C clears all the way to Normal in one step.
        assert!(t.update(Temps { soc_mc: Some(50_000), battery_mc: Some(36_000) }));
        assert_eq!(t.level(), Level::Normal);
    }

    #[test]
    fn screen_off_clamps_gpu_to_minimum_and_restores_on_light() {
        let min = CHEETAH_GPU[0];
        let max = *CHEETAH_GPU.last().unwrap();
        assert_eq!(pick_freq(&CHEETAH_GPU, min, max, gpu_pct(Level::Normal, true)), 151_000_000);
        assert_eq!(pick_freq(&CHEETAH_GPU, min, max, gpu_pct(Level::Normal, false)), 848_000_000);
        assert_eq!(pick_freq(&CHEETAH_GPU, min, max, gpu_pct(Level::Warm, false)), 471_000_000);
        assert_eq!(pick_freq(&CHEETAH_GPU, min, max, gpu_pct(Level::Hot, false)), 251_000_000);
        assert_eq!(pick_freq(&CHEETAH_GPU, min, max, gpu_pct(Level::Critical, false)), 151_000_000);
    }

    #[test]
    fn frequency_selection_from_opps_and_ranges() {
        let parsed = parse_freqs("848000000 151000000 471000000 151000000 bad\n");
        assert_eq!(parsed, vec![151_000_000, 471_000_000, 848_000_000]);
        // Tie prefers lower frequency.
        assert_eq!(pick_freq(&[400, 600, 1000], 400, 1000, 50), 400);
        // Missing OPP list falls back to continuous clamped range.
        assert_eq!(pick_freq(&[], 300_000, 2_000_000, cpu_pct(Level::Warm, true)), 2_000_000);
        assert_eq!(pick_freq(&[], 300_000, 2_000_000, cpu_pct(Level::Warm, false)), 1_500_000);
        assert_eq!(pick_freq(&[], 300_000, 2_000_000, cpu_pct(Level::Hot, true)), 1_100_000);
        assert_eq!(pick_freq(&[], 300_000, 2_000_000, cpu_pct(Level::Critical, false)), 800_000);
    }

    #[test]
    fn zone_classification_and_missing_sysfs() {
        let t = classify_zones([
            ("big-thermal", 46_000),
            ("isp-thermal", 53_400),
            ("max170xx_battery", 31_400),
            ("broken-sensor", 999_999),
        ]);
        assert_eq!((t.soc_c(), t.battery_c()), (Some(53), Some(31)));
        // Missing sysfs yields None temps and Normal level.
        let empty = classify_zones(std::iter::empty::<(&str, i32)>());
        assert_eq!(empty, Temps::default());
        let mut th = Thermal::default();
        assert!(!th.update(empty));
        assert_eq!(th.level(), Level::Normal);

        let j: serde_json::Value = serde_json::from_str(&state_json(false, Level::Warm, t, Some(471_000_000))).unwrap();
        assert_eq!((j["screen"].as_str(), j["thermal"].as_str(), j["soc_c"].as_i64(), j["battery_c"].as_i64(), j["gpu_mhz"].as_u64()),
            (Some("on"), Some("warm"), Some(53), Some(31), Some(471)));
        let j_empty: serde_json::Value = serde_json::from_str(&state_json(true, Level::Normal, empty, None)).unwrap();
        assert_eq!(j_empty["screen"].as_str(), Some("off"));
        assert!(j_empty["soc_c"].is_null() && j_empty["battery_c"].is_null() && j_empty["gpu_mhz"].is_null());
    }
}
