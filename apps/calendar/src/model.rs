// SPDX-License-Identifier: MIT
//! Pure calendar model: civil dates, recurrence expansion, exception dates,
//! month grids, atomic JSON storage, and live-tile formatting.

use std::{fs, io, path::PathBuf};

use azulejo::{alarms, dates, paths, phone::now_ms, tr, Tile};
use serde::{Deserialize, Serialize};

/// A calendar date in the proleptic Gregorian calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        if !(1..=12).contains(&month) {
            return None;
        }
        let max_day = days_in_month(year, month);
        if day < 1 || day > max_day {
            return None;
        }
        Some(Date { year, month, day })
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let mut parts = s.split('-');
        let y: i32 = parts.next()?.parse().ok()?;
        let m: u32 = parts.next()?.parse().ok()?;
        let d: u32 = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        if !(1900..=2999).contains(&y) {
            return None;
        }
        Date::new(y, m, d)
    }

    pub fn format(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Current UTC date derived from system time.
    pub fn today() -> Self {
        let days = now_ms().div_euclid(86_400_000);
        Date::from_days(days)
    }

    /// Days since 1970-01-01 (Howard Hinnant's civil-to-days algorithm).
    pub fn to_days(self) -> i64 {
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400) as u64;
        let m = self.month as u64;
        let d = self.day as u64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe as i64 - 719_468
    }

    /// Civil date from days since 1970-01-01.
    pub fn from_days(z: i64) -> Self {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
        Date {
            year,
            month: m as u32,
            day: d as u32,
        }
    }

    /// Day of week where 0 = Monday .. 6 = Sunday.
    pub fn weekday(self) -> usize {
        // 1970-01-01 was a Thursday (index 3 in Monday-first week).
        (self.to_days() + 3).rem_euclid(7) as usize
    }

    pub fn add_days(self, delta: i64) -> Self {
        Date::from_days(self.to_days() + delta)
    }

    pub fn add_months(self, delta: i32) -> Self {
        let total = self.year * 12 + (self.month as i32 - 1) + delta;
        let year = total.div_euclid(12);
        let month = (total.rem_euclid(12) + 1) as u32;
        let day = self.day.min(days_in_month(year, month));
        Date { year, month, day }
    }

    /// Localized long date, e.g. "Saturday, 26 December".
    pub fn label_long(self) -> String {
        tr("{day}, {n} {month}")
            .replace("{day}", &dates::day(self.weekday()))
            .replace("{n}", &self.day.to_string())
            .replace("{month}", &dates::month((self.month - 1) as usize))
    }

    /// Localized month and year, e.g. "December 2026".
    pub fn label_month_year(self) -> String {
        tr("{month} {year}")
            .replace("{month}", &dates::month((self.month - 1) as usize))
            .replace("{year}", &self.year.to_string())
    }

    /// Short date like "26 Dec" (with year if different from `today`).
    pub fn label_short(self, today: Date) -> String {
        const SHORT_MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let m = tr(SHORT_MONTHS[(self.month - 1) as usize]);
        if self.year == today.year {
            format!("{} {m}", self.day)
        } else {
            format!("{} {m} {}", self.day, self.year)
        }
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Parses "HH:MM" (24-hour clock).
pub fn parse_time(s: &str) -> Option<(u32, u32)> {
    let s = s.trim();
    let (h, m) = s.split_once(':')?;
    if h.len() > 2 || m.len() != 2 {
        return None;
    }
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    if h < 24 && m < 60 {
        Some((h, m))
    } else {
        None
    }
}

pub fn normalize_time(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return Some(String::new());
    }
    let (h, m) = parse_time(s)?;
    Some(format!("{h:02}:{m:02}"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recurrence {
    #[default]
    None,
    Daily,
    Weekly,
    Monthly,
}

impl Recurrence {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Recurrence::Daily,
            2 => Recurrence::Weekly,
            3 => Recurrence::Monthly,
            _ => Recurrence::None,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            Recurrence::None => 0,
            Recurrence::Daily => 1,
            Recurrence::Weekly => 2,
            Recurrence::Monthly => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub date: String,
    #[serde(default)]
    pub start_time: String,
    #[serde(default)]
    pub end_time: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub recurrence: Recurrence,
    #[serde(default)]
    pub exceptions: Vec<String>,
    /// Minutes before it starts; none: no reminder.
    #[serde(default)]
    pub reminder: Option<u32>,
}

/// The reminders to choose from, in minutes; the first is none.
pub const REMINDERS: [Option<u32>; 5] = [None, Some(0), Some(10), Some(60), Some(24 * 60)];
/// What lasts all day is told in the morning.
const MORNING: (u32, u32) = (9, 0);
/// How many times ahead, for what doesn't repeat on days of the week alone.
const AHEAD: usize = 24;

impl CalendarEvent {
    /// Its reminders after `now`, in seconds since 1970, for the system to ring.
    pub fn to_ring(&self, now: u64) -> Vec<alarms::Alarm> {
        let (Some(before), Some(start)) = (self.reminder, Date::parse(&self.date)) else { return Vec::new() };
        let (h, m) = parse_time(&self.start_time).unwrap_or(MORNING);
        let at = |d: Date| Some(alarms::local(d.year, d.month, d.day, h, m)?.saturating_sub(u64::from(before) * 60));
        let label = if self.start_time.is_empty() { self.title.clone() } else { format!("{} · {}", self.start_time, self.title) };
        let alarm = |id: String, at: u64| alarms::Alarm { id: format!("{}@{id}", self.id), at, label: label.clone(), ..Default::default() };
        if matches!(self.recurrence, Recurrence::Daily | Recurrence::Weekly) && self.exceptions.is_empty() {
            let Some(first) = at(start) else { return Vec::new() };
            let minute = i64::from(h * 60 + m) - i64::from(before);
            let day = (start.weekday() as i64 + minute.div_euclid(24 * 60)).rem_euclid(7) as usize;
            let mut days = [self.recurrence == Recurrence::Daily; 7];
            days[day] = true;
            let of_day = minute.rem_euclid(24 * 60);
            let repeat = alarms::Repeat { hour: (of_day / 60) as u8, minute: (of_day % 60) as u8, days };
            return vec![alarms::Alarm { repeat: Some(repeat), ..alarm(String::new(), first.max(now)) }];
        }
        let from = start.max(Date::from_days(now as i64 / 86_400 - 1));
        (0..400)
            .map(|n| from.add_days(n))
            .filter(|d| self.occurs_on(*d))
            .filter_map(|d| at(d).filter(|t| *t > now).map(|t| alarm(d.format(), t)))
            .take(AHEAD)
            .collect()
    }

    /// Returns true if this event occurs on `target`.
    pub fn occurs_on(&self, target: Date) -> bool {
        let Some(start) = Date::parse(&self.date) else {
            return false;
        };
        if target < start {
            return false;
        }
        let target_str = target.format();
        if self.exceptions.iter().any(|d| d == &target_str) {
            return false;
        }
        match self.recurrence {
            Recurrence::None => target == start,
            Recurrence::Daily => true,
            Recurrence::Weekly => (target.to_days() - start.to_days()) % 7 == 0,
            Recurrence::Monthly => {
                let clamped = start.day.min(days_in_month(target.year, target.month));
                target.day == clamped
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub event_id: String,
    pub date: Date,
    pub title: String,
    pub start_time: String,
    pub end_time: String,
    pub location: String,
    pub notes: String,
    pub recurrence: Recurrence,
}

impl Occurrence {
    pub fn time_range(&self) -> String {
        match (self.start_time.is_empty(), self.end_time.is_empty()) {
            (true, _) => tr("All day"),
            (false, true) => self.start_time.clone(),
            (false, false) => format!("{} – {}", self.start_time, self.end_time),
        }
    }

    pub fn subtitle(&self) -> String {
        let time = self.time_range();
        if self.location.trim().is_empty() {
            time
        } else {
            format!("{time} · {}", self.location.trim())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonthCell {
    pub date: Date,
    pub in_month: bool,
    pub is_today: bool,
    pub is_selected: bool,
    pub has_events: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoAction {
    RestoreEvent(usize, CalendarEvent),
    RemoveException { series_id: String, date: String },
}

pub struct CalendarStore {
    path: PathBuf,
    events: Vec<CalendarEvent>,
}

impl CalendarStore {
    pub fn default_path() -> PathBuf {
        paths::app_data().join("azulejo.calendar").join("events.json")
    }

    pub fn open() -> Self {
        Self::open_at(Self::default_path())
    }

    pub fn open_at(path: PathBuf) -> Self {
        let events = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        CalendarStore { path, events }
    }

    pub fn events(&self) -> &[CalendarEvent] {
        &self.events
    }

    pub fn get(&self, id: &str) -> Option<&CalendarEvent> {
        self.events.iter().find(|e| e.id == id)
    }

    /// All that the system must ring from now on, the soonest first.
    pub fn to_ring(&self, now: u64) -> Vec<alarms::Alarm> {
        let mut all: Vec<_> = self.events.iter().flat_map(|e| e.to_ring(now)).collect();
        all.sort_by_key(|a| a.at);
        all.truncate(alarms::MOST);
        all
    }

    pub fn save(&self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(&self.events).map_err(io::Error::other)?;
        paths::write_atomic(&self.path, &json)
    }

    pub fn upsert(&mut self, event: CalendarEvent) {
        if let Some(existing) = self.events.iter_mut().find(|e| e.id == event.id) {
            *existing = event;
        } else {
            self.events.push(event);
        }
    }

    /// Splits a single occurrence out of a recurring series by recording an
    /// exception date on the series and inserting a standalone event.
    pub fn edit_single_occurrence(
        &mut self,
        series_id: &str,
        occ_date: &str,
        mut edited: CalendarEvent,
    ) -> bool {
        let Some(series) = self.events.iter_mut().find(|e| e.id == series_id) else {
            return false;
        };
        if !series.exceptions.iter().any(|d| d == occ_date) {
            series.exceptions.push(occ_date.to_string());
        }
        edited.recurrence = Recurrence::None;
        edited.exceptions.clear();
        self.events.push(edited);
        true
    }

    pub fn delete_event(&mut self, id: &str) -> Option<UndoAction> {
        let idx = self.events.iter().position(|e| e.id == id)?;
        let removed = self.events.remove(idx);
        Some(UndoAction::RestoreEvent(idx, removed))
    }

    pub fn delete_occurrence(&mut self, series_id: &str, occ_date: &str) -> Option<UndoAction> {
        let series = self.events.iter_mut().find(|e| e.id == series_id)?;
        if series.recurrence == Recurrence::None {
            return self.delete_event(series_id);
        }
        if !series.exceptions.iter().any(|d| d == occ_date) {
            series.exceptions.push(occ_date.to_string());
            Some(UndoAction::RemoveException {
                series_id: series_id.to_string(),
                date: occ_date.to_string(),
            })
        } else {
            None
        }
    }

    pub fn undo(&mut self, action: UndoAction) {
        match action {
            UndoAction::RestoreEvent(idx, ev) => {
                let pos = idx.min(self.events.len());
                self.events.insert(pos, ev);
            }
            UndoAction::RemoveException { series_id, date } => {
                if let Some(series) = self.events.iter_mut().find(|e| e.id == series_id) {
                    series.exceptions.retain(|d| d != &date);
                }
            }
        }
    }

    pub fn events_on(&self, date: Date) -> Vec<Occurrence> {
        let mut out: Vec<Occurrence> = self
            .events
            .iter()
            .filter(|e| e.occurs_on(date))
            .map(|e| Occurrence {
                event_id: e.id.clone(),
                date,
                title: e.title.clone(),
                start_time: e.start_time.clone(),
                end_time: e.end_time.clone(),
                location: e.location.clone(),
                notes: e.notes.clone(),
                recurrence: e.recurrence,
            })
            .collect();
        out.sort_by(|a, b| {
            (!a.start_time.is_empty())
                .cmp(&(!b.start_time.is_empty()))
                .then_with(|| a.start_time.cmp(&b.start_time))
                .then_with(|| a.title.cmp(&b.title))
        });
        out
    }

    pub fn upcoming(&self, from: Date, days: u32) -> Vec<Occurrence> {
        let mut out = Vec::new();
        for offset in 0..days {
            let d = from.add_days(offset as i64);
            out.extend(self.events_on(d));
        }
        out
    }

    pub fn next_event(&self, from: Date) -> Option<Occurrence> {
        self.upcoming(from, 90).into_iter().next()
    }

    /// Generates a 42-cell (6-week, Monday-first) month grid.
    pub fn month_grid(&self, year: i32, month: u32, today: Date, selected: Date) -> Vec<MonthCell> {
        let first = Date::new(year, month, 1).unwrap_or(today);
        let leading = first.weekday() as i64;
        let start = first.add_days(-leading);
        (0..42)
            .map(|i| {
                let d = start.add_days(i);
                let has_events = self.events.iter().any(|e| e.occurs_on(d));
                MonthCell {
                    date: d,
                    in_month: d.year == year && d.month == month,
                    is_today: d == today,
                    is_selected: d == selected,
                    has_events,
                }
            })
            .collect()
    }
}

/// Updates the calendar live tile with the next upcoming event.
pub fn update_tile(tile: &Tile, store: &CalendarStore, today: Date) {
    let today_count = store.events_on(today).len() as u32;
    match store.next_event(today) {
        Some(next) => {
            let when = if next.date == today {
                next.time_range()
            } else if next.start_time.is_empty() {
                next.date.label_short(today)
            } else {
                format!("{} · {}", next.date.label_short(today), next.start_time)
            };
            tile.update(today_count, &next.title, &when);
        }
        None => tile.clear(),
    }
}

pub fn new_event_id() -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("ev-{}-{n}", now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_event(id: &str, title: &str, date: &str, rec: Recurrence) -> CalendarEvent {
        CalendarEvent {
            id: id.into(),
            title: title.into(),
            date: date.into(),
            start_time: "09:30".into(),
            end_time: "10:30".into(),
            location: "Lisbon".into(),
            notes: String::new(),
            recurrence: rec,
            exceptions: Vec::new(),
            reminder: None,
        }
    }

    #[test]
    fn reminders_for_the_system() {
        let day = Date::parse("2027-03-01").unwrap(); // a Monday
        let now = alarms::local(2027, 2, 20, 12, 0).unwrap();
        let mut e = CalendarEvent {
            id: "e".into(), title: "Dentist".into(), date: day.format(), start_time: "00:05".into(), end_time: String::new(), location: String::new(),
            notes: String::new(), recurrence: Recurrence::None, exceptions: Vec::new(), reminder: None,
        };
        assert!(e.to_ring(now).is_empty());
        e.reminder = Some(10);
        let once = e.to_ring(now);
        assert_eq!((once.len(), once[0].at, once[0].id.as_str()), (1, alarms::local(2027, 2, 28, 23, 55).unwrap(), "e@2027-03-01"));
        assert!(e.to_ring(once[0].at).is_empty(), "it was");

        // The evening before, every week.
        e.recurrence = Recurrence::Weekly;
        let weekly = e.to_ring(now);
        let r = weekly[0].repeat.as_ref().unwrap();
        assert_eq!((weekly.len(), r.hour, r.minute, r.days), (1, 23, 55, [false, false, false, false, false, false, true]));
        assert_eq!(weekly[0].at, once[0].at, "not before the first");

        // One day is left out: each time by itself.
        e.exceptions = vec!["2027-03-08".into()];
        let some = e.to_ring(now);
        assert_eq!(some.len(), AHEAD);
        assert!(some.iter().all(|a| a.repeat.is_none() && a.id != "e@2027-03-08"));
    }

    #[test]
    fn leap_years_and_days_in_month() {
        assert!(!is_leap_year(1900));
        assert!(is_leap_year(2000));
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2025));
        assert!(!is_leap_year(2100));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2025, 2), 28);
        assert_eq!(days_in_month(2026, 4), 30);
        assert_eq!(days_in_month(2026, 12), 31);
        assert!(Date::new(2025, 2, 29).is_none());
        assert!(Date::new(2024, 2, 29).is_some());
    }

    #[test]
    fn civil_days_roundtrip_and_weekday() {
        let d = Date::parse("2026-12-26").unwrap();
        assert_eq!(Date::from_days(d.to_days()), d);
        assert_eq!(d.weekday(), 5); // Saturday
        let leap = Date::parse("2024-02-29").unwrap();
        assert_eq!(Date::from_days(leap.to_days()), leap);
        assert_eq!(leap.weekday(), 3); // Thursday
        assert_eq!(leap.add_days(1), Date::new(2024, 3, 1).unwrap());
    }

    #[test]
    fn month_grid_is_monday_first_with_42_cells() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = CalendarStore::open_at(dir.path().join("events.json"));
        store.upsert(sample_event("1", "Standup", "2026-12-26", Recurrence::None));
        let today = Date::new(2026, 12, 26).unwrap();
        let grid = store.month_grid(2026, 12, today, today);
        assert_eq!(grid.len(), 42);
        // 2026-12-01 is Tuesday (weekday 1), so cell 0 is 2026-11-30 (Monday).
        assert_eq!(grid[0].date, Date::new(2026, 11, 30).unwrap());
        assert!(!grid[0].in_month);
        assert_eq!(grid[1].date, Date::new(2026, 12, 1).unwrap());
        assert!(grid[1].in_month);
        let dec26 = grid.iter().find(|c| c.date == today).unwrap();
        assert!(dec26.is_today);
        assert!(dec26.is_selected);
        assert!(dec26.has_events);
    }

    #[test]
    fn recurrence_and_single_occurrence_edit_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = CalendarStore::open_at(dir.path().join("events.json"));
        store.upsert(sample_event("w1", "Team Sync", "2026-12-07", Recurrence::Weekly));
        store.upsert(sample_event("m1", "Rent", "2026-01-31", Recurrence::Monthly));

        assert_eq!(store.events_on(Date::new(2026, 12, 14).unwrap()).len(), 1);
        assert_eq!(store.events_on(Date::new(2026, 12, 15).unwrap()).len(), 0);
        // Monthly on the 31st clamps to Feb 28 in non-leap year 2026.
        assert_eq!(store.events_on(Date::new(2026, 2, 28).unwrap()).len(), 1);

        // Edit one occurrence without changing the series.
        let mut edited = sample_event("w1-ex", "Team Sync (Moved)", "2026-12-14", Recurrence::None);
        edited.start_time = "11:00".into();
        assert!(store.edit_single_occurrence("w1", "2026-12-14", edited));

        let dec14 = store.events_on(Date::new(2026, 12, 14).unwrap());
        assert_eq!(dec14.len(), 1);
        assert_eq!(dec14[0].title, "Team Sync (Moved)");
        let dec21 = store.events_on(Date::new(2026, 12, 21).unwrap());
        assert_eq!(dec21.len(), 1);
        assert_eq!(dec21[0].title, "Team Sync");

        // Delete one occurrence and undo.
        let undo = store.delete_occurrence("w1", "2026-12-21").unwrap();
        assert!(store.events_on(Date::new(2026, 12, 21).unwrap()).is_empty());
        assert_eq!(store.events_on(Date::new(2026, 12, 28).unwrap()).len(), 1);
        store.undo(undo);
        assert_eq!(store.events_on(Date::new(2026, 12, 21).unwrap()).len(), 1);
    }

    #[test]
    fn save_and_reload_events() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.json");
        let mut store = CalendarStore::open_at(path.clone());
        store.upsert(sample_event("e1", "Dentist", "2026-12-28", Recurrence::None));
        store.save().unwrap();

        let reloaded = CalendarStore::open_at(path);
        assert_eq!(reloaded.events().len(), 1);
        assert_eq!(reloaded.events()[0].title, "Dentist");
        let next = reloaded.next_event(Date::new(2026, 12, 26).unwrap()).unwrap();
        assert_eq!(next.title, "Dentist");
    }
}
