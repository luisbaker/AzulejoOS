// SPDX-License-Identifier: MIT
//! Volumes and silent mode, through azulejo-audiod. It reads the volume keys
//! by itself; here they only show the panel with what they changed.

use std::{sync::mpsc, thread};

use azulejo::{service, tr};
use serde_json::{json, Value};
use slint::ComponentHandle;

use crate::{Device, MainWindow, Shell};

pub const STREAMS: [&str; 4] = ["media", "ring", "alarm", "call"];

pub fn follow(ui: &MainWindow) {
    let weak = ui.as_weak();
    service::follow("audio", move |state| weak.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| s.sounds(state))).is_ok());
}

/// Which volume the keys change now, as the service decides it.
fn keys_change(state: &Value) -> &'static str {
    if state["call_active"] == true { "call" } else if state["ringing"] == true { "ring" } else { "media" }
}

/// Asks one after the other. Of a finger on the slider only the last place counts.
pub fn start(weak: slint::Weak<MainWindow>) -> mpsc::Sender<Value> {
    let (send, asked) = mpsc::channel::<Value>();
    thread::spawn(move || while let Ok(first) = asked.recv() {
        let mut all = vec![first];
        for next in asked.try_iter() {
            if all.last().is_some_and(|l| l["action"] == "set-volume" && next["action"] == "set-volume" && l["stream"] == next["stream"]) { all.pop(); }
            all.push(next);
        }
        for request in all {
            if service::ask("audio", &request, 5).is_ok() { continue }
            // What the screen showed isn't so.
            let state = service::ask("audio", &json!({ "action": "status" }), 5).ok();
            let _ = weak.upgrade_in_event_loop(move |ui| crate::with(&ui, |s| {
                s.sounds(state);
                s.say(&tr("The phone didn't accept that change"), false);
            }));
        }
    });
    send
}

impl Shell {
    fn sounds(&self, state: Option<Value>) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        let was = d.get_audio();
        d.set_audio(state.is_some());
        let state = state.unwrap_or_default();
        d.set_has_sound(state["present"] == true);
        let level = |stream: &str| state["volumes"][stream].as_u64().unwrap_or(0).min(100) as f32 / 100.;
        for stream in STREAMS { self.show_volume(stream, level(stream)) }
        d.set_silent(state["ringer"].as_str().is_some_and(|r| r != "normal"));
        let keys = state["keys"].as_u64();
        // None before the first news of it: those aren't keys pressed now.
        if was && keys.is_some() && keys != self.volume_keys.get() {
            ui.set_volume_of(keys_change(&state).into());
            ui.set_volume_count(ui.get_volume_count() + 1);
        }
        self.volume_keys.set(keys);
        self.panel();
    }
    fn show_volume(&self, stream: &str, to: f32) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        match stream { "ring" => d.set_volume_ring(to), "alarm" => d.set_volume_alarm(to), "call" => d.set_volume_call(to), _ => d.set_volume_media(to) }
    }

    pub fn volume(&self, stream: &str, to: f32) {
        self.show_volume(stream, to);
        let _ = self.sound.send(json!({ "action": "set-volume", "stream": stream, "level": (to.clamp(0., 1.) * 100.).round() as u8 }));
    }
    pub fn silent(&self, on: bool) {
        self.ui().global::<Device>().set_silent(on);
        let _ = self.sound.send(json!({ "action": "set-ringer", "mode": if on { "silent" } else { "normal" } }));
        self.panel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_keys_change() {
        assert_eq!(keys_change(&json!({ "ringing": true, "call_active": true })), "call");
        assert_eq!(keys_change(&json!({ "ringing": true })), "ring");
        assert_eq!(keys_change(&json!({})), "media");
    }
}
