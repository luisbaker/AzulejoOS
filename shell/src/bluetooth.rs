// SPDX-License-Identifier: MIT
//! Bluetooth, through azulejo-btd: the switch, what is near, pairing.
//! Addresses are never shown, nor written anywhere from here.

use std::thread;

use azulejo::service;
use serde_json::{json, Value};
use slint::ComponentHandle;

use crate::{Device, Gadget, MainWindow, Shell};

/// Pairing and connecting, one after the other, take the service this long at most.
const LONG: u64 = 60;

/// Nothing: the phone has no Bluetooth that works.
fn power(state: &Value) -> Option<bool> { (state["present"] == true).then(|| state["powered"] == true) }

/// Those that are paired, then those near that say what they are.
fn gadgets(state: &Value) -> Vec<Gadget> {
    if power(state) != Some(true) { return vec![] }
    let mut all: Vec<_> = state["devices"].as_array().into_iter().flatten().filter_map(|d| {
        let id = d["address"].as_str()?;
        let name = d["name"].as_str().unwrap_or("").trim();
        let paired = d["paired"] == true;
        // One without a name says its address instead.
        let nameless = name.is_empty() || name.replace('-', ":").eq_ignore_ascii_case(id);
        if nameless && !paired { return None }
        Some(Gadget {
            id: id.into(), name: if nameless { azulejo::tr("No name") } else { name.into() }.into(), paired, on: d["connected"] == true,
            battery: d["battery"].as_i64().filter(|b| (0..=100).contains(b)).map_or(-1, |b| b as i32),
        })
    }).collect();
    all.sort_by_key(|g| !g.paired);
    all
}

/// For the thread of the system's jobs.
pub fn is_on() -> Option<bool> { power(&service::ask("bluetooth", &json!({ "action": "status" }), LONG).ok()?) }
pub fn set(on: bool) -> bool { service::ask("bluetooth", &json!({ "action": "power", "enabled": on }), LONG).is_ok() }

pub fn follow(ui: &MainWindow) {
    let weak = ui.as_weak();
    service::follow("bluetooth", move |state| {
        let state = state.unwrap_or_default();
        weak.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| s.gadgets(&state))).is_ok()
    });
}

impl Shell {
    fn gadgets(&self, state: &Value) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        let was = self.bluetooth.replace(power(state));
        self.system.borrow_mut().bluetooth = power(state);
        d.set_searching(state["discovering"] == true);
        let all = gadgets(state);
        let mut open = d.get_gadget();
        match all.iter().find(|g| g.id == open.id) {
            Some(g) => open = g.clone(),
            None => (open.on, open.paired, open.battery) = (false, false, -1),
        }
        d.set_gadget(open);
        crate::put(d.get_gadgets(), all, |g| d.set_gadgets(g));
        self.panel();
        // On its page, and on only now: the switch showed it before it was.
        if was != Some(true) && ui.get_page() == 2 && ui.get_place() == "bluetooth" { self.search() }
    }

    /// The page is open: looks for what is near.
    pub fn search(&self) {
        if self.bluetooth.get() != Some(true) || self.ui().global::<Device>().get_pairing() { return }
        thread::spawn(|| { let _ = service::ask("bluetooth", &json!({ "action": "scan", "enabled": true }), LONG); });
    }

    /// "connect", which pairs first where that is needed, "disconnect" or "forget".
    pub fn gadget(&self, what: &str) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        if d.get_pairing() { return }
        let g = d.get_gadget();
        d.set_pairing(what == "connect");
        d.set_unpaired(false);
        let (id, what, weak) = (g.id.to_string(), what.to_string(), ui.as_weak());
        thread::spawn(move || {
            let ask = |what: &str| service::ask("bluetooth", &json!({ "action": what, "address": id }), LONG);
            let ok = (what != "connect" || g.paired || ask("pair").is_ok()) && ask(&what).is_ok();
            let _ = weak.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| {
                let d = ui.global::<Device>();
                d.set_pairing(false);
                if ok { return }
                if what == "connect" && ui.get_place() == "gadget" && d.get_gadget().id == id.as_str() { d.set_unpaired(true) }
                else { s.say(&azulejo::tr("The phone didn't accept that change"), false) }
            }));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_near() {
        let mut state = json!({ "present": true, "powered": true, "devices": [
            { "address": "02:00:00:00:00:01", "name": "02-00-00-00-00-01" },
            { "address": "02:00:00:00:00:02", "name": "Speaker", "battery": 300 },
            { "address": "02:00:00:00:00:03", "name": "Watch", "paired": true, "connected": true, "battery": 40 },
            { "name": "no address" },
        ] });
        let all = gadgets(&state);
        assert_eq!(all.iter().map(|g| (g.name.as_str(), g.paired, g.on, g.battery)).collect::<Vec<_>>(), [("Watch", true, true, 40), ("Speaker", false, false, -1)]);
        state["powered"] = false.into();
        assert!(gadgets(&state).is_empty() && power(&state) == Some(false));
        assert_eq!(power(&json!({})), None);
    }
}
