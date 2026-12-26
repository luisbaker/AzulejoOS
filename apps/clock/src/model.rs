// SPDX-License-Identifier: MIT
//! Pure state model and persistence for Clock: alarms, countdown timer and stopwatch.

use std::{fs, path::PathBuf};

use chrono::{DateTime, Datelike, Duration, Local, LocalResult, NaiveTime, TimeZone, Timelike};
use azulejo::{alarms, tr};
use serde::{Deserialize, Serialize};

/// The system's names for the timer, and for an alarm put off in the app.
pub const TIMER: &str = "timer";
pub const SNOOZED: &str = "#snoozed";

/// Supported snooze presets in minutes.
pub const SNOOZE_OPTIONS: [u8; 4] = [5, 10, 15, 30];

/// A single alarm entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub id: String,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub enabled: bool,
    /// Recurring days of the week, Monday (0) through Sunday (6).
    /// All `false` means a one-shot alarm for the next matching time.
    pub days: [bool; 7],
    pub snooze_minutes: u8,
    #[serde(default)]
    pub snoozed_until_ms: Option<i64>,
    /// The system put it off, where it rang, so it already knows.
    #[serde(default)]
    pub snoozed_there: bool,
    /// When one that rings once does: after that it is off.
    #[serde(default)]
    pub due_ms: Option<i64>,
}

impl Alarm {
    pub fn new(id: impl Into<String>, hour: u8, minute: u8) -> Self {
        Self {
            id: id.into(),
            hour: hour % 24,
            minute: minute % 60,
            label: String::new(),
            enabled: true,
            days: [false; 7],
            snooze_minutes: 10,
            snoozed_until_ms: None,
            snoozed_there: false,
            due_ms: None,
        }
    }

    pub fn formatted_time(&self) -> String {
        format!("{:02}:{:02}", self.hour % 24, self.minute % 60)
    }

    pub fn is_recurring(&self) -> bool {
        self.days.iter().any(|&d| d)
    }

    /// Computes the next local fire time strictly after `now`, or `None` if disabled.
    pub fn next_occurrence(&self, now: DateTime<Local>) -> Option<DateTime<Local>> {
        if !self.enabled {
            return None;
        }
        if let Some(snooze_ms) = self.snoozed_until_ms {
            if snooze_ms > now.timestamp_millis() {
                if let Some(dt) = Local.timestamp_millis_opt(snooze_ms).single() {
                    return Some(dt);
                }
            }
        }
        let target_time = NaiveTime::from_hms_opt(u32::from(self.hour % 24), u32::from(self.minute % 60), 0)?;
        let recurring = self.is_recurring();
        if let (Some(due), false) = (self.due_ms, recurring) {
            return if due > now.timestamp_millis() { Local.timestamp_millis_opt(due).single() } else { None };
        }
        for offset in 0..=7_i64 {
            let date = now.date_naive() + Duration::days(offset);
            let wd = date.weekday().num_days_from_monday() as usize;
            if recurring && !self.days[wd] {
                continue;
            }
            let naive = date.and_time(target_time);
            let candidate = resolve_local(naive)?;
            if candidate > now {
                return Some(candidate);
            }
        }
        None
    }

    /// Snoozes the alarm from `now_ms` by `self.snooze_minutes`.
    pub fn snooze(&mut self, now_ms: i64) {
        let mins = i64::from(self.snooze_minutes.max(1));
        self.enabled = true;
        self.snoozed_until_ms = Some(now_ms + mins * 60_000);
        self.snoozed_there = false;
    }

    /// From now on: one that rings once gets its day.
    pub fn arm(&mut self, now: DateTime<Local>) {
        self.due_ms = None;
        if !self.is_recurring() { self.due_ms = self.next_occurrence(now).map(|t| t.timestamp_millis()) }
    }

    pub fn dismiss_snooze(&mut self) {
        self.snoozed_until_ms = None;
    }
}

fn resolve_local(naive: chrono::NaiveDateTime) -> Option<DateTime<Local>> {
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt),
        LocalResult::Ambiguous(early, _) => Some(early),
        LocalResult::None => {
            // Spring-forward gap: advance by 1 hour to the next valid local instant.
            let shifted = naive + Duration::hours(1);
            match Local.from_local_datetime(&shifted) {
                LocalResult::Single(dt) => Some(dt),
                LocalResult::Ambiguous(early, _) => Some(early),
                LocalResult::None => None,
            }
        }
    }
}

/// One recorded stopwatch lap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lap {
    pub number: u32,
    pub split_ms: i64,
    pub total_ms: i64,
}

