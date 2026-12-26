// SPDX-License-Identifier: MIT
//! Clock app: recurring alarms, countdown timer and stopwatch.

pub mod model;

use std::{cell::RefCell, rc::Rc, sync::mpsc, time::Duration};

use azulejo::{alarms::{self, Alarms}, dates, phone::now_ms, tr, Tile};
use chrono::{Datelike, Local};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::model::{
    format_clock_time, format_countdown, format_stopwatch, Alarm, ClockStore, SNOOZED, SNOOZE_OPTIONS, TIMER,
};

slint::include_modules!();

struct Editor {
    id: Option<String>,
    hour: u8,
    minute: u8,
    days: [bool; 7],
    snooze_minutes: u8,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            id: None,
            hour: 7,
            minute: 30,
            days: [false; 7],
            snooze_minutes: 10,
        }
    }
}

struct State {
    store: ClockStore,
    tile: Tile,
    editor: Editor,
    /// What rings with the app closed, by the system.
    alarms: Alarms,
}

impl State {
    /// The system rings what is set now.
    fn hand_over(&self) { self.alarms.set(self.store.to_ring(now_ms())) }
    /// Ends one that rings or waits after a snooze.
    fn end(&self, id: &str) {
        self.alarms.cancel(id);
        self.alarms.cancel(&format!("{id}{SNOOZED}"));
    }
    fn heard(&mut self, ui: &MainWindow, event: alarms::Event) {
        match event {
            alarms::Event::Kept(true) => ui.set_alarm_problem(Default::default()),
            alarms::Event::Kept(false) => ui.set_alarm_problem(tr("This phone can't wake up by itself: an alarm only rings while it's awake.").into()),
            alarms::Event::Failed => ui.set_alarm_problem(tr("Alarms can't ring now: the phone's alarm service doesn't answer.").into()),
            alarms::Event::Snoozed(all) => if self.store.snoozed_there(&all) {
                let _ = self.store.save();
                self.show_alarms(ui);
            }
        }
    }

    fn update_tile(&self) {
        let now = Local::now();
        match self.store.next_alarm(now) {
            Some((alarm, at)) => {
                let time = format_clock_time(at);
                let day = day_label(at, now);
                let body = if alarm.label.trim().is_empty() {
                    day
                } else {
                    format!("{day} · {}", alarm.label.trim())
                };
                self.tile.update(self.store.enabled_alarm_count(), &time, &body);
            }
            None => self.tile.clear(),
        }
    }

    fn sync_all(&self, ui: &MainWindow) {
        self.sync_alarms(ui);
        self.sync_live(ui);
    }

    fn sync_alarms(&self, ui: &MainWindow) {
        self.hand_over();
        self.show_alarms(ui);
    }

    fn show_alarms(&self, ui: &MainWindow) {
        let now = Local::now();
        let now_epoch = now.timestamp_millis();
        ui.set_alarms(azulejo::list(self.store.data.alarms.iter().map(|a| {
            let mut parts = Vec::new();
            if !a.label.trim().is_empty() {
                parts.push(a.label.trim().to_string());
            }
            parts.push(repeat_summary(&a.days));
            if let Some(until) = a.snoozed_until_ms {
                if until > now_epoch {
                    parts.push(tr("snoozed"));
                }
            }
            AlarmRow {
                id: a.id.clone().into(),
                time: a.formatted_time().into(),
                summary: parts.join(" · ").into(),
                enabled: a.enabled,
            }
        })));
        let next_text = match self.store.next_alarm(now) {
            Some((alarm, at)) => {
                let time = format_clock_time(at);
                let day = day_label(at, now);
                if alarm.label.trim().is_empty() {
                    tr("Next alarm: {time} · {day}")
                        .replace("{time}", &time)
                        .replace("{day}", &day)
                } else {
                    tr("Next alarm: {time} · {day} · {label}")
                        .replace("{time}", &time)
                        .replace("{day}", &day)
                        .replace("{label}", alarm.label.trim())
                }
            }
            None => String::new(),
        };
        ui.set_next_alarm_text(next_text.into());
        self.update_tile();
    }

    fn sync_live(&self, ui: &MainWindow) {
        let now = now_ms();
        let rem = self.store.data.timer.current_remaining_ms(now);
        let (h, m, s) = self.store.data.timer.duration_hms();
        ui.set_timer_display(format_countdown(rem).into());
        ui.set_timer_running(self.store.data.timer.running);
        ui.set_timer_finished(self.store.data.timer.finished);
        ui.set_timer_hours(h as i32);
        ui.set_timer_minutes(m as i32);
        ui.set_timer_seconds(s as i32);

        let elapsed = self.store.data.stopwatch.elapsed_ms(now);
        ui.set_stopwatch_display(format_stopwatch(elapsed).into());
        ui.set_stopwatch_running(self.store.data.stopwatch.running);
        ui.set_stopwatch_has_time(elapsed > 0 || !self.store.data.stopwatch.laps.is_empty());
        ui.set_laps(azulejo::list(self.store.data.stopwatch.laps.iter().map(|l| LapRow {
            title: tr("Lap {}").replace("{}", &l.number.to_string()).into(),
            split: format!("+{}", format_stopwatch(l.split_ms)).into(),
            total: format_stopwatch(l.total_ms).into(),
        })));
    }

