// SPDX-License-Identifier: MIT
//! The desktop's notifications (org.freedesktop.Notifications), so an app
//! that sends one the usual way reaches the panel. Text only: no pictures,
//! no buttons, and nothing in it is read as markup.

use std::{collections::HashMap, sync::atomic::{AtomicU32, Ordering}};

use zbus::{blocking::{connection::Builder, Connection}, zvariant::OwnedValue};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

pub enum Event {
    New { id: u32, app: String, app_id: String, title: String, text: String, tap: bool },
    /// The app took it back.
    Gone(u32),
}

/// One notification can't fill the memory or the screen.
fn short(text: &str, most: usize) -> String {
    text.chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect::<String>().trim().into()
}

struct Server { last: AtomicU32, say: Box<dyn Fn(Event) + Send + Sync> }

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)] // the protocol's
    fn notify(&self, app_name: &str, replaces_id: u32, _app_icon: &str, summary: &str, body: &str, actions: Vec<String>, hints: HashMap<String, OwnedValue>, _expire_timeout: i32) -> u32 {
        // Only an id that was given out can be replaced.
        let id = if replaces_id != 0 && replaces_id <= self.last.load(Ordering::Relaxed) { replaces_id } else { self.last.fetch_add(1, Ordering::Relaxed) + 1 };
        let app_id = hints.get("desktop-entry").and_then(|v| <&str>::try_from(v).ok()).unwrap_or("");
        (self.say)(Event::New {
            id, app: short(app_name, 60), app_id: short(app_id, 200), title: short(summary, 200), text: short(body, 1000),
            tap: actions.iter().step_by(2).any(|a| a == "default"),
        });
        id
    }
    fn close_notification(&self, id: u32) { (self.say)(Event::Gone(id)) }
    fn get_capabilities(&self) -> Vec<&'static str> { vec!["body", "persistence"] }
    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) { ("AzulejoOS", "AzulejoOS", env!("CARGO_PKG_VERSION"), "1.2") }
}

pub struct Notices(Connection);

impl Notices {
    /// An error when there is no session bus, or another program has the job.
    pub fn start(say: impl Fn(Event) + Send + Sync + 'static) -> zbus::Result<Notices> {
        Ok(Notices(Self::serve(Builder::session()?, say)?.name(NAME)?.build()?))
    }
    fn serve<'a>(b: Builder<'a>, say: impl Fn(Event) + Send + Sync + 'static) -> zbus::Result<Builder<'a>> {
        b.serve_at(PATH, Server { last: AtomicU32::new(0), say: Box::new(say) })
    }
    fn tell(&self, signal: &'static str, body: impl serde::Serialize + zbus::zvariant::DynamicType + Send + 'static) {
        let bus = self.0.clone();
        std::thread::spawn(move || {
            if let Err(e) = bus.emit_signal(None::<&str>, PATH, NAME, signal, &body) { eprintln!("azulejo-shell: notifications: {e}") }
        });
    }
    /// The user tapped it.
    pub fn tapped(&self, id: u32) { self.tell("ActionInvoked", (id, "default".to_string())) }
    /// It is off the panel, by the user or by the app.
    pub fn closed(&self, id: u32, by_user: bool) { self.tell("NotificationClosed", (id, if by_user { 2u32 } else { 3 })) }
}