/// Persistent stopwatch state: stores wall-clock start time so elapsed time survives restarts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopwatchState {
    pub running: bool,
    pub accumulated_ms: i64,
    pub started_at_ms: Option<i64>,
    pub laps: Vec<Lap>,
}

impl StopwatchState {
    pub fn elapsed_ms(&self, now_ms: i64) -> i64 {
        let live = if self.running {
            self.started_at_ms.map_or(0, |start| (now_ms - start).max(0))
        } else {
            0
        };
        (self.accumulated_ms + live).max(0)
    }

    pub fn start(&mut self, now_ms: i64) {
        if !self.running {
            self.running = true;
            self.started_at_ms = Some(now_ms);
        }
    }

    pub fn pause(&mut self, now_ms: i64) {
        if self.running {
            self.accumulated_ms = self.elapsed_ms(now_ms);
            self.running = false;
            self.started_at_ms = None;
        }
    }

    pub fn lap(&mut self, now_ms: i64) -> Option<Lap> {
        let total_ms = self.elapsed_ms(now_ms);
        if total_ms == 0 && !self.running {
            return None;
        }
        let prev_total = self.laps.first().map_or(0, |l| l.total_ms);
        let number = self.laps.len() as u32 + 1;
        let lap = Lap {
            number,
            split_ms: (total_ms - prev_total).max(0),
            total_ms,
        };
        self.laps.insert(0, lap.clone());
        Some(lap)
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.accumulated_ms = 0;
        self.started_at_ms = None;
        self.laps.clear();
    }
}

/// Persistent countdown timer state: stores `ends_at_ms` so remaining time survives restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerState {
    pub duration_ms: i64,
    pub remaining_ms: i64,
    pub running: bool,
    pub ends_at_ms: Option<i64>,
    pub finished: bool,
}

impl Default for TimerState {
    fn default() -> Self {
        let default_ms = 5 * 60 * 1000;
        Self {
            duration_ms: default_ms,
            remaining_ms: default_ms,
            running: false,
            ends_at_ms: None,
            finished: false,
        }
    }
}

impl TimerState {
    pub fn set_duration(&mut self, hours: u32, minutes: u32, seconds: u32) {
        let total = (i64::from(hours) * 3600 + i64::from(minutes) * 60 + i64::from(seconds)) * 1000;
        self.duration_ms = total.clamp(0, 99 * 3600 * 1000 + 59 * 60 * 1000 + 59 * 1000);
        self.remaining_ms = self.duration_ms;
        self.running = false;
        self.ends_at_ms = None;
        self.finished = false;
    }

    pub fn duration_hms(&self) -> (u32, u32, u32) {
        let secs = (self.duration_ms.max(0) / 1000) as u32;
        (secs / 3600, (secs % 3600) / 60, secs % 60)
    }

    pub fn current_remaining_ms(&self, now_ms: i64) -> i64 {
        if self.running {
            self.ends_at_ms.map_or(self.remaining_ms, |end| (end - now_ms).max(0))
        } else {
            self.remaining_ms.max(0)
        }
    }

    pub fn start(&mut self, now_ms: i64) -> bool {
        if self.running {
            return true;
        }
        if self.finished || self.remaining_ms <= 0 {
            if self.duration_ms <= 0 {
                return false;
            }
            self.remaining_ms = self.duration_ms;
        }
        self.finished = false;
        self.running = true;
        self.ends_at_ms = Some(now_ms + self.remaining_ms);
        true
    }

    pub fn pause(&mut self, now_ms: i64) {
        if self.running {
            self.remaining_ms = self.current_remaining_ms(now_ms);
            self.running = false;
            self.ends_at_ms = None;
            if self.remaining_ms == 0 {
                self.finished = true;
            }
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.ends_at_ms = None;
        self.remaining_ms = self.duration_ms;
        self.finished = false;
    }

    /// Advances the timer to `now_ms`. Returns `true` if it just transitioned into `finished`.
    pub fn tick(&mut self, now_ms: i64) -> bool {
        if !self.running {
            return false;
        }
        let rem = self.current_remaining_ms(now_ms);
        if rem == 0 {
            self.running = false;
            self.ends_at_ms = None;
            self.remaining_ms = 0;
            self.finished = true;
            true
        } else {
            false
        }
    }
}

/// Complete persisted state for Clock.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockData {
    pub alarms: Vec<Alarm>,
    pub stopwatch: StopwatchState,
    pub timer: TimerState,
}

/// Manages `ClockData` persistence and undo buffer for deleted alarms.
pub struct ClockStore {
    file: PathBuf,
    pub data: ClockData,
    deleted: Option<(usize, Alarm)>,
}

