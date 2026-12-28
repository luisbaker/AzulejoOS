// SPDX-License-Identifier: MIT
//! When the screen goes dark and when the phone sleeps. Only the decisions:
//! `phone` does them. Times are the clock that stops while the phone sleeps.

#[cfg(target_os = "linux")]
pub mod phone;
pub mod thermal;

use std::time::Duration;

const fn secs(n: u64) -> Duration { Duration::from_secs(n) }

/// From dark to asleep.
const SETTLE: Duration = secs(5);
/// Awake after something other than the power button woke the phone: a call
/// or a message needs this to come in.
const VISIT: Duration = secs(15);
/// The press that woke the phone may arrive a second time, late.
const ECHO: Duration = Duration::from_millis(1500);
/// How often a dark phone looks whether it may sleep, or whether it rings.
pub const LOOK: Duration = secs(1);
/// The longest wait after a sleep that didn't happen.
const PATIENCE: Duration = secs(60);
/// Perceptual gamma for smooth backlight dimming.
const FADE_GAMMA: f32 = 2.2;
/// Delay between smooth backlight fade steps (~60 Hz).
pub const FADE_STEP: Duration = Duration::from_millis(16);
/// Number of steps for screen fade-out and fade-in (~288 ms total).
pub const FADE_STEPS: usize = 18;
#[cfg(any(target_os = "linux", test))]
const MENU_HOLD: Duration = Duration::from_millis(650);

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key { Down, Up }

#[cfg(any(target_os = "linux", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonAction { Toggle, Menu }

/// One input device. A hold that woke the display never turns into a menu.
#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
enum ButtonHold {
    #[default]
    Up,
    Pending(Duration),
    Consumed,
}

#[cfg(any(target_os = "linux", test))]
impl ButtonHold {
    fn key(&mut self, key: Key, now: Duration, dark: bool, accepted: bool) -> Option<ButtonAction> {
        match key {
            Key::Down if !matches!(self, Self::Up) => None,
            Key::Down if !accepted => { *self = Self::Consumed; None }
            Key::Down if dark => { *self = Self::Consumed; Some(ButtonAction::Toggle) }
            Key::Down => { *self = Self::Pending(now + MENU_HOLD); None }
            Key::Up => match std::mem::take(self) {
                Self::Pending(deadline) if now >= deadline => Some(ButtonAction::Menu),
                Self::Pending(_) => Some(ButtonAction::Toggle),
                _ => None,
            },
        }
    }

    fn deadline(&self) -> Option<Duration> {
        match self { Self::Pending(at) => Some(*at), _ => None }
    }

    fn tick(&mut self, now: Duration) -> Option<ButtonAction> {
        if self.deadline().is_some_and(|at| now >= at) {
            *self = Self::Consumed;
            Some(ButtonAction::Menu)
        } else { None }
    }

    fn cancel(&mut self) {
        if matches!(self, Self::Pending(_)) { *self = Self::Consumed; }
    }
}

