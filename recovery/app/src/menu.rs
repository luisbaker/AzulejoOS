// SPDX-License-Identifier: MIT
//! What the screen shows and what each choice does.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use crate::{gpt::Slot, system::Phone, Row, Screen, Shared, Stage};
use slint::ComponentHandle;

/// How the recovery ends; the phone's `init` or `main` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End { Start, Restart, Fastboot, PowerOff }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do { Home, Install, Repair, Slots, Use(Slot), Logs, Info, Android, More, End(End), Yes, No }

pub struct Menu {
    ui: Screen,
    phone: Phone,
    shared: Arc<Shared>,
    actions: RefCell<Vec<Do>>,
    shown: RefCell<Stage>,
    end: RefCell<Option<End>>,
}

fn row(title: &str, note: &str) -> Row { Row { title: title.into(), note: note.into() } }

impl Menu {
    pub fn new(ui: Screen, phone: Phone, shared: Arc<Shared>) -> Rc<Self> {
        let m = Rc::new(Menu { ui, phone, shared, actions: Default::default(), shown: RefCell::new(Stage::Idle), end: Default::default() });
        let weak = Rc::downgrade(&m);
        m.ui.on_pick(move |i| if let Some(m) = weak.upgrade() { m.pick(i) });
        m.go(Do::Home);
        m
    }

    fn show(&self, title: &str, text: &str, rows: Vec<(Do, Row)>) {
        let (actions, rows): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        *self.actions.borrow_mut() = actions;
        self.ui.set_heading(title.into());
        self.ui.set_text(text.into());
        self.ui.set_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
        self.ui.set_small(false);
        self.ui.set_warning(false);
        self.ui.set_progress(-1.);
        self.ui.set_chosen(0);
    }
    fn back() -> (Do, Row) { (Do::Home, row("back", "")) }

    pub fn pick(&self, i: i32) {
        let action = self.actions.borrow().get(i as usize).copied();
        if let Some(a) = action { self.go(a) }
    }
    /// The volume keys.
    pub fn step(&self, by: i32) {
        let n = self.actions.borrow().len() as i32;
        if n > 0 { self.ui.set_chosen((self.ui.get_chosen() + by).rem_euclid(n)) }
    }
    pub fn press(&self) { self.pick(self.ui.get_chosen()) }
    pub fn ended(&self) -> Option<End> { *self.end.borrow() }

    fn go(&self, to: Do) {
        match to {
            Do::Home => {
                let ready = self.phone.table().and_then(|t| t.active()).is_some_and(|s| self.phone.installed(s));
                let mut rows = vec![
                    (Do::Install, row("install the system", "over USB, from a computer")),
                    (Do::Repair, row("repair the disk", "finds and fixes errors; erases nothing")),
                    (Do::Logs, row("logs", "to see why something failed")),
                    (Do::More, row("more", "switch system, information, Android, restart")),
                ];
                if ready { rows.insert(0, (Do::End(End::Start), row("start AzulejoOS", ""))) }
                self.show("recovery", if ready { "What do you want to do?" } else { "AzulejoOS isn't installed on this phone yet." }, rows);
            }
            Do::More => self.show("more", "", vec![
                (Do::Slots, row("switch system", "between sides A and B")),
                (Do::Info, row("information", "")),
                (Do::Android, row("back to Android", "")),
                (Do::End(End::Fastboot), row("fastboot mode", "for a computer to write images")),
                (Do::End(End::Restart), row("restart", "")),
                (Do::End(End::PowerOff), row("power off", "")),
                Self::back(),
            ]),
            Do::Install => {
                let (slot, all) = self.phone.plan();
                let what = if all { "This erases everything in the phone's storage, including Android's data.".to_string() }
                    else { format!("The new system goes to side {}. Your things and the system in use stay.", slot.letter()) };
                self.show("install", &format!("1. Connect the phone to a computer by USB\n2. On the computer, open in a browser:\n     http://172.16.42.1\n3. Type this code there:\n     {}\n\n{what}\n\nNothing is erased until you say yes here.", self.shared.code), vec![Self::back()]);
            }
            Do::Repair => {
                let text = self.phone.repair().unwrap_or_else(|e| format!("It didn't work: {e}"));
                self.show("repair", &text, vec![Self::back()]);
            }
            Do::Slots => {
                let active = self.phone.table().and_then(|t| t.active());
                let mut rows: Vec<_> = [Slot::A, Slot::B].into_iter().filter(|s| self.phone.installed(*s))
                    .map(|s| (Do::Use(s), row(&format!("use system {}", s.letter()), if Some(s) == active { "in use" } else { "" }))).collect();
                let text = if rows.is_empty() { "No system is installed yet." } else { "Your things are the same in both." };
                rows.push(Self::back());
                self.show("switch", text, rows);
            }
            Do::Use(s) => {
                let text = match self.phone.activate(s) { Ok(()) => format!("The phone now starts system {}.", s.letter()), Err(e) => e.to_string() };
                self.show("switch", &text, vec![Self::back()]);
            }
            Do::Logs => {
                let all = self.phone.logs();
                let end: Vec<_> = all.lines().rev().take(160).collect();
                self.show("logs", &end.into_iter().rev().collect::<Vec<_>>().join("\n"), vec![Self::back()]);
                self.ui.set_small(true);
            }
            Do::Info => self.show("information", &self.phone.info(), vec![Self::back()]),
            Do::Android => self.show("android", "Android is still in the phone's slot A.\n\n1. Go to fastboot mode\n2. On the computer, run:\n     fastboot --set-active=a\n     fastboot reboot\n3. On the phone, choose \"Factory data reset\"\n\nThis erases AzulejoOS and what you have in it.",
                vec![(Do::End(End::Fastboot), row("fastboot mode", "")), Self::back()]),
            Do::End(e) => *self.end.borrow_mut() = Some(e),
            Do::Yes => self.shared.answer(true),
            Do::No => { self.shared.answer(false); self.go(Do::Home) }
        }
    }

    /// Follows an install that runs in the USB page's thread.
    pub fn refresh(&self) {
        let now = self.shared.stage();
        if now == *self.shown.borrow() { return }
        let before = self.shown.replace(now.clone());
        match now {
            Stage::Ask { erases_all, slot } => {
                let text = if erases_all { "This erases EVERYTHING in this phone's storage, including photos and Android's data.\n\nIt can't be undone.".to_string() }
                    else { format!("This replaces system {slot}. Your things stay.") };
                // "No" comes first, so a stray press erases nothing.
                self.show("install?", &text, vec![(Do::No, row("no", "")), (Do::Yes, row(if erases_all { "yes, erase everything" } else { "yes, install" }, ""))]);
                self.ui.set_warning(true);
            }
            Stage::Writing { done, total } => {
                if !matches!(before, Stage::Writing { .. }) { self.show("installing", "", vec![]) }
                self.ui.set_text(format!("{} of {} MB\n\nDon't unplug the cable or turn the phone off.", done >> 20, total >> 20).into());
                self.ui.set_progress(done as f32 / total.max(1) as f32);
            }
            Stage::Done { slot } => self.show("installed", &format!("AzulejoOS is on side {slot}, ready to start.\n\nThe first start takes a few minutes."),
                vec![(Do::End(End::Start), row("start AzulejoOS", "")), Self::back()]),
            Stage::Failed(why) => self.show("failed", &format!("{why}\n\nYou can try again."), vec![(Do::Install, row("try again", "")), Self::back()]),
            Stage::Idle => self.go(Do::Home),
        }
    }
    pub fn ui(&self) -> slint::Weak<Screen> { self.ui.as_weak() }
}