impl ClockStore {
    pub fn open() -> Self {
        Self::at(azulejo::paths::app_data().join("azulejo.clock").join("clock.json"))
    }

    pub fn at(file: PathBuf) -> Self {
        let data = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<ClockData>(&text).ok())
            .unwrap_or_default();
        Self { file, data, deleted: None }
    }

    pub fn save(&self) -> bool {
        let Ok(json) = serde_json::to_string_pretty(&self.data) else {
            return false;
        };
        azulejo::paths::write_atomic(&self.file, &json).is_ok()
    }

    pub fn upsert_alarm(&mut self, mut alarm: Alarm) -> bool {
        alarm.arm(Local::now());
        if let Some(existing) = self.data.alarms.iter_mut().find(|a| a.id == alarm.id) {
            *existing = alarm;
        } else {
            self.data.alarms.push(alarm);
        }
        self.data.alarms.sort_by_key(|a| (a.hour, a.minute, a.id.clone()));
        self.save()
    }

    /// Turns off what rang while the app was closed. True when something changed.
    pub fn settle(&mut self, now: DateTime<Local>) -> bool {
        let before = self.data.alarms.clone();
        let now_ms = now.timestamp_millis();
        for a in &mut self.data.alarms {
            if a.snoozed_until_ms.is_some_and(|t| t <= now_ms) { (a.snoozed_until_ms, a.snoozed_there) = (None, false) }
            if !a.enabled || a.is_recurring() { continue }
            match a.due_ms {
                None => a.arm(now),
                Some(due) if due <= now_ms && a.snoozed_until_ms.is_none() => a.enabled = false,
                Some(_) => {}
            }
        }
        before != self.data.alarms
    }

    /// What was snoozed where it rang, by the names given to the system.
    pub fn snoozed_there(&mut self, all: &[(String, u64)]) -> bool {
        let before = self.data.alarms.clone();
        for a in &mut self.data.alarms {
            let until = all.iter().find(|(id, _)| id.strip_suffix(SNOOZED).unwrap_or(id) == a.id).map(|(_, at)| *at as i64 * 1000);
            if let Some(until) = until { (a.enabled, a.snoozed_until_ms, a.snoozed_there) = (true, Some(until), true) }
            else if a.snoozed_there { (a.snoozed_until_ms, a.snoozed_there) = (None, false) }
        }
        before != self.data.alarms
    }

    /// All that the system must ring from now on.
    pub fn to_ring(&self, now_ms: i64) -> Vec<alarms::Alarm> {
        let mut all = Vec::new();
        for a in self.data.alarms.iter().filter(|a| a.enabled) {
            let alarm = alarms::Alarm {
                id: a.id.clone(), at: now_ms as u64 / 1000, label: a.label.trim().into(), wakes: true, snooze_minutes: a.snooze_minutes.into(), repeat: None,
            };
            if a.is_recurring() {
                all.push(alarms::Alarm { repeat: Some(alarms::Repeat { hour: a.hour, minute: a.minute, days: a.days }), ..alarm.clone() });
            } else if let Some(due) = a.due_ms.filter(|d| *d > now_ms) {
                all.push(alarms::Alarm { at: due as u64 / 1000, ..alarm.clone() });
            }
            if let (Some(until), false) = (a.snoozed_until_ms.filter(|t| *t > now_ms), a.snoozed_there) {
                all.push(alarms::Alarm { id: format!("{}{SNOOZED}", a.id), at: until as u64 / 1000, ..alarm });
            }
        }
        if let (true, Some(end)) = (self.data.timer.running, self.data.timer.ends_at_ms) {
            all.push(alarms::Alarm { id: TIMER.into(), at: (end as u64).div_ceil(1000), label: tr("Time's up"), wakes: true, snooze_minutes: 1, repeat: None });
        }
        all
    }

    pub fn toggle_alarm(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(alarm) = self.data.alarms.iter_mut().find(|a| a.id == id) {
            alarm.enabled = enabled;
            alarm.arm(Local::now());
            if !enabled {
                alarm.snoozed_until_ms = None;
            }
            return self.save();
        }
        true
    }

    pub fn snooze_alarm(&mut self, id: &str, now_ms: i64) -> bool {
        if let Some(alarm) = self.data.alarms.iter_mut().find(|a| a.id == id) {
            alarm.snooze(now_ms);
            return self.save();
        }
        true
    }

    pub fn delete_alarm(&mut self, id: &str) -> bool {
        if let Some(pos) = self.data.alarms.iter().position(|a| a.id == id) {
            let removed = self.data.alarms.remove(pos);
            self.deleted = Some((pos, removed));
            return self.save();
        }
        true
    }

    pub fn has_deleted(&self) -> bool {
        self.deleted.is_some()
    }

    pub fn undo_delete(&mut self) -> bool {
        if let Some((pos, alarm)) = self.deleted.take() {
            let idx = pos.min(self.data.alarms.len());
            self.data.alarms.insert(idx, alarm);
            return self.save();
        }
        true
    }

    /// Returns the earliest upcoming enabled alarm and its local fire time.
    pub fn next_alarm(&self, now: DateTime<Local>) -> Option<(&Alarm, DateTime<Local>)> {
        self.data
            .alarms
            .iter()
            .filter_map(|alarm| alarm.next_occurrence(now).map(|at| (alarm, at)))
            .min_by_key(|(_, at)| *at)
    }

    pub fn enabled_alarm_count(&self) -> u32 {
        self.data.alarms.iter().filter(|a| a.enabled).count() as u32
    }
}

