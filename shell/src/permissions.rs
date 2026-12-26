// SPDX-License-Identifier: MIT
//! What installed apps may do: the question to the owner, and the pages where
//! an answer is changed. azulejo-system keeps to it; an app never draws this.

use std::{cell::RefCell, rc::Rc, thread, time::Duration};

use azulejo::{broker, packages, permissions::{Answers, Permission, State}, tr};
use serde_json::json;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{put, with, AppLimits, Device, Limit, MainWindow, PermissionAsk, Shell};

/// A touch meant for what was there before the question isn't an answer.
const TOO_SOON: Duration = Duration::from_millis(700);

pub type Question = (u32, String, Permission);

#[derive(Default)]
pub struct Asks {
    all: RefCell<Vec<Question>>,
    /// Runs while it is too soon.
    soon: Timer,
    /// The app that was over the start screen.
    under: RefCell<Option<String>>,
}

pub fn follow(ui: &MainWindow) {
    #[cfg(unix)]
    {
        let weak = ui.as_weak();
        broker::questions(move |all| weak.upgrade_in_event_loop(move |ui| ask(&ui, all)).is_ok());
    }
    #[cfg(not(unix))]
    let _ = ui;
}

/// What waits for the owner's answer now.
pub fn ask(ui: &MainWindow, all: Vec<Question>) {
    with(ui, |s| {
        *s.asks.all.borrow_mut() = all;
        s.show_ask();
    });
}

fn question(p: Permission) -> String {
    match p {
        Permission::Internet => tr("{} wants to use the internet."),
        Permission::Calls => tr("{} wants to make calls."),
        Permission::Texts => tr("{} wants to send text messages, which can cost money."),
        Permission::Contacts => tr("{} wants to read your contacts: names and numbers."),
        Permission::Calendar => tr("{} wants to read your calendar."),
        Permission::Photos => tr("{} wants to see all your pictures."),
        Permission::Files => tr("{} wants to read, change and delete your documents, downloads, music, pictures and videos."),
        Permission::Camera => tr("{} wants to take pictures and film."),
        Permission::Microphone => tr("{} wants to record sound."),
        Permission::Position => tr("{} wants to know where you are."),
        Permission::Notifications => tr("{} wants to show notifications."),
        Permission::Alarms => tr("{} wants to set alarms that wake the phone."),
        Permission::Background => tr("{} wants to go on working when it isn't on the screen."),
    }
}

fn name(p: Permission) -> String {
    match p {
        Permission::Internet => tr("Internet"),
        Permission::Calls => tr("Calls"),
        Permission::Texts => tr("Text messages"),
        Permission::Contacts => tr("Contacts"),
        Permission::Calendar => tr("Calendar"),
        Permission::Photos => tr("Pictures"),
        Permission::Files => tr("Files"),
        Permission::Camera => tr("Camera"),
        Permission::Microphone => tr("Microphone"),
        Permission::Position => tr("Location"),
        Permission::Notifications => tr("Notifications"),
        Permission::Alarms => tr("Alarms"),
        Permission::Background => tr("Work in the background"),
    }
}

impl Shell {
    /// The first question, once the phone is unlocked.
    pub fn show_ask(&self) {
        let ui = self.ui();
        let first = if ui.get_locked() { None } else { self.asks.all.borrow().first().cloned() };
        let (was, is) = (ui.get_permission().id, first.as_ref().map_or(0, |q| q.0 as i32));
        if was == is { return }
        ui.set_permission(first.map_or_else(PermissionAsk::default, |(id, app, p)| {
            // Its name, and the id beside it: a name can be anything.
            let shown = packages::outside(&app).map_or_else(|| app.clone(), |(m, _)| m.local_name().to_string());
            PermissionAsk { id: id as i32, title: shown.as_str().into(), text: question(p).replace("{}", &shown).into(), app: app.into() }
        }));
        self.asks.soon.start(TimerMode::SingleShot, TOO_SOON, || {});
        if is != 0 && was == 0 {
            *self.asks.under.borrow_mut() = self.asks.all.borrow().first().filter(|_| ui.get_away()).map(|q| q.1.clone());
            ui.invoke_arrive();
            thread::spawn(|| crate::focus(crate::ID));
        } else if is == 0 {
            // Back to the app, or to where it is about to be.
            if let (Some(app), false) = (self.asks.under.take(), ui.get_locked()) {
                ui.invoke_leave();
                thread::spawn(move || crate::focus(&app));
            }
        }
    }

    fn answer(&self, allow: bool) {
        let ui = self.ui();
        let id = ui.get_permission().id;
        if id == 0 || self.asks.soon.running() { return }
        self.asks.all.borrow_mut().retain(|q| q.0 as i32 != id);
        self.show_ask();
        self.tell(json!({ "action": "answer", "id": id, "allow": allow }));
    }

    /// Beside the window: an app that must end takes a moment.
    fn tell(&self, request: serde_json::Value) {
        let weak = self.ui.clone();
        thread::spawn(move || {
            let done = broker::owner(&request);
            let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| {
                if let Err(e) = done {
                    eprintln!("azulejo-shell: permissions: {e}");
                    s.say(&tr("The permission couldn't be changed"), false);
                }
                s.limits();
            }));
        });
    }

    /// The pages in the settings.
    pub fn limits(&self) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        let answers = Answers::load();
        let state = |app: &str, m: &packages::Manifest, p| answers.as_ref().map_or(State::Denied, |a| a.state(app, &m.permissions(), p));
        let apps = self.apps.borrow().iter().filter(|a| a.own).filter_map(|a| {
            let (m, _) = packages::outside(&a.id)?;
            let on: Vec<String> = m.permissions().into_iter().filter(|p| state(&a.id, &m, *p) == State::Allowed).map(name).collect();
            Some(AppLimits { id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone(), about: if on.is_empty() { tr("Nothing allowed") } else { on.join(", ") }.into() })
        }).collect();
        put(d.get_limited(), apps, |a| d.set_limited(a));
        let id = d.get_limits_of().id;
        let limits = packages::outside(&id).map(|(m, _)| m.permissions().into_iter().map(|p| {
            Limit { key: p.key().into(), name: name(p).into(), on: state(&id, &m, p) == State::Allowed }
        }).collect()).unwrap_or_default();
        put(d.get_limits(), limits, |l| d.set_limits(l));
    }
}

pub(crate) fn connect(ui: &MainWindow, s: &Rc<Shell>) {
    let shell = s.clone();
    ui.on_answer_permission(move |allow| shell.answer(allow));
    let (d, shell) = (ui.global::<Device>(), s.clone());
    d.on_open_limits(move |app| {
        shell.ui().global::<Device>().set_limits_of(app);
        shell.limits();
    });
    let shell = s.clone();
    d.on_limit(move |key, on| {
        let app = shell.ui().global::<Device>().get_limits_of().id;
        shell.tell(json!({ "action": "set", "app": app.as_str(), "permission": key.as_str(), "allow": on }));
    });
}
