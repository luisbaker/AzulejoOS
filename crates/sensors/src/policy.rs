// SPDX-License-Identifier: MIT
//! Pure sans-I/O sensor policies: call proximity blanking, logarithmic
//! auto-brightness with hysteresis, orientation with tilt/angle hysteresis,
//! and haptic vibration patterns.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ------------------------------------------------------------ call proximity

/// How long `near` must stay steady before blanking the display during a call.
pub const NEAR_DEBOUNCE: Duration = Duration::from_millis(150);
/// How long `far` must stay steady before unblanking the display during a call.
pub const FAR_DEBOUNCE: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProximityAction {
    BlankNear,
    UnblankFar,
}

#[derive(Clone, Debug, Default)]
pub struct ProximityPolicy {
    blanked: bool,
    pending_near: Option<(bool, Duration)>,
}

impl ProximityPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_blanked(&self) -> bool {
        self.blanked
    }

    /// Evaluates proximity state against active call state at monotonic time `now`.
    /// Never blanks when `call_active` is false; immediately unblanks when a call ends.
    pub fn update(&mut self, call_active: bool, near: bool, now: Duration) -> Option<ProximityAction> {
        if !call_active {
            self.pending_near = None;
            if self.blanked {
                self.blanked = false;
                return Some(ProximityAction::UnblankFar);
            }
            return None;
        }

        if near == self.blanked {
            self.pending_near = None;
            return None;
        }

        let debounce = if near { NEAR_DEBOUNCE } else { FAR_DEBOUNCE };
        match self.pending_near {
            Some((target, since)) if target == near => {
                if now.saturating_sub(since) >= debounce {
                    self.pending_near = None;
                    self.blanked = near;
                    return Some(if near {
                        ProximityAction::BlankNear
                    } else {
                        ProximityAction::UnblankFar
                    });
                }
            }
            _ => {
                self.pending_near = Some((near, now));
            }
        }
        None
    }
}

/// Checks `/run/azulejo-modem/state.json` content for any live (non-terminated) call.
pub fn call_active_from_modem_json(text: &str) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    let Some(calls) = val.get("calls").and_then(Value::as_array) else {
        return false;
    };
    calls.iter().any(|call| {
        matches!(
            call.get("state").and_then(Value::as_str),
            Some("active" | "dialing" | "ringing-out" | "ringing-in" | "held" | "waiting")
        )
    })
}

// ----------------------------------------------------------- auto-brightness

pub const MIN_BRIGHTNESS: f64 = 0.05;
pub const MAX_BRIGHTNESS: f64 = 1.0;
/// Lux value that maps to full brightness.
pub const MAX_LUX: f64 = 10_000.0;
/// Deadband required to brighten (fraction of full scale).
pub const BRIGHTEN_HYSTERESIS: f64 = 0.04;
/// Wider deadband required to dim, preventing flicker under flickering indoor lamps.
pub const DIM_HYSTERESIS: f64 = 0.06;

/// Maps ambient lux (`>= 0`) onto a smooth logarithmic backlight fraction in `0.05..=1.0`.
pub fn lux_to_brightness(lux: f64) -> f64 {
    if !lux.is_finite() || lux <= 0.0 {
        return MIN_BRIGHTNESS;
    }
    let ratio = (lux + 1.0).log10() / (MAX_LUX + 1.0).log10();
    let clamped = ratio.clamp(0.0, 1.0);
    (MIN_BRIGHTNESS + clamped * (MAX_BRIGHTNESS - MIN_BRIGHTNESS)).clamp(MIN_BRIGHTNESS, MAX_BRIGHTNESS)
}

#[derive(Clone, Debug)]
pub struct AutoBrightnessPolicy {
    enabled: bool,
    current: Option<f64>,
}

impl Default for AutoBrightnessPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            current: None,
        }
    }
}

