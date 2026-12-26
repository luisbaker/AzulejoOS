// SPDX-License-Identifier: MIT
//! Notifications: azulejo-notifyd keeps them all, and this shows them on the
//! panel, the lock and the tiles. What comes over the desktop's bus is handed
//! to it as well, and so are texts and missed calls.

use std::{cell::{Cell, RefCell}, collections::HashSet, thread};

use azulejo::{service, tr};
use chrono::TimeZone;
use serde_json::{json, Value};
use slint::{ComponentHandle, Model};

use crate::{notice_of, Device, MainWindow, Notice, Shell, Shown};

/// One that waits, as the service has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub id: u64,
    pub app: String,
    pub app_id: String,
    pub tag: String,
    pub title: String,
    pub text: String,
    pub at: String,
    /// Nothing shows as it comes.
    low: bool,
    /// Told in quiet hours too.
    loud: bool,
    /// Its text is never on the lock.
    pub private: bool,
}

#[derive(Default)]
pub struct News {
    /// The oldest first.
    pub held: RefCell<Vec<Held>>,
    /// The number of the newest that was seen; none before the service spoke.
    newest: Cell<Option<u64>>,
    /// Those of the bus whose app wants to know of a tap.
    pub taps: RefCell<HashSet<u32>>,
}

/// The tags of what came over the bus while this program runs.
fn bus_prefix() -> String { format!("bus/{}/", std::process::id()) }
pub fn bus_tag(id: u32) -> String { format!("{}{id}", bus_prefix()) }
pub fn bus_id(tag: &str) -> Option<u32> { tag.strip_prefix(&bus_prefix())?.parse().ok() }

/// From the service's list, which has the newest first.
fn read(state: &Value) -> Vec<Held> {
    let one = |n: &Value| {
        let text = |k: &str| n[k].as_str().unwrap_or("").to_string();
        let at = n["timestamp_s"].as_i64().and_then(|t| chrono::Local.timestamp_opt(t, 0).single());
        Some(Held {
            id: n["id"].as_u64()?, app: text("app_name"), app_id: azulejo::packages::canonical_id(&text("app_id")).into(), tag: text("tag"), title: text("title"), text: text("body"),
            at: at.map_or(String::new(), |t| azulejo::when(t.timestamp_millis())),
            low: n["priority"] == "low",
            loud: n["priority"] == "urgent" || n["category"] == "call" || n["category"] == "alarm",
            private: n["private_on_lock"] == true,
        })
    };
    let mut all: Vec<_> = state["notifications"].as_array().into_iter().flatten().filter(|n| n["read"] != true).filter_map(one).collect();
    all.reverse();
    all
}

pub fn follow(ui: &MainWindow) {
    let weak = ui.as_weak();
    service::follow("notifications", move |state| {
        // Gone for a moment: what is on the panel stays until it's back.
        let Some(state) = state else { return true };
        weak.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| s.news(&state))).is_ok()
    });
}

/// Beside the window. What fails is still in the service, and comes back.
fn ask(request: Value) {
    thread::spawn(move || if let Err(e) = service::ask("notifications", &request, 5) {
        if e != service::NO_SERVICE { eprintln!("azulejo-shell: notifications: {e}") }
    });
}

impl Shown {
    /// Whether this is the app a notification came from. The name alone is only
    /// enough for the phone's own: an installed app can call itself anything.
    pub fn sent(&self, h: &Held) -> bool { self.id == h.app_id || (!self.own && !h.app.is_empty() && self.name == h.app) }
}