/// Formats stopwatch elapsed time as `MM:SS.cc` or `H:MM:SS.cc`.
pub fn format_stopwatch(ms: i64) -> String {
    let total_cs = ms.max(0) / 10;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let total_m = total_s / 60;
    let m = total_m % 60;
    let h = total_m / 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{cs:02}")
    } else {
        format!("{m:02}:{s:02}.{cs:02}")
    }
}

/// Formats countdown remaining time as `HH:MM:SS` (rounding partial seconds up while running).
pub fn format_countdown(ms: i64) -> String {
    let clamped = ms.max(0);
    let total_s = (clamped + 999) / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h:02}:{m:02}:{s:02}")
}

/// Formats an alarm fire time as `HH:MM`.
pub fn format_clock_time(dt: DateTime<Local>) -> String {
    format!("{:02}:{:02}", dt.hour(), dt.minute())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn local_at(year: i32, month: u32, day: u32, hour: u32, min: u32) -> DateTime<Local> {
        let naive = NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, min, 0)
            .unwrap();
        resolve_local(naive).unwrap()
    }

    #[test]
    fn recurring_and_oneshot_next_occurrence() {
        // 2026-12-28 is a Monday (weekday index 0).
        let mon_0800 = local_at(2026, 12, 28, 8, 0);

        // One-shot later today.
        let a1 = Alarm::new("1", 9, 30);
        assert_eq!(a1.next_occurrence(mon_0800), Some(local_at(2026, 12, 28, 9, 30)));

        // One-shot earlier than now -> tomorrow.
        let a2 = Alarm::new("2", 7, 0);
        assert_eq!(a2.next_occurrence(mon_0800), Some(local_at(2026, 12, 29, 7, 0)));

        // Recurring Wednesdays only (index 2) -> 2026-12-30.
        let mut a3 = Alarm::new("3", 6, 45);
        a3.days[2] = true;
        assert_eq!(a3.next_occurrence(mon_0800), Some(local_at(2026, 12, 30, 6, 45)));

        // Recurring Mondays only, already passed today -> next Monday (2027-01-04).
        let mut a4 = Alarm::new("4", 7, 0);
        a4.days[0] = true;
        assert_eq!(a4.next_occurrence(mon_0800), Some(local_at(2027, 1, 4, 7, 0)));

        // Disabled alarm returns None.
        let mut a5 = Alarm::new("5", 10, 0);
        a5.enabled = false;
        assert_eq!(a5.next_occurrence(mon_0800), None);
    }

    #[test]
    fn next_alarm_and_snooze() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ClockStore::at(dir.path().join("clock.json"));
        let now = local_at(2026, 12, 28, 8, 0);

        let mut early = Alarm::new("early", 9, 0);
        early.label = "Standup".into();
        let mut late = Alarm::new("late", 14, 0);
        late.label = "Lunch".into();
        assert!(store.upsert_alarm(late));
        assert!(store.upsert_alarm(early));
        store.data.alarms.iter_mut().for_each(|a| a.arm(now));

        let (next, at) = store.next_alarm(now).unwrap();
        assert_eq!(next.id, "early");
        assert_eq!(format_clock_time(at), "09:00");

        // Snooze `late` for 10 minutes from 08:00 -> 08:10, which is now earliest!
        assert!(store.snooze_alarm("late", now.timestamp_millis()));
        let (next, at) = store.next_alarm(now).unwrap();
        assert_eq!(next.id, "late");
        assert_eq!(format_clock_time(at), "08:10");

        // Delete with undo.
        assert!(store.delete_alarm("late"));
        assert!(store.has_deleted());
        assert_eq!(store.next_alarm(now).unwrap().0.id, "early");
        assert!(store.undo_delete());
        assert_eq!(store.data.alarms.len(), 2);
    }

    #[test]
    fn what_the_system_gets_and_what_it_says_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ClockStore::at(dir.path().join("clock.json"));
        let mut weekly = Alarm::new("weekly", 7, 0);
        weekly.days[0] = true;
        assert!(store.upsert_alarm(weekly) && store.upsert_alarm(Alarm::new("once", 9, 0)));
        let now = Local::now();
        let ms = now.timestamp_millis();
        let ring = store.to_ring(ms);
        assert_eq!(ring.len(), 2);
        assert!(ring.iter().any(|a| a.id == "weekly" && a.repeat.as_ref().is_some_and(|r| r.hour == 7 && r.days[0])));
        let once = ring.iter().find(|a| a.id == "once").unwrap().at;
        assert!(once > ms as u64 / 1000 && once <= ms as u64 / 1000 + 25 * 3600);

        // It rang with the app closed: off, and not again tomorrow.
        let after = now + Duration::hours(26);
        assert!(store.settle(after));
        assert!(!store.data.alarms.iter().find(|a| a.id == "once").unwrap().enabled);
        assert_eq!(store.to_ring(after.timestamp_millis()).len(), 1);

        // Snoozed over the lock: shown here, and not handed over twice.
        assert!(store.snoozed_there(&[("weekly".into(), ms as u64 / 1000 + 600)]));
        assert!(store.data.alarms.iter().any(|a| a.id == "weekly" && a.snoozed_until_ms.is_some()));
        assert_eq!(store.to_ring(ms).iter().filter(|a| a.id.starts_with("weekly")).count(), 1);
        assert!(store.snoozed_there(&[]));

        // Snoozed in the app: one more to ring.
        assert!(store.snooze_alarm("weekly", ms));
        assert!(store.to_ring(ms).iter().any(|a| a.id == "weekly#snoozed" && a.repeat.is_none()));

        store.data.timer.start(ms);
        assert!(store.to_ring(ms).iter().any(|a| a.id == TIMER));
        store.data.timer.reset();
        assert!(!store.to_ring(ms).iter().any(|a| a.id == TIMER));
    }

    #[test]
    fn stopwatch_persists_elapsed_time_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clock.json");
        {
            let mut store = ClockStore::at(file.clone());
            store.data.stopwatch.start(1_000);
            store.data.stopwatch.lap(3_500);
            assert!(store.save());
        }
        // Reopen 5 seconds after start: elapsed must be 5000ms.
        let mut reloaded = ClockStore::at(file);
        assert!(reloaded.data.stopwatch.running);
        assert_eq!(reloaded.data.stopwatch.elapsed_ms(6_000), 5_000);
        assert_eq!(reloaded.data.stopwatch.laps.len(), 1);
        assert_eq!(reloaded.data.stopwatch.laps[0].split_ms, 2_500);

        reloaded.data.stopwatch.pause(6_000);
        assert_eq!(reloaded.data.stopwatch.elapsed_ms(10_000), 5_000);
        assert_eq!(format_stopwatch(5_000), "00:05.00");

        reloaded.data.stopwatch.reset();
        assert_eq!(reloaded.data.stopwatch.elapsed_ms(10_000), 0);
        assert!(reloaded.data.stopwatch.laps.is_empty());
    }

    #[test]
    fn countdown_timer_persists_and_finishes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clock.json");
        {
            let mut store = ClockStore::at(file.clone());
            store.data.timer.set_duration(0, 1, 30);
            assert!(store.data.timer.start(10_000));
            assert!(store.save());
        }
        let mut reloaded = ClockStore::at(file);
        assert_eq!(reloaded.data.timer.current_remaining_ms(40_000), 60_000);
        assert_eq!(format_countdown(60_000), "00:01:00");
        assert!(!reloaded.data.timer.tick(40_000));

        // Past end time -> finishes cleanly.
        assert!(reloaded.data.timer.tick(105_000));
        assert!(reloaded.data.timer.finished);
        assert!(!reloaded.data.timer.running);
        assert_eq!(reloaded.data.timer.current_remaining_ms(105_000), 0);
        assert_eq!(format_countdown(0), "00:00:00");

        reloaded.data.timer.reset();
        assert!(!reloaded.data.timer.finished);
        assert_eq!(reloaded.data.timer.current_remaining_ms(105_000), 90_000);
    }
}
