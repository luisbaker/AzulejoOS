// SPDX-License-Identifier: MIT
//! What the screen shows and what each choice does.

use std::{cell::{Cell, RefCell}, rc::Rc, sync::{mpsc, Arc}};

use crate::{online::{self, Job, Net, Network}, system::{first_start, good_name, good_password, Phone}, Row, Screen, Shared, Stage};
use slint::ComponentHandle;

/// How the recovery ends; the phone's `init` or `main` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End { Start, Restart, Fastboot, PowerOff }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do { Home, Online, Join(usize), Zone(usize), Install, Setup, Diagnostics, Repair, Logs, Info, Original, More, End(End), Yes, No }

/// What the keyboard is for.
#[derive(Clone, Debug)]
enum Field { Password(Network), User, Pin, PinAgain(String) }
struct Typing { field: Field, text: String, shown: bool, layer: usize }

// 40 keys each, then the ones that do something.
const LAYERS: [&str; 3] = ["1234567890qwertyuiopasdfghjkl-zxcvbnm._@", "1234567890QWERTYUIOPASDFGHJKL-ZXCVBNM._@", "1234567890!\"#$%&'()*+,/:;<=>?[\\]^`{|}~-."];
const SHIFT: usize = 40;
const SYMBOLS: usize = 41;
const SPACE: usize = 42;
const DELETE: usize = 43;
const BACK: usize = 44;
const SHOW: usize = 45;
const DONE: usize = 46;

const ZONES: [&str; 9] = ["Europe/Lisbon", "Atlantic/Azores", "Europe/London", "Europe/Paris", "America/Sao_Paulo", "America/New_York", "America/Los_Angeles", "Africa/Luanda", "UTC"];

pub struct Menu {
    ui: Screen,
    phone: Phone,
    shared: Arc<Shared>,
    actions: RefCell<Vec<Do>>,
    shown: RefCell<Stage>,
    end: RefCell<Option<End>>,
    online: Option<mpsc::Sender<Job>>,
    typing: RefCell<Option<Typing>>,
    networks: RefCell<Vec<Network>>,
    owner: RefCell<(String, String)>,
    setup_after_install: Cell<bool>,
}

fn row(title: &str, note: &str) -> Row { Row { title: title.into(), note: note.into() } }

impl Menu {
    pub fn new(ui: Screen, phone: Phone, shared: Arc<Shared>, net: Option<Box<dyn Net>>) -> Rc<Self> {
        let online = net.map(|n| online::start(n, phone.clone(), shared.clone()));
        let m = Rc::new(Menu { ui, phone, shared, actions: Default::default(), shown: RefCell::new(Stage::Idle), end: Default::default(), online, typing: Default::default(), networks: Default::default(), owner: Default::default(), setup_after_install: Cell::new(false) });
        let weak = Rc::downgrade(&m);
        m.ui.on_pick(move |i| if let Some(m) = weak.upgrade() { m.pick(i) });
        m.go(Do::Home);
        m
    }

    fn show(&self, title: &str, text: &str, rows: Vec<(Do, Row)>) {
        self.shared.cancel_usb();
        let (actions, rows): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        *self.actions.borrow_mut() = actions;
        *self.typing.borrow_mut() = None;
        self.ui.set_keys(Default::default());
        self.ui.set_heading(title.into());
        self.ui.set_text(text.into());
        self.ui.set_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
        self.ui.set_small(false);
        self.ui.set_warning(false);
        self.ui.set_progress(-1.);
        self.ui.set_chosen(0);
    }
    fn back() -> (Do, Row) { (Do::Home, row("back", "")) }