/// Eased perceptual brightness ramp from `from_raw` to `to_raw` over `steps` frames.
pub fn fade_ramp(from_raw: u32, to_raw: u32, max_raw: u32, steps: usize) -> Vec<u32> {
    if max_raw == 0 { return Vec::new() }
    let from = from_raw.min(max_raw);
    let to = to_raw.min(max_raw);
    if steps == 0 || from == to { return vec![to] }
    let u_from = (from as f32 / max_raw as f32).powf(1.0 / FADE_GAMMA);
    let u_to = (to as f32 / max_raw as f32).powf(1.0 / FADE_GAMMA);
    (1..=steps).map(|i| {
        if i == steps { return to }
        let t = i as f32 / steps as f32;
        let eased = t * t * (3.0 - 2.0 * t);
        let u = (u_from + (u_to - u_from) * eased).clamp(0.0, 1.0);
        (u.powf(FADE_GAMMA) * max_raw as f32).round() as u32
    }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The power button went down.
    Button,
    On,
    Off,
    Toggle,
    /// Nobody touched the screen for the time set in Settings.
    Idle,
    /// The phone slept and is back.
    Woke { by_button: bool },
    /// The phone was asked to sleep and didn't.
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do { Light, Dark, Sleep }

/// What keeps a dark phone awake, in the order it is said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub ringing: bool,
    pub call: bool,
    /// An alarm that rings.
    pub alarm: bool,
    pub sound: bool,
    /// A package install or system update is running.
    pub update: bool,
    /// Another service holds a blocking systemd sleep inhibitor.
    pub inhibited: Option<String>,
    /// The cable joins the phone to a computer. A charger doesn't count.
    pub computer: bool,
    /// A driver in the middle of something, such as the modem's link.
    pub busy: Option<String>,
}

impl Facts {
    pub fn awake_for(&self) -> Option<String> {
        if self.call || self.ringing { return Some("a call".into()) }
        if self.alarm { return Some("an alarm".into()) }
        if self.sound { return Some("sound".into()) }
        if self.update { return Some("an update".into()) }
        if let Some(who) = &self.inhibited { return Some(format!("{who}, which asked to stay awake")) }
        if self.computer { return Some("the cable to a computer".into()) }
        self.busy.as_ref().map(|b| format!("{b}, which is busy"))
    }
}

#[derive(Default)]
pub struct Policy { dark: bool, sleep_at: Duration, deaf_until: Duration, refused: u32, rang: bool }

impl Policy {
    pub fn dark(&self) -> bool { self.dark }

    fn accepts_button(&self, now: Duration) -> bool { now >= self.deaf_until }

    /// Remember whether a call or an alarm was already ringing when the screen went dark.
    pub fn ringing(&mut self, now: bool) { self.rang = now }

    fn light(&mut self) -> Option<Do> {
        if !self.dark { return None }
        self.dark = false;
        Some(Do::Light)
    }
    fn darken(&mut self, now: Duration) -> Option<Do> {
        if self.dark { return None }
        (self.dark, self.sleep_at, self.refused) = (true, now + SETTLE, 0);
        Some(Do::Dark)
    }

    pub fn hear(&mut self, event: Event, now: Duration) -> Option<Do> {
        match event {
            Event::Button if !self.accepts_button(now) => None,
            Event::Button | Event::Toggle => if self.dark { self.light() } else { self.darken(now) },
            Event::On => self.light(),
            Event::Off | Event::Idle => self.darken(now),
            Event::Woke { by_button } => {
                (self.sleep_at, self.refused) = (now + VISIT, 0);
                if !by_button { return None }
                self.deaf_until = now + ECHO;
                self.light()
            }
            Event::Refused => {
                self.refused += 1;
                self.sleep_at = now + (secs(5) * 2u32.pow(self.refused.min(4))).min(PATIENCE);
                None
            }
        }
    }

    /// For a dark phone, every `LOOK`.
    pub fn look(&mut self, facts: &Facts, now: Duration) -> Option<Do> {
        let now_rings = facts.ringing || facts.alarm;
        let rings = now_rings && !self.rang;
        self.rang = now_rings;
        if !self.dark { return None }
        if rings { return self.light() }
        if facts.awake_for().is_some() || now < self.sleep_at { return None }
        Some(Do::Sleep)
    }
}

/// The time in Settings. Never less than a hand needs.
pub fn timeout(settings: &str) -> Duration {
    let set = serde_json::from_str::<serde_json::Value>(settings).ok().and_then(|v| v["screenOff"].as_u64());
    secs(set.unwrap_or(60).clamp(5, 3600))
}

/// Whether there is a call, and whether it rings, in what the modem's service says.
pub fn calls(state: &str) -> (bool, bool) {
    let v: serde_json::Value = serde_json::from_str(state).unwrap_or_default();
    let is = |want: fn(&str) -> bool| v["calls"].as_array().is_some_and(|c| c.iter().any(|c| c["state"].as_str().is_some_and(want)));
    (is(|s| s != "terminated"), is(|s| s == "ringing-in" || s == "waiting"))
}

/// How long an alarm nobody answers keeps the phone awake.
const ALARM_S: u64 = 600;

/// Whether an alarm rings, in what the alarm service says.
pub fn alarm(state: &str, now_s: u64) -> bool {
    let v: serde_json::Value = serde_json::from_str(state).unwrap_or_default();
    v["ringing"].as_array().is_some_and(|r| r.iter().any(|a| a["trigger_epoch_s"].as_u64().is_some_and(|t| now_s.saturating_sub(t) < ALARM_S)))
}

/// Whether interrupt `irq` is the power button, in /proc/interrupts.
pub fn is_button(interrupts: &str, irq: &str) -> bool {
    let irq = format!("{}:", irq.trim());
    interrupts.lines().any(|l| { let mut w = l.split_whitespace(); w.next() == Some(irq.as_str()) && w.next_back() == Some("KEY_POWER") })
}

/// Whether a systemd inhibitor file blocks sleep, returning who holds it.
pub fn inhibitor(text: &str) -> Option<String> {
    let (mut block, mut sleep, mut who) = (false, false, "");
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "MODE" => block = v.trim() == "block",
            "WHAT" => sleep = v.trim().split(':').any(|w| w == "sleep"),
            "WHO" => who = v.trim().trim_matches('"'),
            _ => {}
        }
    }
    (block && sleep).then(|| if who.is_empty() { "a program".into() } else { who.into() })
}

