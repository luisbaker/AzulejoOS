// SPDX-License-Identifier: MIT
//! Pure sans-I/O alarm and RTC wake scheduler.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{local, store::replace};

/// Default snooze duration in seconds (5 minutes) when not specified.
pub const DEFAULT_SNOOZE_S: u64 = 300;

/// The most an owner may have, and all owners together.
pub const MOST_OF_OWNER: usize = 128;
pub const MOST: usize = 512;
pub const MOST_LABEL: usize = 200;
const MOST_NAME: usize = 128;
const MOST_SNOOZE_S: u64 = 24 * 3600;
/// The year 2100. Later than that is a mistake, not an alarm.
const LAST_EPOCH_S: u64 = 4_102_444_800;
/// A repeating alarm this late isn't rung: the phone was off, or its clock wrong.
const TOO_LATE_S: u64 = 3600;

/// The same time on some days of the week, in the phone's time zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub hour: u8,
    pub minute: u8,
    /// Monday first.
    pub days: [bool; 7],
    /// Never before this.
    #[serde(default)]
    pub from_epoch_s: u64,
}

impl Repeat {
    pub fn next(&self, now_s: u64) -> Option<u64> {
        local::next(now_s.max(self.from_epoch_s.saturating_sub(1)), self.hour, self.minute, &self.days)
    }
}

fn default_snooze_s() -> u64 {
    DEFAULT_SNOOZE_S
}

fn default_wake_device() -> bool {
    true
}

/// A single scheduled alarm or reminder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub id: String,
    pub owner: String,
    pub trigger_epoch_s: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_wake_device")]
    pub wake_device: bool,
    #[serde(default = "default_snooze_s")]
    pub snooze_s: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// Put off by its user, and not where its owner set it.
    #[serde(default)]
    pub snoozed: bool,
}

impl Alarm {
    fn check(&self) -> Result<(), &'static str> {
        let name = |s: &str| s.len() <= MOST_NAME && !s.chars().any(char::is_control);
        if self.id.trim().is_empty() {
            return Err("Alarm id must not be empty");
        }
        if self.owner.trim().is_empty() {
            return Err("Alarm owner must not be empty");
        }
        if !name(&self.id) || !name(&self.owner) {
            return Err("Alarm id or owner is not valid");
        }
        if self.label.chars().count() > MOST_LABEL {
            return Err("Alarm label is too long");
        }
        if self.trigger_epoch_s == 0 {
            return Err("Alarm trigger_epoch_s must be greater than zero");
        }
        if self.trigger_epoch_s > LAST_EPOCH_S {
            return Err("Alarm trigger_epoch_s is too far away");
        }
        if self.snooze_s > MOST_SNOOZE_S {
            return Err("Alarm snooze_s is too long");
        }
        if let Some(r) = &self.repeat {
            if r.hour > 23 || r.minute > 59 || !r.days.contains(&true) || r.from_epoch_s > LAST_EPOCH_S {
                return Err("Alarm repeat is not valid");
            }
        }
        Ok(())
    }
}

/// Public state snapshot written atomically to `/run/azulejo-alarms/state.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmState {
    pub next_wake_epoch_s: Option<u64>,
    pub alarms: Vec<Alarm>,
    pub ringing: Vec<Alarm>,
    pub rtc_available: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PersistedData {
    #[serde(default)]
    alarms: Vec<Alarm>,
    #[serde(default)]
    ringing: Vec<Alarm>,
}

/// In-memory alarm scheduler with deterministic ordering and atomic JSON persistence.
#[derive(Clone, Debug, Default)]
pub struct Scheduler {
    alarms: Vec<Alarm>,
    ringing: Vec<Alarm>,
}