    // ------------------------------------------------------------ the keyboard
    fn ask_for(&self, field: Field, note: &str) {
        let (title, text) = match &field {
            Field::Password(n) => ("password", format!("The password of {}", n.name)),
            Field::User => ("your name", "For this phone. Lower-case letters and numbers.".into()),
            Field::Pin => ("your PIN", "It unlocks the phone. At least 4 characters.".into()),
            Field::PinAgain(_) => ("PIN again", "To be sure that it's the one you want.".into()),
        };
        self.show(title, &if note.is_empty() { text } else { format!("{note}\n\n{text}") }, vec![]);
        let shown = matches!(field, Field::User);
        *self.typing.borrow_mut() = Some(Typing { field, text: String::new(), shown, layer: 0 });
        self.draw_keys();
    }
    fn draw_keys(&self) {
        let t = self.typing.borrow();
        let Some(t) = t.as_ref() else { return };
        let special = ["ABC", if t.layer == 2 { "abc" } else { "#+=" }, "space", "delete", "back", if t.shown { "hide" } else { "show" }, "done"];
        let keys: Vec<slint::SharedString> = LAYERS[t.layer].chars().map(|c| c.to_string().into()).chain(special.map(Into::into)).collect();
        self.ui.set_keys(slint::ModelRc::new(slint::VecModel::from(keys)));
        self.ui.set_typed(if t.shown { t.text.as_str().into() } else { "*".repeat(t.text.len()).into() });
    }
    fn key(&self, i: usize) {
        let mut done = None;
        if let Some(t) = self.typing.borrow_mut().as_mut() {
            match i {
                SHIFT => t.layer = usize::from(t.layer != 1),
                SYMBOLS => t.layer = if t.layer == 2 { 0 } else { 2 },
                DELETE => { t.text.pop(); }
                SHOW => t.shown = !t.shown,
                BACK | DONE => done = Some((t.field.clone(), t.text.clone())),
                _ if t.text.len() >= 64 => {}
                SPACE => t.text.push(' '),
                _ => {
                    t.text.extend(LAYERS[t.layer].chars().nth(i));
                    if t.layer == 1 { t.layer = 0 }
                }
            }
        }
        match done {
            None => self.draw_keys(),
            Some((Field::Password(_), _)) if i == BACK => self.go(Do::Online),
            Some(_) if i == BACK => self.go(Do::Home),
            Some((field, text)) => self.typed(field, text),
        }
    }
    fn typed(&self, field: Field, text: String) {
        match field {
            Field::Password(n) if text.len() < 8 => self.ask_for(Field::Password(n), "Wi-Fi passwords have at least 8 characters."),
            Field::Password(n) => self.job(Job::Join(n, text)),
            Field::User => match good_name(&text) {
                Ok(()) => { self.owner.borrow_mut().0 = text; self.ask_for(Field::Pin, "") }
                Err(e) => self.ask_for(Field::User, &e),
            },
            Field::Pin => match good_password(&text) {
                Ok(()) => self.ask_for(Field::PinAgain(text), ""),
                Err(e) => self.ask_for(Field::Pin, &e),
            },
            Field::PinAgain(first) if first != text => self.ask_for(Field::Pin, "They weren't the same. Choose it again."),
            Field::PinAgain(_) => {
                self.owner.borrow_mut().1 = text;
                self.show("time", "Where are you?", ZONES.iter().enumerate().map(|(i, z)| (Do::Zone(i), row(&z.replace('_', " "), ""))).collect());
            }
        }
    }
    /// Marks the work as begun at once, so that the same answer twice still shows.
    fn job(&self, job: Job) {
        let Some(online) = self.online.as_ref() else { return };
        let begun = Stage::Working("One moment...".into());
        if !self.shared.begin(begun.clone()) { return }
        self.show("Wi-Fi", "One moment...", vec![]);
        *self.shown.borrow_mut() = begun;
        let _ = online.send(job);
    }