impl AutoBrightnessPolicy {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            current: None,
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.current = None;
        }
    }

    pub fn current_brightness(&self) -> Option<f64> {
        self.current
    }

    /// Feeds a new lux sample and returns `Some(fraction)` in `0.05..=1.0`
    /// only when auto-brightness is enabled and the change exceeds the deadband.
    pub fn update(&mut self, lux: f64) -> Option<f64> {
        if !self.enabled || !lux.is_finite() {
            return None;
        }
        let target = lux_to_brightness(lux);
        match self.current {
            None => {
                self.current = Some(target);
                Some(target)
            }
            Some(prev) => {
                let delta = target - prev;
                let threshold = if delta > 0.0 {
                    BRIGHTEN_HYSTERESIS
                } else {
                    DIM_HYSTERESIS
                };
                if delta.abs() >= threshold {
                    self.current = Some(target);
                    Some(target)
                } else {
                    None
                }
            }
        }
    }
}

// --------------------------------------------------------------- orientation

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Orientation {
    #[default]
    Portrait,
    LandscapeLeft,
    LandscapeRight,
    PortraitInverted,
}

impl Orientation {
    pub fn as_str(self) -> &'static str {
        match self {
            Orientation::Portrait => "portrait",
            Orientation::LandscapeLeft => "landscape-left",
            Orientation::LandscapeRight => "landscape-right",
            Orientation::PortraitInverted => "portrait-inverted",
        }
    }
}

/// Minimum ratio of in-plane gravity `hypot(ax, ay) / |g|` required to switch
/// orientation (ignores a phone lying nearly flat on a table).
pub const FLAT_RATIO_THRESHOLD: f64 = 0.5;
/// Hysteresis margin in degrees past the 45-degree diagonal before switching.
pub const ORIENTATION_HYSTERESIS_DEG: f64 = 15.0;

#[derive(Clone, Debug)]
pub struct OrientationPolicy {
    current: Orientation,
    rotation_lock: bool,
}

impl Default for OrientationPolicy {
    fn default() -> Self {
        Self {
            current: Orientation::Portrait,
            rotation_lock: false,
        }
    }
}

impl OrientationPolicy {
    pub fn new(rotation_lock: bool) -> Self {
        Self {
            current: Orientation::Portrait,
            rotation_lock,
        }
    }

    pub fn current(&self) -> Orientation {
        self.current
    }

    pub fn rotation_lock(&self) -> bool {
        self.rotation_lock
    }

    pub fn set_rotation_lock(&mut self, locked: bool) {
        self.rotation_lock = locked;
    }

    /// Updates orientation from accelerometer `(ax, ay, az)` in m/s^2 (or normalized G).
    /// Returns `Some(new_orientation)` only when orientation changes.
    pub fn update(&mut self, ax: f64, ay: f64, az: f64) -> Option<Orientation> {
        if self.rotation_lock || !ax.is_finite() || !ay.is_finite() || !az.is_finite() {
            return None;
        }
        let mag = (ax * ax + ay * ay + az * az).sqrt();
        if mag < 1e-3 {
            return None;
        }
        let planar = ax.hypot(ay);
        if planar / mag < FLAT_RATIO_THRESHOLD {
            return None;
        }

        // Angle in degrees where:
        //   0 deg   -> +Y (Portrait)
        //  +90 deg  -> +X (LandscapeLeft)
        //  -90 deg  -> -X (LandscapeRight)
        // +-180 deg -> -Y (PortraitInverted)
        let angle = ax.atan2(ay).to_degrees();
        let half = 45.0 - ORIENTATION_HYSTERESIS_DEG; // 30 deg clear zone around each cardinal axis

        let candidate = if angle.abs() <= half {
            Some(Orientation::Portrait)
        } else if (angle - 90.0).abs() <= half {
            Some(Orientation::LandscapeLeft)
        } else if (angle + 90.0).abs() <= half {
            Some(Orientation::LandscapeRight)
        } else if angle.abs() >= 180.0 - half {
            Some(Orientation::PortraitInverted)
        } else {
            // Inside the 30..60 degree hysteresis deadzone: keep current orientation.
            None
        };

        if let Some(next) = candidate {
            if next != self.current {
                self.current = next;
                return Some(next);
            }
        }
        None
    }
}