impl Shell {
    fn news(&self, state: &Value) {
        let quiet = self.ui().global::<Device>().get_quiet_hours();
        // The owner's setting is here; the service only follows it.
        if state["quiet_hours"].as_bool() != Some(quiet) { ask(json!({ "action": "set-quiet-hours", "enabled": quiet })) }
        let held = read(state);
        let before = self.news.newest.get();
        let last = held.iter().map(|h| h.id).max().unwrap_or(0);
        self.news.newest.set(Some(before.unwrap_or(0).max(last)));
        if *self.news.held.borrow() == held { return }
        let new = held.iter().rfind(|h| before.is_some_and(|b| h.id > b) && !h.low && (h.loud || !quiet)).map(|h| h.id);
        *self.news.held.borrow_mut() = held;
        self.show_news();
        let ui = self.ui();
        let (Some(id), false) = (new, ui.get_locked() || ui.get_panel() || !ui.global::<Device>().get_show_banners()) else { return };
        if let Some(mut n) = ui.get_notices().iter().find(|n| n.id == notice_of(id)) {
            n.text = n.text.replace('\n', " ").into();
            ui.set_banner(n)
        }
    }
    fn show_news(&self) {
        let ui = self.ui();
        if ui.get_banner().id != 0 && !self.news.held.borrow().iter().any(|h| notice_of(h.id) == ui.get_banner().id) { ui.set_banner(Notice::default()) }
        self.panel();
        self.place();
    }
    /// How many of an app wait, and the newest.
    pub fn news_of(&self, app: &Shown) -> (i32, Option<Held>) {
        let held = self.news.held.borrow();
        let mut its = held.iter().filter(|h| app.sent(h));
        let last = its.next_back().cloned();
        (its.count() as i32 + last.is_some() as i32, last)
    }

    pub fn set_quiet(&self, on: bool) {
        self.ui().global::<Device>().set_quiet_hours(on);
        self.setting("quietHours", on.into());
        ask(json!({ "action": "set-quiet-hours", "enabled": on }));
        self.panel();
    }

    /// By the owner: one, or all that are on the panel.
    pub fn dismiss(&self, id: Option<i32>) {
        let mut gone = Vec::new();
        self.news.held.borrow_mut().retain(|h| {
            let stays = id.is_some_and(|id| notice_of(h.id) != id);
            if !stays { gone.push((h.id, bus_id(&h.tag))) }
            stays
        });
        if gone.is_empty() { return }
        #[cfg(target_os = "linux")]
        if let Some(n) = &*self.notices.borrow() { gone.iter().filter_map(|g| g.1).for_each(|i| { self.news.taps.borrow_mut().remove(&i); n.closed(i, true) }) }
        ask(json!({ "action": "dismiss", "ids": gone.iter().map(|g| g.0).collect::<Vec<_>>() }));
        self.show_news();
    }
    /// By the app, over the bus.
    #[cfg(target_os = "linux")]
    pub fn took_back(&self, id: u32) {
        self.news.taps.borrow_mut().remove(&id);
        if let Some(n) = &*self.notices.borrow() { n.closed(id, false) }
    }
    pub fn open_notice(&self, id: i32) {
        let Some(h) = self.news.held.borrow().iter().find(|h| notice_of(h.id) == id).cloned() else { return };
        #[cfg(target_os = "linux")]
        if let (Some(i), Some(n)) = (bus_id(&h.tag).filter(|i| self.news.taps.borrow().contains(i)), &*self.notices.borrow()) { n.tapped(i) }
        self.dismiss(Some(id));
        let app = self.apps.borrow().iter().find(|a| a.sent(&h)).map(|a| a.id.clone());
        if let Some(app) = app { self.open(&app) }
    }
    /// What an app that isn't on the phone is called.
    pub fn stranger(h: &Held) -> String {
        if !h.app.is_empty() { h.app.clone() } else if h.app_id == crate::SYSTEM { tr("System") } else { h.app_id.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_service_says() {
        let state = json!({ "notifications": [
            { "id": 9, "app_id": "azulejo.messages", "title": "Ana", "body": "Hi", "timestamp_s": 1_700_000_000, "category": "message", "priority": "normal" },
            { "id": 8, "app_id": "x", "title": "Seen", "read": true },
            { "id": 7, "app_id": "azulejo.phone", "title": "Rui", "category": "call", "priority": "low", "private_on_lock": true },
            { "app_id": "no number" },
        ] });
        let held = read(&state);
        assert_eq!(held.iter().map(|h| h.id).collect::<Vec<_>>(), [7, 9], "the oldest first");
        assert!(held[0].low && held[0].loud && held[0].private && !held[1].loud);
        assert!(read(&json!({})).is_empty() && read(&json!({ "notifications": "?" })).is_empty());
        assert_eq!(bus_id(&bus_tag(12)), Some(12));
        assert_eq!(bus_id("bus/0/12"), None, "from before a restart");
    }
}