    pub fn pick(&self, i: i32) {
        if self.typing.borrow().is_some() { return if i >= 0 { self.key(i as usize) } }
        let action = self.actions.borrow().get(i as usize).copied();
        if let Some(a) = action { self.go(a) }
    }
    /// The volume keys.
    pub fn step(&self, by: i32) {
        let n = if self.typing.borrow().is_some() { DONE as i32 + 1 } else { self.actions.borrow().len() as i32 };
        if n > 0 { self.ui.set_chosen((self.ui.get_chosen() + by).rem_euclid(n)) }
    }
    pub fn press(&self) { self.pick(self.ui.get_chosen()) }
    pub fn ended(&self) -> Option<End> { *self.end.borrow() }

    fn go(&self, to: Do) {
        match to {
            Do::Home => {
                self.owner.take();
                let ready = self.phone.installed();
                let setup = self.phone.setup_pending();
                let mut rows = vec![
                    (Do::Install, row("install over USB", "from a computer")),
                    (Do::Repair, row("repair the disk", "finds and fixes errors; erases nothing")),
                    (Do::Logs, row("logs", "to see why something failed")),
                    (Do::More, row("more", "information, original system, restart")),
                ];
                if self.online.is_some() { rows.insert(0, (Do::Online, row("install over Wi-Fi", "the phone downloads the newest system"))) }
                if ready { rows.insert(0, (Do::End(End::Start), row("start AzulejoOS", ""))) }
                if setup { rows.insert(0, (Do::Setup, row("set up AzulejoOS", ""))) }
                let text = if setup { "AzulejoOS is installed. Set up your account before the first start." }
                    else if ready { "What do you want to do?" } else { "AzulejoOS isn't installed on this phone yet." };
                self.show("recovery", text, rows);
            }
            Do::More => self.show("more", "", vec![
                (Do::Info, row("information", "")),
                (Do::Diagnostics, row("USB diagnostics code", "for logs and radio backup")),
                (Do::Original, row("back to the original system", "")),
                (Do::End(End::Fastboot), row("fastboot mode", "for a computer to write images")),
                (Do::End(End::Restart), row("restart", "")),
                (Do::End(End::PowerOff), row("power off", "")),
                Self::back(),
            ]),
            Do::Online => self.job(Job::Look),
            Do::Join(i) => {
                let n = self.networks.borrow().get(i).cloned();
                match n {
                    Some(n) if !n.usable => self.show("Wi-Fi", &format!("This phone can't join {} from here ({}). Choose another network, or let your router take WPA2 too.", n.name, n.note), vec![(Do::Online, row("networks", "")), Self::back()]),
                    Some(n) if n.password => self.ask_for(Field::Password(n), ""),
                    Some(n) => self.job(Job::Join(n, String::new())),
                    None => {}
                }
            }
            Do::Zone(i) => {
                let (user, pin) = self.owner.take();
                match first_start(&user, &pin, ZONES[i]) {
                    Ok(owner) if self.setup_after_install.get() => {
                        match self.phone.finish(&owner).and_then(|()| self.phone.ready()) {
                            Ok(()) => self.shared.set(Stage::Done),
                            Err(e) => self.show("failed", &e.to_string(), vec![(Do::Setup, row("try again", "")), Self::back()]),
                        }
                    }
                    Ok(owner) => self.job(Job::Install(owner)),
                    Err(e) => self.show("failed", &e, vec![Self::back()]),
                }
            }
            Do::Install => {
                let what = if self.phone.erases_all() { "This erases everything in the phone's storage, including the original system's data.".to_string() }
                    else { "The new system replaces the one on the phone. Your things stay.".to_string() };
                self.show("install", &format!("Connect by USB and open http://172.16.42.1 on your computer. Choose the image and start the install within three minutes.\n\n{what}\n\nNothing is erased until you say yes here."), vec![Self::back()]);
                if let Err(e) = self.shared.arm_usb() {
                    self.show("failed", &e.to_string(), vec![Self::back()]);
                }
            }
            Do::Setup => {
                if self.phone.setup_pending() && !self.shared.busy() {
                    self.setup_after_install.set(true);
                    self.ask_for(Field::User, "");
                }
            }
            Do::Diagnostics => self.show("USB diagnostics", &format!("Use this code to download logs or back up the radio.\n\n{}", self.shared.code), vec![Self::back()]),
            Do::Repair => {
                let text = self.phone.repair().unwrap_or_else(|e| format!("It didn't work: {e}"));
                self.show("repair", &text, vec![Self::back()]);
            }
            Do::Logs => {
                let all = self.phone.logs();
                let end: Vec<_> = all.lines().rev().take(160).collect();
                self.show("logs", &end.into_iter().rev().collect::<Vec<_>>().join("\n"), vec![Self::back()]);
                self.ui.set_small(true);
            }
            Do::Info => self.show("information", &self.phone.info(), vec![Self::back()]),
            Do::Original => self.show("original system", "The original system is still in the phone's slot A.\n\n1. Go to fastboot mode\n2. On the computer, run:\n     fastboot --set-active=a\n     fastboot reboot\n3. On the phone, choose \"Factory data reset\"\n\nThis erases AzulejoOS and what you have in it.",
                vec![(Do::End(End::Fastboot), row("fastboot mode", "")), Self::back()]),
            Do::End(e) => *self.end.borrow_mut() = Some(e),
            Do::Yes => self.shared.answer(true),
            Do::No => { self.shared.answer(false); self.go(Do::Home) }
        }
    }

