// SPDX-License-Identifier: MIT
//! Alarms that ring: shown over all else until someone snoozes or stops them.
//! azulejo-alarmd keeps the time, also while the phone sleeps.

use std::{cell::RefCell, thread};

use azulejo::{service, tr};
use chrono::TimeZone;
use serde_json::{json, Value};
use slint::ComponentHandle;

use crate::{MainWindow, Ring, Shell};

#[derive(Default)]
pub struct Rings {
    /// Those that ring, the first one first.
    all: RefCell<Vec<Value>>,
    /// The app that was in front, if one was.
    under: RefCell<Option<String>>,
}

pub fn follow(ui: &MainWindow) {
    let weak = ui.as_weak();
    service::follow("alarms", move |state| {
        let all = state.and_then(|s| s["ringing"].as_array().cloned()).unwrap_or_default();
        weak.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| s.rang(all))).is_ok()
    });
}

impl Shell {
    fn rang(&self, all: Vec<Value>) {
        if *self.rings.all.borrow() == all { return }
        *self.rings.all.borrow_mut() = all;
        self.show_ring();
    }

    pub fn show_ring(&self) {
        let ui = self.ui();
        let all = self.rings.all.borrow();
        let was = !ui.get_ring().id.is_empty();
        let ring = all.first().map(|a| {
            let text = |k: &str| a[k].as_str().unwrap_or("").to_string();
            let reminder = text("owner") == "azulejo.calendar";
            // What a reminder is about is for after the PIN, as with notifications.
            let hidden = reminder && ui.get_locked() && !ui.global::<crate::Device>().get_show_lock_preview();
            let title = if text("label").is_empty() || hidden { if reminder { tr("Reminder") } else { tr("Alarm") } } else { text("label") };
            let time = a["trigger_epoch_s"].as_i64().and_then(|t| chrono::Local.timestamp_opt(t, 0).single()).map_or(String::new(), |t| t.format("%H:%M").to_string());
            Ring { id: text("id").into(), title: title.into(), time: time.into(), minutes: (a["snooze_s"].as_u64().unwrap_or(300).clamp(60, 86_400) / 60) as i32, more: all.len() as i32 - 1 }
        }).unwrap_or_default();
        let is = !ring.id.is_empty();
        drop(all);
        if ui.get_ring() != ring { ui.set_ring(ring) }
        if is && !was {
            *self.rings.under.borrow_mut() = if ui.get_away() && !ui.get_locked() { self.last.borrow().clone() } else { None };
            thread::spawn(|| crate::focus(crate::ID));
        } else if was && !is {
            // Back to the app that was there.
            if let (Some(app), false) = (self.rings.under.take(), ui.get_locked()) {
                ui.invoke_leave();
                thread::spawn(move || crate::focus(&app));
            }
        }
    }

    /// The first one that rings: put off, or stopped.
    pub fn answer_ring(&self, snooze: bool) {
        if self.rings.all.borrow().is_empty() { return }
        let gone = self.rings.all.borrow_mut().remove(0);
        self.show_ring();
        let ui = self.ui.clone();
        thread::spawn(move || {
            let action = if snooze { "snooze" } else { "dismiss" };
            let mut request = json!({ "action": action, "id": gone["id"] });
            if snooze { request["snooze_s"] = gone["snooze_s"].as_u64().unwrap_or(300).clamp(60, 86_400).into() }
            if let Err(e) = service::ask("alarms", &request, 5) {
                eprintln!("azulejo-shell: the alarm: {e}");
                // Still there, unless the service itself is gone.
                let now = service::ask("alarms", &json!({ "action": "status" }), 5).ok().and_then(|s| s["ringing"].as_array().cloned()).unwrap_or_default();
                let _ = ui.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| s.rang(now)));
            }
        });
    }
}
