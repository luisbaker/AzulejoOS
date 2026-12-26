// SPDX-License-Identifier: MIT
//! AzulejoOS Calendar app: local agenda, month view, recurring events,
//! single-occurrence editing, undo, and next-event live tile.

pub mod model;

use std::{cell::RefCell, rc::Rc, sync::{Arc, Mutex}};

use azulejo::{alarms::{self, Alarms}, dates, phone::now_ms, tr, Tile};
use model::{
    new_event_id, normalize_time, parse_time, update_tile, CalendarEvent, CalendarStore, Date,
    Occurrence, Recurrence, UndoAction, REMINDERS,
};
use slint::ComponentHandle;

slint::include_modules!();

struct State {
    store: CalendarStore,
    tile: Tile,
    today: Date,
    view_year: i32,
    view_month: u32,
    selected: Date,
    editing_id: Option<String>,
    editing_occ_date: Option<String>,
    undo: Option<UndoAction>,
    /// What reminds with the app closed, by the system.
    alarms: Alarms,
    /// The reminders that were put off.
    snoozed: Arc<Mutex<Vec<(String, u64)>>>,
}

impl State {
    fn new(ui: &MainWindow) -> Self {
        let today = Date::today();
        let snoozed = Arc::<Mutex<Vec<(String, u64)>>>::default();
        let (weak, put_off) = (ui.as_weak(), snoozed.clone());
        let alarms = Alarms::open("azulejo.calendar", move |event| match event {
            alarms::Event::Snoozed(all) => *put_off.lock().unwrap() = all,
            alarms::Event::Kept(wakes) => {
                let _ = weak.upgrade_in_event_loop(move |ui| ui.set_reminder_problem(
                    if wakes { String::new() } else { tr("This phone can't wake up by itself: a reminder only rings while it's awake.") }.into()));
            }
            alarms::Event::Failed => {
                let _ = weak.upgrade_in_event_loop(|ui| ui.set_reminder_problem(tr("Reminders can't ring now: the phone's alarm service doesn't answer.").into()));
            }
        });
        State {
            store: CalendarStore::open(),
            tile: Tile::new("azulejo.calendar"),
            today,
            view_year: today.year,
            view_month: today.month,
            selected: today,
            editing_id: None,
            editing_occ_date: None,
            undo: None,
            alarms,
            snoozed,
        }
    }

    fn hand_over(&self) { self.alarms.set(self.store.to_ring(now_ms().max(0) as u64 / 1000)) }
    /// One that was put off isn't of use when its event changed.
    fn end_snoozed(&self, event: &str) {
        for (id, _) in self.snoozed.lock().unwrap().iter().filter(|(id, _)| id.split('@').next() == Some(event)) { self.alarms.cancel(id) }
    }

    fn sync_ui(&self, ui: &MainWindow) {
        let weekdays: Vec<slint::SharedString> = (0..7).map(|i| dates::short_day(i).into()).collect();
        ui.set_weekdays(azulejo::list(weekdays));

        let view_first = Date::new(self.view_year, self.view_month, 1).unwrap_or(self.today);
        ui.set_month_label(view_first.label_month_year().into());
        ui.set_selected_day_label(self.selected.label_long().into());

        let cells = self
            .store
            .month_grid(self.view_year, self.view_month, self.today, self.selected)
            .into_iter()
            .map(|c| DayCell {
                date: c.date.format().into(),
                label: c.date.day.to_string().into(),
                in_month: c.in_month,
                is_today: c.is_today,
                is_selected: c.is_selected,
                has_events: c.has_events,
            });
        ui.set_month_cells(azulejo::list(cells));

        let to_row = |occ: Occurrence| EventRow {
            id: occ.event_id.clone().into(),
            date: occ.date.format().into(),
            title: occ.title.clone().into(),
            subtitle: occ.subtitle().into(),
            detail: occ.date.label_short(self.today).into(),
            recurring: occ.recurrence != Recurrence::None,
        };

        let agenda = self.store.upcoming(self.today, 60).into_iter().map(to_row);
        ui.set_agenda(azulejo::list(agenda));

        let day_events = self
            .store
            .events_on(self.selected)
            .into_iter()
            .map(|occ| EventRow {
                id: occ.event_id.clone().into(),
                date: occ.date.format().into(),
                title: occ.title.clone().into(),
                subtitle: occ.subtitle().into(),
                detail: String::new().into(),
                recurring: occ.recurrence != Recurrence::None,
            });
        ui.set_day_events(azulejo::list(day_events));
        update_tile(&self.tile, &self.store, self.today);
    }