// ------------------------------------------------------------------- haptics

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HapticPattern {
    Tap,
    Notify,
    Ring,
    Alarm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HapticStep {
    Pulse { duration_ms: u32, strength: f32 },
    Pause { duration_ms: u32 },
}

impl HapticPattern {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "tap" => Some(Self::Tap),
            "notify" => Some(Self::Notify),
            "ring" => Some(Self::Ring),
            "alarm" => Some(Self::Alarm),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tap => "tap",
            Self::Notify => "notify",
            Self::Ring => "ring",
            Self::Alarm => "alarm",
        }
    }

    /// Returns the pulse/pause sequence for this haptic pattern.
    pub fn steps(self) -> Vec<HapticStep> {
        match self {
            Self::Tap => vec![HapticStep::Pulse {
                duration_ms: 15,
                strength: 0.5,
            }],
            Self::Notify => vec![
                HapticStep::Pulse {
                    duration_ms: 40,
                    strength: 0.7,
                },
                HapticStep::Pause { duration_ms: 60 },
                HapticStep::Pulse {
                    duration_ms: 40,
                    strength: 0.7,
                },
            ],
            Self::Ring => vec![
                HapticStep::Pulse {
                    duration_ms: 400,
                    strength: 0.9,
                },
                HapticStep::Pause { duration_ms: 300 },
                HapticStep::Pulse {
                    duration_ms: 400,
                    strength: 0.9,
                },
            ],
            Self::Alarm => vec![
                HapticStep::Pulse {
                    duration_ms: 600,
                    strength: 1.0,
                },
                HapticStep::Pause { duration_ms: 200 },
                HapticStep::Pulse {
                    duration_ms: 600,
                    strength: 1.0,
                },
            ],
        }
    }

    pub fn total_duration_ms(self) -> u32 {
        self.steps()
            .into_iter()
            .map(|s| match s {
                HapticStep::Pulse { duration_ms, .. } | HapticStep::Pause { duration_ms } => duration_ms,
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn proximity_never_blanks_without_active_call() {
        let mut p = ProximityPolicy::new();
        assert_eq!(p.update(false, true, ms(0)), None);
        assert_eq!(p.update(false, true, ms(500)), None);
        assert_eq!(p.update(false, true, ms(5000)), None);
        assert!(!p.is_blanked());
    }

    #[test]
    fn proximity_debounces_near_and_far_during_call() {
        let mut p = ProximityPolicy::new();
        // Near starts at t=100ms
        assert_eq!(p.update(true, true, ms(100)), None);
        // Still below NEAR_DEBOUNCE (150ms)
        assert_eq!(p.update(true, true, ms(200)), None);
        // Brief glitch back to far resets debounce
        assert_eq!(p.update(true, false, ms(220)), None);
        assert_eq!(p.update(true, true, ms(300)), None);
        assert_eq!(p.update(true, true, ms(450)), Some(ProximityAction::BlankNear));
        assert!(p.is_blanked());

        // Far starts at t=1000ms
        assert_eq!(p.update(true, false, ms(1000)), None);
        // Below FAR_DEBOUNCE (400ms)
        assert_eq!(p.update(true, false, ms(1300)), None);
        assert_eq!(p.update(true, false, ms(1400)), Some(ProximityAction::UnblankFar));
        assert!(!p.is_blanked());
    }

    #[test]
    fn proximity_unblanks_immediately_when_call_ends() {
        let mut p = ProximityPolicy::new();
        assert_eq!(p.update(true, true, ms(0)), None);
        assert_eq!(p.update(true, true, ms(200)), Some(ProximityAction::BlankNear));
        assert!(p.is_blanked());
        // Call ends while still near -> unblank immediately
        assert_eq!(p.update(false, true, ms(250)), Some(ProximityAction::UnblankFar));
        assert!(!p.is_blanked());
    }

    #[test]
    fn modem_json_call_detection() {
        assert!(!call_active_from_modem_json("{}"));
        assert!(!call_active_from_modem_json(r#"{"calls":[]}"#));
        assert!(!call_active_from_modem_json(
            r#"{"calls":[{"state":"terminated","direction":"outgoing"}]}"#
        ));
        assert!(call_active_from_modem_json(
            r#"{"calls":[{"state":"active","direction":"incoming"}]}"#
        ));
        assert!(call_active_from_modem_json(
            r#"{"calls":[{"state":"dialing","direction":"outgoing"}]}"#
        ));
    }

    #[test]
    fn auto_brightness_curve_is_monotonic_and_bounded() {
        assert!((lux_to_brightness(0.0) - MIN_BRIGHTNESS).abs() < 1e-9);
        assert!((lux_to_brightness(-5.0) - MIN_BRIGHTNESS).abs() < 1e-9);
        let b10 = lux_to_brightness(10.0);
        let b100 = lux_to_brightness(100.0);
        let b1000 = lux_to_brightness(1000.0);
        let b10000 = lux_to_brightness(10_000.0);
        assert!(MIN_BRIGHTNESS < b10 && b10 < b100 && b100 < b1000 && b1000 < b10000);
        assert!((b10000 - MAX_BRIGHTNESS).abs() < 1e-9);
        assert!((lux_to_brightness(50_000.0) - MAX_BRIGHTNESS).abs() < 1e-9);
    }

    #[test]
    fn auto_brightness_hysteresis_prevents_flicker() {
        let mut ab = AutoBrightnessPolicy::new(true);
        let initial = ab.update(100.0).expect("initial sample emits");
        // Small fluctuations around 100 lux stay within deadband
        assert_eq!(ab.update(105.0), None);
        assert_eq!(ab.update(95.0), None);
        assert_eq!(ab.update(110.0), None);
        // Large jump upwards emits
        let bright = ab.update(1000.0).expect("large brighten emits");
        assert!(bright > initial);
        // Large drop emits
        let dim = ab.update(10.0).expect("large dim emits");
        assert!(dim < initial);

        // Disabled mode emits nothing
        ab.set_enabled(false);
        assert_eq!(ab.update(10_000.0), None);
    }

    #[test]
    fn orientation_transitions_hysteresis_and_lock() {
        let mut op = OrientationPolicy::new(false);
        assert_eq!(op.current(), Orientation::Portrait);

        // Flat on a table (mostly Z) -> ignored
        assert_eq!(op.update(0.5, 0.5, 9.7), None);
        assert_eq!(op.current(), Orientation::Portrait);

        // Near 45 degrees (hysteresis deadzone) -> stays Portrait
        assert_eq!(op.update(7.0, 7.0, 0.0), None);
        assert_eq!(op.current(), Orientation::Portrait);

        // Clearly LandscapeLeft (+X)
        assert_eq!(op.update(9.8, 0.0, 0.0), Some(Orientation::LandscapeLeft));
        assert_eq!(op.update(9.8, 0.0, 0.0), None);

        // Clearly LandscapeRight (-X)
        assert_eq!(op.update(-9.8, 0.0, 0.0), Some(Orientation::LandscapeRight));

        // Clearly PortraitInverted (-Y)
        assert_eq!(op.update(0.0, -9.8, 0.0), Some(Orientation::PortraitInverted));

        // Rotation lock blocks changes
        op.set_rotation_lock(true);
        assert_eq!(op.update(0.0, 9.8, 0.0), None);
        assert_eq!(op.current(), Orientation::PortraitInverted);

        // Unlock allows returning to Portrait
        op.set_rotation_lock(false);
        assert_eq!(op.update(0.0, 9.8, 0.0), Some(Orientation::Portrait));
    }

    #[test]
    fn haptic_patterns_parse_and_have_expected_steps() {
        assert_eq!(HapticPattern::parse("tap"), Some(HapticPattern::Tap));
        assert_eq!(HapticPattern::parse("NOTIFY"), Some(HapticPattern::Notify));
        assert_eq!(HapticPattern::parse("ring"), Some(HapticPattern::Ring));
        assert_eq!(HapticPattern::parse("alarm"), Some(HapticPattern::Alarm));
        assert_eq!(HapticPattern::parse("unknown"), None);

        assert_eq!(HapticPattern::Tap.total_duration_ms(), 15);
        assert_eq!(HapticPattern::Notify.steps().len(), 3);
        assert!(HapticPattern::Alarm.total_duration_ms() > HapticPattern::Notify.total_duration_ms());
    }
}