    /// Follows an install that runs in another thread.
    pub fn refresh(&self) {
        let now = self.shared.stage();
        if now == *self.shown.borrow() { return }
        let before = self.shown.replace(now.clone());
        match now {
            Stage::Working(words) => self.show("recovery", &words, vec![]),
            Stage::Networks(all) => {
                let mut rows: Vec<_> = all.iter().take(8).enumerate().map(|(i, n)| (Do::Join(i), row(&n.name, &n.note))).collect();
                *self.networks.borrow_mut() = all;
                let text = if rows.is_empty() { "No network was found." } else { "" };
                rows.push((Do::Online, row("look again", "")));
                rows.push(Self::back());
                self.show("Wi-Fi", text, rows);
            }
            Stage::WrongPassword(n) => self.ask_for(Field::Password(n), "That password wasn't accepted."),
            Stage::Joined => {
                self.setup_after_install.set(false);
                self.ask_for(Field::User, "Connected.");
            }
            Stage::Ask { erases_all } => {
                let text = if erases_all { "This erases EVERYTHING in this phone's storage, including photos and the original system's data.\n\nIt can't be undone.".to_string() }
                    else { "This replaces the system. Your things stay.\n\nIf it stops halfway, the phone has no system until you install again from here.".to_string() };
                // "No" comes first, so a stray press erases nothing.
                self.show("install?", &text, vec![(Do::No, row("no", "")), (Do::Yes, row(if erases_all { "yes, erase everything" } else { "yes, install" }, ""))]);
                self.ui.set_warning(true);
            }
            Stage::Writing { done, total } => {
                if !matches!(before, Stage::Writing { .. }) { self.show("installing", "", vec![]) }
                self.ui.set_text(format!("{} of {} MB\n\nDon't turn the phone off, or unplug the cable if you use it.", done >> 20, total >> 20).into());
                self.ui.set_progress(done as f32 / total.max(1) as f32);
            }
            Stage::Done => self.show("installed", "AzulejoOS is ready to start.\n\nThe first start takes a few minutes.",
                vec![(Do::End(End::Start), row("start AzulejoOS", "")), Self::back()]),
            Stage::Setup => self.show("installed", "The image was written. Set up your account on the phone before starting AzulejoOS.",
                vec![(Do::Setup, row("set up AzulejoOS", "")), Self::back()]),
            Stage::Failed(why) => self.show("failed", &format!("{why}\n\nYou can try again."), vec![Self::back()]),
            Stage::Idle => self.go(Do::Home),
        }
    }
    pub fn ui(&self) -> slint::Weak<Screen> { self.ui.as_weak() }
}