    fn persist_and_sync(&self, ui: &MainWindow) -> bool {
        let ok = self.store.save().is_ok();
        if !ok {
            ui.global::<App>()
                .invoke_say(tr("Couldn't save the calendar").into());
        }
        self.hand_over();
        self.sync_ui(ui);
        ok
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let state = Rc::new(RefCell::new(State::new(&ui)));
    state.borrow().hand_over();
    state.borrow().sync_ui(&ui);

    ui.on_new_event({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.editing_id = None;
            st.editing_occ_date = None;
            ui.set_editing_existing(false);
            ui.set_editing_recurring(false);
            ui.set_edit_single_occurrence(false);
            ui.set_edit_title("".into());
            ui.set_edit_date(st.selected.format().into());
            ui.set_edit_start("".into());
            ui.set_edit_end("".into());
            ui.set_edit_location("".into());
            ui.set_edit_notes("".into());
            ui.set_edit_recurrence(0);
            ui.set_edit_reminder(0);
            ui.set_title_error("".into());
            ui.set_date_error("".into());
            ui.set_time_error("".into());
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_open_event({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id, occ_date| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let Some(ev) = st.store.get(id.as_str()).cloned() else {
                return;
            };
            let is_recurring = ev.recurrence != Recurrence::None;
            st.editing_id = Some(ev.id.clone());
            st.editing_occ_date = Some(occ_date.to_string());
            ui.set_editing_existing(true);
            ui.set_editing_recurring(is_recurring);
            ui.set_edit_single_occurrence(is_recurring);
            ui.set_edit_title(ev.title.into());
            ui.set_edit_date(occ_date);
            ui.set_edit_start(ev.start_time.into());
            ui.set_edit_end(ev.end_time.into());
            ui.set_edit_location(ev.location.into());
            ui.set_edit_notes(ev.notes.into());
            ui.set_edit_recurrence(ev.recurrence.to_index());
            ui.set_edit_reminder(REMINDERS.iter().position(|r| *r == ev.reminder).unwrap_or(0) as i32);
            ui.set_title_error("".into());
            ui.set_date_error("".into());
            ui.set_time_error("".into());
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_select_day({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |date_str| {
            let ui = weak.unwrap();
            let Some(d) = Date::parse(date_str.as_str()) else {
                return;
            };
            let mut st = state.borrow_mut();
            st.selected = d;
            st.view_year = d.year;
            st.view_month = d.month;
            st.sync_ui(&ui);
        }
    });

    ui.on_prev_month({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let cur = Date::new(st.view_year, st.view_month, 1).unwrap_or(st.today);
            let prev = cur.add_months(-1);
            st.view_year = prev.year;
            st.view_month = prev.month;
            st.sync_ui(&ui);
        }
    });

    ui.on_next_month({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let cur = Date::new(st.view_year, st.view_month, 1).unwrap_or(st.today);
            let next = cur.add_months(1);
            st.view_year = next.year;
            st.view_month = next.month;
            st.sync_ui(&ui);
        }
    });

    ui.on_go_today({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.today = Date::today();
            st.selected = st.today;
            st.view_year = st.today.year;
            st.view_month = st.today.month;
            st.sync_ui(&ui);
        }
    });

    ui.on_save_event({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let title = ui.get_edit_title().trim().to_string();
            if title.is_empty() {
                ui.set_title_error(tr("Enter a title.").into());
                return;
            }
            let Some(date) = Date::parse(ui.get_edit_date().as_str()) else {
                ui.set_date_error(tr("Use YYYY-MM-DD for the date.").into());
                return;
            };
            let Some(start_time) = normalize_time(ui.get_edit_start().as_str()) else {
                ui.set_time_error(tr("Use HH:MM for times.").into());
                return;
            };
            let Some(end_time) = normalize_time(ui.get_edit_end().as_str()) else {
                ui.set_time_error(tr("Use HH:MM for times.").into());
                return;
            };
            if let (Some(s), Some(e)) = (parse_time(&start_time), parse_time(&end_time)) {
                if e <= s {
                    ui.set_time_error(tr("End time must be after start time.").into());
                    return;
                }
            }

            let mut st = state.borrow_mut();
            let location = ui.get_edit_location().trim().to_string();
            let notes = ui.get_edit_notes().trim().to_string();
            let reminder = REMINDERS.get(ui.get_edit_reminder() as usize).copied().flatten();
            if let Some(id) = &st.editing_id { st.end_snoozed(id) }
            let recurrence = Recurrence::from_index(ui.get_edit_recurrence());
            let single_only = ui.get_editing_recurring() && ui.get_edit_single_occurrence();

            if single_only {
                if let (Some(series_id), Some(occ_date)) =
                    (st.editing_id.clone(), st.editing_occ_date.clone())
                {
                    let standalone = CalendarEvent {
                        id: new_event_id(),
                        title,
                        date: date.format(),
                        start_time,
                        end_time,
                        location,
                        notes,
                        recurrence: Recurrence::None,
                        exceptions: Vec::new(),
                        reminder,
                    };
                    st.store
                        .edit_single_occurrence(&series_id, &occ_date, standalone);
                }
            } else {
                let (id, exceptions) = match st.editing_id.as_deref().and_then(|id| st.store.get(id))
                {
                    Some(existing) => (existing.id.clone(), existing.exceptions.clone()),
                    None => (new_event_id(), Vec::new()),
                };
                st.store.upsert(CalendarEvent {
                    id,
                    title,
                    date: date.format(),
                    start_time,
                    end_time,
                    location,
                    notes,
                    recurrence,
                    exceptions,
                    reminder,
                });
            }

            st.selected = date;
            st.view_year = date.year;
            st.view_month = date.month;
            if st.persist_and_sync(&ui) {
                ui.global::<App>().set_page(0);
            }
        }
    });

    ui.on_delete_event({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let Some(id) = st.editing_id.clone() else {
                return;
            };
            st.end_snoozed(&id);
            let single_only = ui.get_editing_recurring() && ui.get_edit_single_occurrence();
            let (undo, msg) = if single_only {
                let occ = st.editing_occ_date.clone().unwrap_or_default();
                (
                    st.store.delete_occurrence(&id, &occ),
                    tr("Occurrence removed"),
                )
            } else {
                (st.store.delete_event(&id), tr("Event deleted"))
            };
            st.undo = undo;
            st.persist_and_sync(&ui);
            ui.global::<App>().set_page(0);
            if st.undo.is_some() {
                ui.global::<App>().invoke_offer(msg.into(), tr("undo").into());
            }
        }
    });

    ui.global::<App>().on_acted({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            if let Some(action) = st.undo.take() {
                st.store.undo(action);
                st.persist_and_sync(&ui);
            }
        }
    });

    Ok(ui)
}