impl Scheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads persisted alarms from `path`, returning an empty scheduler if missing or invalid.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::new();
        };
        let Ok(mut data) = serde_json::from_str::<PersistedData>(&text) else {
            return Self::new();
        };
        sort_alarms(&mut data.alarms);
        sort_alarms(&mut data.ringing);
        Self {
            alarms: data.alarms,
            ringing: data.ringing,
        }
    }

    /// Persists the current alarms and ringing set atomically to `path`.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let data = PersistedData {
            alarms: self.alarms.clone(),
            ringing: self.ringing.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&data)
            .map_err(|e| io::Error::other(format!("failed to serialize alarms: {e}")))?;
        replace(path, &bytes, 0o600)
    }

    pub fn alarms(&self) -> &[Alarm] {
        &self.alarms
    }

    pub fn ringing(&self) -> &[Alarm] {
        &self.ringing
    }

    /// Schedules or replaces an alarm by `id`.
    pub fn set(&mut self, alarm: Alarm) -> Result<(), &'static str> {
        alarm.check()?;
        let others = || self.alarms.iter().filter(|a| a.id != alarm.id);
        if others().count() >= MOST || others().filter(|a| a.owner == alarm.owner).count() >= MOST_OF_OWNER {
            return Err("Too many alarms");
        }
        self.alarms.retain(|a| a.id != alarm.id);
        self.ringing.retain(|a| a.id != alarm.id);
        self.alarms.push(alarm);
        sort_alarms(&mut self.alarms);
        Ok(())
    }

    /// Puts `new` in the place of everything `owner` had. What rings goes on
    /// ringing, and what was snoozed stays so: `cancel` ends those.
    pub fn replace_owner(&mut self, owner: &str, new: Vec<Alarm>) -> Result<(), &'static str> {
        if owner.trim().is_empty() {
            return Err("Alarm owner must not be empty");
        }
        if new.iter().any(|a| a.owner != owner) {
            return Err("Alarm of another owner");
        }
        new.iter().try_for_each(Alarm::check)?;
        let mut kept: Vec<Alarm> = self.alarms.iter().filter(|a| a.owner != owner || a.snoozed).cloned().collect();
        if new.len() > MOST_OF_OWNER || kept.len() + new.len() > MOST {
            return Err("Too many alarms");
        }
        for alarm in new {
            match kept.iter_mut().find(|a| a.id == alarm.id) {
                Some(old) if old.owner != alarm.owner => return Err("Alarm id belongs to another owner"),
                // The snooze first, then as its owner has it now.
                Some(old) => (old.label, old.repeat, old.snooze_s) = (alarm.label, alarm.repeat, alarm.snooze_s),
                None => kept.push(alarm),
            }
        }
        self.alarms = kept;
        sort_alarms(&mut self.alarms);
        Ok(())
    }

    /// Cancels an alarm (whether scheduled or currently ringing). Returns true if found.
    pub fn cancel(&mut self, id: &str) -> bool {
        let before = self.alarms.len() + self.ringing.len();
        self.alarms.retain(|a| a.id != id);
        self.ringing.retain(|a| a.id != id);
        (self.alarms.len() + self.ringing.len()) < before
    }

    /// Advances the clock to `now_epoch_s`, moving all due alarms into `ringing`.
    /// Returns the alarms that started ringing on this tick.
    pub fn tick(&mut self, now_epoch_s: u64) -> Vec<Alarm> {
        let mut fired = Vec::new();
        let mut remaining = Vec::with_capacity(self.alarms.len());
        for mut alarm in self.alarms.drain(..) {
            let next = alarm.repeat.as_ref().and_then(|r| r.next(now_epoch_s));
            if alarm.trigger_epoch_s > now_epoch_s {
                // The clock or the time zone may have changed since it was set.
                if let (Some(next), false) = (next, alarm.snoozed) { alarm.trigger_epoch_s = next }
                remaining.push(alarm);
                continue;
            }
            let late = now_epoch_s - alarm.trigger_epoch_s > TOO_LATE_S;
            if let Some(next) = next {
                remaining.push(Alarm { trigger_epoch_s: next, snoozed: false, ..alarm.clone() });
                if late { continue }
            }
            alarm.snoozed = false;
            self.ringing.retain(|r| r.id != alarm.id);
            self.ringing.push(alarm.clone());
            fired.push(alarm);
        }
        self.alarms = remaining;
        sort_alarms(&mut self.alarms);
        sort_alarms(&mut self.ringing);
        fired
    }

    /// Dismisses a ringing alarm by `id`. Returns true if it was ringing.
    pub fn dismiss(&mut self, id: &str) -> bool {
        let before = self.ringing.len();
        self.ringing.retain(|a| a.id != id);
        self.ringing.len() < before
    }

    /// Snoozes a ringing alarm by `override_snooze_s` (or the alarm's own `snooze_s`),
    /// moving it back into scheduled `alarms`.
    pub fn snooze(
        &mut self,
        id: &str,
        now_epoch_s: u64,
        override_snooze_s: Option<u64>,
    ) -> Option<Alarm> {
        let pos = self.ringing.iter().position(|a| a.id == id)?;
        let mut alarm = self.ringing.remove(pos);
        let delay = override_snooze_s
            .filter(|&s| s > 0 && s <= MOST_SNOOZE_S)
            .unwrap_or_else(|| if alarm.snooze_s > 0 { alarm.snooze_s } else { DEFAULT_SNOOZE_S });
        alarm.trigger_epoch_s = now_epoch_s.saturating_add(delay);
        alarm.snoozed = true;
        self.alarms.retain(|a| a.id != alarm.id);
        self.alarms.push(alarm.clone());
        sort_alarms(&mut self.alarms);
        Some(alarm)
    }

    /// Computes the earliest upcoming `wake_device == true` epoch timestamp strictly
    /// after `now_epoch_s` (or the earliest scheduled wake alarm if none are strictly future).
    pub fn next_wake_epoch_s(&self, now_epoch_s: u64) -> Option<u64> {
        self.alarms
            .iter()
            .filter(|a| a.wake_device && a.trigger_epoch_s > now_epoch_s)
            .map(|a| a.trigger_epoch_s)
            .min()
    }

    /// Returns the earliest scheduled alarm trigger timestamp (waking or non-waking).
    pub fn next_trigger_epoch_s(&self) -> Option<u64> {
        self.alarms.iter().map(|a| a.trigger_epoch_s).min()
    }

    /// Builds the public `AlarmState` snapshot for `state.json` and IPC replies.
    pub fn snapshot(&self, now_epoch_s: u64, rtc_available: bool) -> AlarmState {
        AlarmState {
            next_wake_epoch_s: self.next_wake_epoch_s(now_epoch_s),
            alarms: self.alarms.clone(),
            ringing: self.ringing.clone(),
            rtc_available,
        }
    }
}