/// Whether `bit` is in one of the kernel's lists: hexadecimal, the last word first.
pub fn has_bit(words: &str, bit: usize) -> bool {
    words.split_whitespace().rev().nth(bit / 64).and_then(|w| u64::from_str_radix(w, 16).ok()).is_some_and(|w| w >> (bit % 64) & 1 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark_at(s: u64) -> Policy {
        let mut p = Policy::default();
        assert_eq!(p.hear(Event::Button, secs(s)), Some(Do::Dark));
        p
    }

    #[test]
    fn the_button_turns_the_screen_off_and_on() {
        let mut p = dark_at(1);
        assert!(p.dark());
        assert_eq!(p.hear(Event::Button, secs(2)), Some(Do::Light));
        assert_eq!(p.hear(Event::Button, secs(3)), Some(Do::Dark));
    }

    #[test]
    fn one_press_after_the_timeout_lights_it_and_leaves_it_so() {
        let mut p = Policy::default();
        assert_eq!(p.hear(Event::Idle, secs(60)), Some(Do::Dark));
        assert_eq!(p.hear(Event::Off, secs(61)), None);
        assert_eq!(p.hear(Event::Button, secs(90)), Some(Do::Light));
        assert_eq!(p.hear(Event::On, secs(90)), None);
        assert!(!p.dark());
    }

    #[test]
    fn an_alarm_lights_the_screen_once_and_not_for_ever() {
        let mut p = dark_at(1);
        let rings = Facts { alarm: true, ..Facts::default() };
        assert_eq!(p.look(&rings, secs(20)), Some(Do::Light));
        p.ringing(true);
        assert_eq!(p.hear(Event::Idle, secs(80)), Some(Do::Dark));
        assert_eq!(p.look(&rings, secs(90)), None, "neither lit again nor asleep");
        let state = r#"{"ringing": [{"trigger_epoch_s": 1000}]}"#;
        assert!(alarm(state, 1000) && alarm(state, 1599) && !alarm(state, 1600));
        assert!(!alarm(r#"{"ringing": []}"#, 1000) && !alarm("half a fi", 1000));
    }

    #[test]
    fn it_sleeps_soon_after_dark_and_never_when_lit() {
        let mut p = dark_at(10);
        assert_eq!(p.look(&Facts::default(), secs(14)), None);
        assert_eq!(p.look(&Facts::default(), secs(15)), Some(Do::Sleep));
        p.hear(Event::On, secs(16));
        assert_eq!(p.look(&Facts::default(), secs(500)), None);
    }

    #[test]
    fn a_call_sound_an_update_an_inhibitor_a_computer_or_a_busy_driver_keep_it_awake() {
        for f in [
            Facts { call: true, ..Facts::default() },
            Facts { alarm: true, ..Facts::default() },
            Facts { sound: true, ..Facts::default() },
            Facts { update: true, ..Facts::default() },
            Facts { inhibited: Some("omamobile-modem".into()), ..Facts::default() },
            Facts { computer: true, ..Facts::default() },
            Facts { busy: Some("modem".into()), ..Facts::default() },
        ] {
            let mut p = dark_at(0);
            p.ringing(f.alarm); // it was already heard
            assert!(f.awake_for().is_some());
            assert_eq!(p.look(&f, secs(1000)), None, "{f:?}");
            assert_eq!(p.look(&Facts::default(), secs(1001)), Some(Do::Sleep));
        }
    }

    #[test]
    fn a_call_that_comes_in_lights_the_screen_once() {
        let ring = Facts { ringing: true, call: true, ..Facts::default() };
        let mut p = dark_at(0);
        assert_eq!(p.look(&ring, secs(3)), Some(Do::Light));
        p.hear(Event::Button, secs(4)); // turned off by hand: it stays dark
        p.ringing(true);
        assert_eq!(p.look(&ring, secs(5)), None);
        assert_eq!(p.look(&Facts::default(), secs(20)), Some(Do::Sleep));
        assert_eq!(p.look(&ring, secs(21)), Some(Do::Light));
        // Answered while lit, then darkened later: a second call still lights it.
        p.hear(Event::Button, secs(30));
        p.ringing(false);
        assert_eq!(p.look(&ring, secs(31)), Some(Do::Light));
    }

    #[test]
    fn the_button_wakes_to_a_lit_screen_even_if_the_press_comes_again() {
        let mut p = dark_at(0);
        assert_eq!(p.hear(Event::Woke { by_button: true }, secs(9)), Some(Do::Light));
        assert_eq!(p.hear(Event::Button, secs(10)), None);
        assert_eq!(p.hear(Event::Button, secs(11)), Some(Do::Dark));
        // The press may also be first.
        let mut p = dark_at(0);
        assert_eq!(p.hear(Event::Button, secs(9)), Some(Do::Light));
        assert_eq!(p.hear(Event::Woke { by_button: true }, secs(9)), None);
        assert!(!p.dark());
    }

    #[test]
    fn a_tap_toggles_and_a_hold_opens_the_menu_once() {
        let mut hold = ButtonHold::default();
        let at = Duration::from_millis;
        assert_eq!(hold.key(Key::Down, at(0), false, true), None);
        assert_eq!(hold.deadline(), Some(MENU_HOLD));
        assert_eq!(hold.key(Key::Up, at(200), false, true), Some(ButtonAction::Toggle));
        assert_eq!(hold.key(Key::Down, at(1000), false, true), None);
        assert_eq!(hold.tick(at(1649)), None);
        assert_eq!(hold.tick(at(1650)), Some(ButtonAction::Menu));
        assert_eq!(hold.tick(at(2000)), None);
        assert_eq!(hold.key(Key::Up, at(2200), false, true), None);
        assert_eq!(hold.key(Key::Down, at(3000), false, true), None);
        assert_eq!(hold.key(Key::Up, at(3651), false, true), Some(ButtonAction::Menu));
    }

    #[test]
    fn a_wake_echo_and_a_cancelled_hold_do_not_open_the_menu() {
        let mut hold = ButtonHold::default();
        assert_eq!(hold.key(Key::Down, secs(0), true, true), Some(ButtonAction::Toggle));
        assert_eq!(hold.tick(secs(1)), None);
        assert_eq!(hold.key(Key::Up, secs(2), false, true), None);
        assert_eq!(hold.key(Key::Down, secs(3), false, false), None);
        assert_eq!(hold.tick(secs(4)), None);
        assert_eq!(hold.key(Key::Up, secs(5), false, true), None);
        assert_eq!(hold.key(Key::Down, secs(6), false, true), None);
        hold.cancel();
        assert_eq!(hold.tick(secs(7)), None);
        assert_eq!(hold.key(Key::Up, secs(8), true, true), None);
    }

    #[test]
    fn another_wake_stays_dark_and_goes_back_to_sleep() {
        let mut p = dark_at(0);
        assert_eq!(p.hear(Event::Woke { by_button: false }, secs(9)), None);
        assert_eq!(p.look(&Facts::default(), secs(20)), None);
        assert_eq!(p.look(&Facts::default(), secs(24)), Some(Do::Sleep));
    }

    #[test]
    fn a_refused_sleep_is_tried_again_less_and_less() {
        let mut p = dark_at(0);
        let mut now = secs(5);
        for wait in [10, 20, 40, 60, 60] {
            assert_eq!(p.look(&Facts::default(), now), Some(Do::Sleep));
            p.hear(Event::Refused, now);
            assert_eq!(p.look(&Facts::default(), now + secs(wait - 1)), None);
            now += secs(wait);
        }
    }

    #[test]
    fn what_the_files_say() {
        assert_eq!(timeout(r##"{"screenOff": 30, "accent": "#0072CE"}"##), secs(30));
        assert_eq!((timeout(""), timeout("{}"), timeout(r#"{"screenOff": 0}"#)), (secs(60), secs(60), secs(5)));
        assert_eq!(calls(r#"{"calls": []}"#), (false, false));
        assert_eq!(calls(r#"{"calls": [{"state": "terminated"}, {"state": "active"}]}"#), (true, false));
        assert_eq!(calls(r#"{"calls": [{"state": "ringing-in"}]}"#), (true, true));
        assert_eq!(calls("half a fi"), (false, false));
        let table = "           CPU0\n 111:  0  0  gpa10  1 Edge  KEY_VOLUMEDOWN\n 113: 26  0  gpa10  0 Edge  KEY_POWER\n";
        assert!(is_button(table, "113\n") && !is_button(table, "111") && !is_button(table, "13") && !is_button(table, ""));
        assert!(has_bit("260800000000003", 53) && !has_bit("3", 53));
        assert!(has_bit("10000000000000 0", 116) && !has_bit("0 10000000000000", 116));
        assert_eq!(inhibitor("WHAT=sleep:idle\nMODE=block\nWHO=omamobile-modem\n"), Some("omamobile-modem".into()));
        assert_eq!(inhibitor("WHAT=sleep\nMODE=block\nWHO=\"Package Manager\"\n"), Some("Package Manager".into()));
        assert_eq!(inhibitor("WHAT=sleep\nMODE=delay\nWHO=NetworkManager\n"), None);
        assert_eq!(inhibitor("WHAT=shutdown\nMODE=block\nWHO=pacman\n"), None);
        assert_eq!(inhibitor(""), None);
    }

    #[test]
    fn perceptual_fade_ramp_is_smooth_and_monotonic() {
        let max = 4095;
        let down = fade_ramp(2000, 0, max, FADE_STEPS);
        assert_eq!(down.len(), FADE_STEPS);
        assert_eq!(*down.last().unwrap(), 0);
        assert!(down[0] <= 2000);
        for w in down.windows(2) {
            assert!(w[1] <= w[0], "fade-out must be non-increasing: {} -> {}", w[0], w[1]);
        }
        // Perceptual gamma puts the midpoint well below linear half (1000).
        let mid = down[FADE_STEPS / 2 - 1];
        assert!(mid < 900, "midpoint should be perceptually curved, got {mid}");

        let up = fade_ramp(0, 2000, max, FADE_STEPS);
        assert_eq!(up.len(), FADE_STEPS);
        assert_eq!(*up.last().unwrap(), 2000);
        for w in up.windows(2) {
            assert!(w[1] >= w[0], "fade-in must be non-decreasing: {} -> {}", w[0], w[1]);
        }

        // Edge cases: zero max, zero steps, equal endpoints, and clamping.
        assert!(fade_ramp(100, 0, 0, FADE_STEPS).is_empty());
        assert_eq!(fade_ramp(500, 500, 1000, FADE_STEPS), vec![500]);
        assert_eq!(fade_ramp(500, 0, 1000, 0), vec![0]);
        assert_eq!(*fade_ramp(9999, 5000, 1000, 5).last().unwrap(), 1000);
    }
}