    fn sync_editor(&self, ui: &MainWindow) {
        ui.set_edit_new(self.editor.id.is_none());
        ui.set_edit_hour(i32::from(self.editor.hour));
        ui.set_edit_minute(i32::from(self.editor.minute));
        ui.set_edit_days(azulejo::list(self.editor.days));
        ui.set_edit_snooze(i32::from(self.editor.snooze_minutes));
    }
}

fn day_label(at: chrono::DateTime<Local>, now: chrono::DateTime<Local>) -> String {
    let diff = (at.date_naive() - now.date_naive()).num_days();
    match diff {
        0 => tr("Today"),
        1 => tr("Tomorrow"),
        _ => dates::short_day(at.weekday().num_days_from_monday() as usize),
    }
}

fn repeat_summary(days: &[bool; 7]) -> String {
    let count = days.iter().filter(|&&d| d).count();
    if count == 0 {
        return tr("Once");
    }
    if count == 7 {
        return tr("Every day");
    }
    if days[0..5].iter().all(|&d| d) && !days[5] && !days[6] {
        return tr("Weekdays");
    }
    if days[5] && days[6] && days[0..5].iter().all(|&d| !d) {
        return tr("Weekends");
    }
    (0..7)
        .filter(|&i| days[i])
        .map(dates::short_day)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let day_labels: Vec<slint::SharedString> = (0..7).map(|i| dates::short_day(i).into()).collect();
    ui.set_day_labels(azulejo::list(day_labels));

    let mut store = ClockStore::open();
    // Catch up if a running timer already expired while the app was closed.
    let settled = store.settle(Local::now());
    if store.data.timer.tick(now_ms()) || settled {
        let _ = store.save();
    }

    let (tell, told) = mpsc::channel();
    let state = Rc::new(RefCell::new(State {
        alarms: Alarms::open("azulejo.clock", move |e| { let _ = tell.send(e); }),
        store,
        tile: Tile::new("azulejo.clock"),
        editor: Editor::default(),
    }));
    state.borrow().sync_all(&ui);

    // Periodic refresh for active stopwatch / countdown timer.
    let ticker = Rc::new(Timer::default());
    let weak = ui.as_weak();
    let state_tick = state.clone();
    let turns = std::cell::Cell::new(0);
    ticker.start(TimerMode::Repeated, Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut s = state_tick.borrow_mut();
        for event in told.try_iter() { s.heard(&ui, event) }
        // One that rang just now, with the app open. Once a second will do.
        turns.set((turns.get() + 1) % 20);
        if turns.get() == 0 && s.store.settle(Local::now()) {
            let _ = s.store.save();
            s.show_alarms(&ui);
        }
        let active = s.store.data.stopwatch.running || s.store.data.timer.running;
        if !active {
            return;
        }
        let finished = s.store.data.timer.tick(now_ms());
        if finished {
            let _ = s.store.save();
            ui.global::<App>().invoke_say(tr("Time's up").into());
        }
        s.sync_live(&ui);
    });

    // Keep the timer alive as long as the window lives via a callback capture.
    let _keep_ticker = ticker.clone();

    ui.on_open_alarm({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if id.is_empty() {
                s.editor = Editor::default();
                ui.set_edit_label(slint::SharedString::new());
            } else if let Some(a) = s.store.data.alarms.iter().find(|a| a.id == id.as_str()).cloned() {
                s.editor = Editor {
                    id: Some(a.id),
                    hour: a.hour,
                    minute: a.minute,
                    days: a.days,
                    snooze_minutes: a.snooze_minutes,
                };
                ui.set_edit_label(a.label.into());
            } else {
                return;
            }
            s.sync_editor(&ui);
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_toggle_alarm({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id, enabled| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if !enabled { s.end(&id) }
            if !s.store.toggle_alarm(id.as_str(), enabled) {
                ui.global::<App>().invoke_say(tr("Clock data couldn't be saved").into());
            }
            s.sync_alarms(&ui);
        }
    });

    ui.on_adjust_edit_hour({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |delta| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            s.editor.hour = (i32::from(s.editor.hour) + delta).rem_euclid(24) as u8;
            s.sync_editor(&ui);
        }
    });

    ui.on_adjust_edit_minute({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |delta| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            s.editor.minute = (i32::from(s.editor.minute) + delta).rem_euclid(60) as u8;
            s.sync_editor(&ui);
        }
    });

    ui.on_toggle_edit_day({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if let Ok(i) = usize::try_from(index) {
                if i < 7 {
                    s.editor.days[i] = !s.editor.days[i];
                    s.sync_editor(&ui);
                }
            }
        }
    });

    ui.on_set_edit_snooze({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |minutes| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            let mins = minutes.clamp(1, 60) as u8;
            if SNOOZE_OPTIONS.contains(&mins) {
                s.editor.snooze_minutes = mins;
                s.sync_editor(&ui);
            }
        }
    });

    ui.on_save_alarm({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let label = ui.get_edit_label().trim().to_string();
            let mut s = state.borrow_mut();
            let id = s.editor.id.clone().unwrap_or_else(|| now_ms().to_string());
            let mut alarm = Alarm::new(id, s.editor.hour, s.editor.minute);
            alarm.label = label;
            alarm.days = s.editor.days;
            alarm.snooze_minutes = s.editor.snooze_minutes;
            alarm.enabled = true;
            s.end(&alarm.id);
            if !s.store.upsert_alarm(alarm) {
                ui.global::<App>().invoke_say(tr("Clock data couldn't be saved").into());
            }
            s.sync_alarms(&ui);
            ui.global::<App>().set_page(0);
        }
    });

    ui.on_delete_alarm({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            let Some(id) = s.editor.id.clone() else { return };
            s.end(&id);
            let saved = s.store.delete_alarm(&id);
            s.sync_alarms(&ui);
            ui.global::<App>().set_page(0);
            if saved && s.store.has_deleted() {
                ui.global::<App>().invoke_offer(tr("Alarm deleted").into(), tr("undo").into());
            } else if !saved {
                ui.global::<App>().invoke_say(tr("Clock data couldn't be saved").into());
            }
        }
    });

    ui.on_snooze_editing({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            let Some(id) = s.editor.id.clone() else { return };
            let mins = s.editor.snooze_minutes;
            s.end(&id);
            let saved = s.store.snooze_alarm(&id, now_ms());
            s.sync_alarms(&ui);
            ui.global::<App>().set_page(0);
            if saved {
                ui.global::<App>().invoke_say(
                    tr("Snoozed for {} min").replace("{}", &mins.to_string()).into(),
                );
            } else {
                ui.global::<App>().invoke_say(tr("Clock data couldn't be saved").into());
            }
        }
    });

    ui.global::<App>().on_acted({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if !s.store.undo_delete() {
                ui.global::<App>().invoke_say(tr("Clock data couldn't be saved").into());
            }
            s.sync_alarms(&ui);
        }
    });

    ui.on_adjust_timer({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |dh, dm, ds| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if s.store.data.timer.running {
                return;
            }
            let (h, m, sec) = s.store.data.timer.duration_hms();
            let nh = (h as i32 + dh).rem_euclid(24) as u32;
            let nm = (m as i32 + dm).rem_euclid(60) as u32;
            let ns = (sec as i32 + ds).rem_euclid(60) as u32;
            s.store.data.timer.set_duration(nh, nm, ns);
            let _ = s.store.save();
            s.sync_live(&ui);
        }
    });

    ui.on_timer_toggle({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            let now = now_ms();
            if s.store.data.timer.running {
                s.store.data.timer.pause(now);
            } else {
                s.store.data.timer.start(now);
            }
            let _ = s.store.save();
            s.alarms.cancel(TIMER);
            s.hand_over();
            s.sync_live(&ui);
        }
    });

    ui.on_timer_reset({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            s.store.data.timer.reset();
            let _ = s.store.save();
            s.alarms.cancel(TIMER);
            s.hand_over();
            s.sync_live(&ui);
        }
    });

    ui.on_stopwatch_toggle({
        let (weak, state, _ticker) = (ui.as_weak(), state.clone(), _keep_ticker);
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            let now = now_ms();
            if s.store.data.stopwatch.running {
                s.store.data.stopwatch.pause(now);
            } else {
                s.store.data.stopwatch.start(now);
            }
            let _ = s.store.save();
            s.sync_live(&ui);
        }
    });

    ui.on_stopwatch_lap({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if s.store.data.stopwatch.lap(now_ms()).is_some() {
                let _ = s.store.save();
                s.sync_live(&ui);
            }
        }
    });

    ui.on_stopwatch_reset({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            s.store.data.stopwatch.reset();
            let _ = s.store.save();
            s.sync_live(&ui);
        }
    });

    Ok(ui)
}