fn sort_alarms(list: &mut [Alarm]) {
    list.sort_by(|a, b| a.trigger_epoch_s.cmp(&b.trigger_epoch_s).then_with(|| a.id.cmp(&b.id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, trigger: u64, wake: bool) -> Alarm {
        Alarm {
            id: id.into(),
            owner: "azulejo.clock".into(),
            trigger_epoch_s: trigger,
            label: format!("Alarm {id}"),
            wake_device: wake,
            snooze_s: 300,
            repeat: None,
            snoozed: false,
        }
    }

    fn every_day(id: &str, now: u64) -> Alarm {
        let repeat = Repeat { hour: 7, minute: 0, days: [true; 7], from_epoch_s: 0 };
        Alarm { trigger_epoch_s: repeat.next(now).unwrap(), repeat: Some(repeat), ..sample(id, 1, true) }
    }

    #[test]
    fn a_repeating_alarm_rings_and_waits_for_the_next_day() {
        const NOW: u64 = 1_800_000_000;
        let mut s = Scheduler::new();
        s.set(every_day("daily", NOW)).unwrap();
        let first = s.alarms()[0].trigger_epoch_s;
        assert!(first > NOW && first <= NOW + 25 * 3600);
        assert_eq!(s.tick(first).len(), 1);
        let second = s.alarms()[0].trigger_epoch_s;
        assert!((23 * 3600..=25 * 3600).contains(&(second - first)), "{first} {second}");
        // Snoozed and rung again, it still comes back the next day.
        s.snooze("daily", first, Some(600)).unwrap();
        assert_eq!(s.alarms().len(), 1);
        assert_eq!(s.tick(first + 600).len(), 1);
        assert!(s.dismiss("daily"));
        assert_eq!(s.alarms()[0].trigger_epoch_s, second);
        assert!(!s.alarms()[0].snoozed);
        // The phone was off for days: nothing rings hours late.
        assert!(s.tick(second + 3 * 86_400 + 7200).is_empty());
        assert!(s.alarms()[0].trigger_epoch_s > second + 3 * 86_400);
    }

    #[test]
    fn an_owner_puts_all_its_alarms_at_once() {
        let mut s = Scheduler::new();
        s.set(sample("a", 1000, true)).unwrap();
        s.set(sample("b", 5000, true)).unwrap();
        s.set(Alarm { owner: "other".into(), ..sample("theirs", 6000, true) }).unwrap();
        s.tick(1000);
        s.snooze("a", 1000, None).unwrap();
        s.replace_owner("azulejo.clock", vec![sample("a", 90_000, true), sample("c", 7000, true)]).unwrap();
        let ids: Vec<_> = s.alarms().iter().map(|a| (a.id.as_str(), a.trigger_epoch_s)).collect();
        assert_eq!(ids, [("a", 1300), ("theirs", 6000), ("c", 7000)]);
        assert!(s.replace_owner("azulejo.clock", vec![sample("theirs", 1, true)]).is_err());
        assert!(s.replace_owner("other", vec![sample("x", 1, true)]).is_err());
        assert!(s.replace_owner("azulejo.clock", (0..=MOST_OF_OWNER).map(|i| sample(&i.to_string(), 9000, true)).collect()).is_err());
        assert_eq!(s.alarms().len(), 3, "a refused set changes nothing");
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        let mut s = Scheduler::new();
        for bad in [
            Alarm { label: "x".repeat(MOST_LABEL + 1), ..sample("a", 1000, true) },
            Alarm { trigger_epoch_s: u64::MAX, ..sample("a", 1000, true) },
            Alarm { snooze_s: u64::MAX, ..sample("a", 1000, true) },
            Alarm { id: "a\nb".into(), ..sample("a", 1000, true) },
            Alarm { id: "x".repeat(200), ..sample("a", 1000, true) },
            Alarm { repeat: Some(Repeat { hour: 24, minute: 0, days: [true; 7], from_epoch_s: 0 }), ..sample("a", 1000, true) },
            Alarm { repeat: Some(Repeat { hour: 7, minute: 0, days: [false; 7], from_epoch_s: 0 }), ..sample("a", 1000, true) },
        ] {
            assert!(s.set(bad).is_err());
        }
        assert!(s.alarms().is_empty());
    }

    #[test]
    fn computes_earliest_wake_device_epoch() {
        let mut s = Scheduler::new();
        // Non-waking alarm at 1000, waking alarms at 2000 and 1500
        s.set(sample("cal", 1000, false)).unwrap();
        s.set(sample("late", 2000, true)).unwrap();
        s.set(sample("early", 1500, true)).unwrap();

        assert_eq!(s.next_wake_epoch_s(500), Some(1500));
        assert_eq!(s.next_trigger_epoch_s(), Some(1000));
        assert_eq!(s.alarms().len(), 3);
        assert_eq!(s.alarms()[0].id, "cal");
        assert_eq!(s.alarms()[1].id, "early");
        assert_eq!(s.alarms()[2].id, "late");
    }

    #[test]
    fn tick_moves_due_alarms_to_ringing_then_snooze_and_dismiss() {
        let mut s = Scheduler::new();
        s.set(sample("morning", 1000, true)).unwrap();
        s.set(sample("meeting", 2000, false)).unwrap();

        // Not due yet
        assert!(s.tick(999).is_empty());
        assert!(s.ringing().is_empty());

        // Due at 1000
        let fired = s.tick(1000);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].id, "morning");
        assert_eq!(s.ringing().len(), 1);
        assert_eq!(s.alarms().len(), 1);
        assert_eq!(s.next_wake_epoch_s(1000), None);

        // Snooze for 600s -> moves back to scheduled at 1600
        let snoozed = s.snooze("morning", 1000, Some(600)).expect("snoozed");
        assert_eq!(snoozed.trigger_epoch_s, 1600);
        assert!(s.ringing().is_empty());
        assert_eq!(s.next_wake_epoch_s(1000), Some(1600));

        // Fires again at 1600, then dismiss
        assert_eq!(s.tick(1600).len(), 1);
        assert!(s.dismiss("morning"));
        assert!(!s.dismiss("morning"));
        assert!(s.ringing().is_empty());
    }

    #[test]
    fn cancel_removes_scheduled_or_ringing_alarm() {
        let mut s = Scheduler::new();
        s.set(sample("a", 1000, true)).unwrap();
        s.set(sample("b", 2000, true)).unwrap();
        s.tick(1000);

        assert!(s.cancel("a"));
        assert!(s.cancel("b"));
        assert!(!s.cancel("missing"));
        assert!(s.alarms().is_empty());
        assert!(s.ringing().is_empty());
    }

    #[test]
    fn rejects_invalid_alarms() {
        let mut s = Scheduler::new();
        assert!(s.set(sample("", 1000, true)).is_err());
        assert!(s.set(sample("a", 0, true)).is_err());
        let mut bad_owner = sample("a", 1000, true);
        bad_owner.owner = " ".into();
        assert!(s.set(bad_owner).is_err());
    }

    #[test]
    fn atomic_persistence_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("alarms.json");

        let mut s = Scheduler::new();
        s.set(sample("wake", 1_700_000_000, true)).unwrap();
        s.save(&path).unwrap();

        let loaded = Scheduler::load(&path);
        assert_eq!(loaded.alarms(), s.alarms());
        assert_eq!(loaded.ringing(), s.ringing());
    }
}
