// SPDX-License-Identifier: MIT
//! Asks for the PIN of a SIM that wants it. The digits stay in one place
//! here, are never shown, written or logged, and are wiped after each try.

use std::{cell::{Cell, RefCell}, thread, time::Duration};

use azulejo::tr;
use slint::{ComponentHandle, Timer};

use crate::{system::{self, modem::{self, Answer, Card, Sim}}, with, Shell, SimAsk};

/// Digits that are overwritten when they are of no more use.
#[derive(Default)]
pub struct Secret { digits: [u8; Secret::MOST], len: usize }
impl Secret {
    const MOST: usize = 8;
    pub fn push(&mut self, digit: &str) {
        if let ([d @ b'0'..=b'9'], true) = (digit.as_bytes(), self.len < Self::MOST) { self.digits[self.len] = *d; self.len += 1 }
    }
    fn pop(&mut self) { if self.len > 0 { self.len -= 1; self.digits[self.len] = 0 } }
    pub fn bytes(&self) -> &[u8] { &self.digits[..self.len] }
    fn wipe(&mut self) { wipe(&mut self.digits); self.len = 0 }
}
impl Drop for Secret { fn drop(&mut self) { self.wipe() } }

/// Zeros that the compiler doesn't leave out.
pub fn wipe(bytes: &mut [u8]) {
    // SAFETY: each is a valid place, borrowed only here.
    for b in bytes { unsafe { std::ptr::write_volatile(b, 0) } }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

#[derive(Default)]
pub struct Asking {
    /// The SIM on the screen.
    sim: Cell<Option<usize>>,
    pin: RefCell<Secret>,
    /// Those the user left for later, and those that were just opened.
    left: RefCell<Vec<usize>>,
    /// The SIM whose PIN is being checked.
    checking: Cell<Option<usize>>,
    /// What the last try said, until the tries that are left are known.
    said: RefCell<Option<(usize, Answer)>>,
    trouble: RefCell<String>,
    warning: Cell<bool>,
}

fn wants(c: &Card) -> bool { !c.off && matches!(c.sim, Sim::Pin | Sim::Puk) }

impl Shell {
    fn card(&self, sim: usize) -> Option<Card> { self.system.borrow().cell.as_ref().and_then(|c| c.sims.get(sim).cloned()) }

    /// There is news of the SIMs, or the phone's own lock is open.
    pub fn sims(&self) {
        let (ui, a) = (self.ui(), &self.asking);
        let cards = self.system.borrow().cell.as_ref().map(|c| c.sims.clone()).unwrap_or_default();
        a.left.borrow_mut().retain(|i| cards.get(*i).is_some_and(wants));
        let said = a.said.borrow_mut().take();
        if let Some((sim, answer)) = said {
            a.checking.set(None);
            let text = match answer {
                Answer::Right => String::new(),
                Answer::Wrong => tr("That's not the PIN"),
                Answer::Last => tr("Only one try is left. Type the PIN again."),
                Answer::Unknown => tr("The SIM didn't answer. That try may have counted."),
            };
            if a.sim.get() == Some(sim) { *a.trouble.borrow_mut() = text }
            else if !text.is_empty() { self.say(&format!("{}: {text}", name(sim, cards.len())), false) }
        }
        // It is open, or gone.
        if a.sim.get().is_some_and(|i| !cards.get(i).is_some_and(wants)) { self.close_sim() }
        if a.sim.get().is_none() && !ui.get_locked() && !ui.get_away() && ui.get_question().is_empty() && !ui.get_editing() {
            let next = (0..cards.len()).find(|i| wants(&cards[*i]) && !a.left.borrow().contains(i) && a.checking.get() != Some(*i));
            if let Some(i) = next { self.open_sim(i) }
        }
        self.show_sim();
    }

    /// A moment after the lock has gone up.
    pub fn sims_soon(&self) {
        let ui = self.ui().as_weak();
        Timer::single_shot(Duration::from_millis(400), move || if let Some(ui) = ui.upgrade() { with(&ui, |s| s.sims()) });
    }

    /// The user wants this one, or it asks by itself.
    pub fn open_sim(&self, sim: usize) {
        if !self.card(sim).is_some_and(|c| wants(&c)) { return }
        let a = &self.asking;
        a.pin.borrow_mut().wipe();
        a.trouble.borrow_mut().clear();
        a.warning.set(false);
        a.left.borrow_mut().retain(|i| *i != sim);
        a.sim.set(Some(sim));
        self.show_sim();
    }
    /// The first that wants something.
    pub fn open_first_sim(&self) {
        self.asking.left.borrow_mut().clear();
        let first = self.system.borrow().cell.as_ref().and_then(|c| c.sims.iter().position(wants));
        if let Some(i) = first { self.open_sim(i) }
    }
    fn close_sim(&self) {
        let a = &self.asking;
        a.pin.borrow_mut().wipe();
        a.trouble.borrow_mut().clear();
        a.warning.set(false);
        a.sim.set(None);
        self.show_sim();
    }
    /// For later: it isn't asked again until the SIM changes or the phone
    /// starts. Under the phone's lock it only goes away, and asks again after.
    pub fn skip_sim(&self) {
        let Some(sim) = self.asking.sim.get() else { return };
        let locked = self.ui().get_locked();
        if !locked { self.asking.left.borrow_mut().push(sim) }
        self.close_sim();
        if !locked { self.sims() }
    }

    fn show_sim(&self) {
        let a = &self.asking;
        let many = self.system.borrow().cell.as_ref().map_or(0, |c| c.sims.len());
        self.ui().set_sim_ask(match a.sim.get().and_then(|i| Some((i, self.card(i)?))) {
            None => SimAsk::default(),
            Some((i, c)) => SimAsk {
                on: true, name: name(i, many).into(), operator: c.operator.into(), puk: c.sim == Sim::Puk, tries: c.tries.map_or(-1, |n| n as i32),
                typed: a.pin.borrow().len as i32, checking: a.checking.get() == Some(i), trouble: a.trouble.borrow().as_str().into(), warning: a.warning.get(),
            },
        });
    }

    pub fn sim_digit(&self, digit: &str) { self.asking.trouble.borrow_mut().clear(); self.asking.pin.borrow_mut().push(digit); self.show_sim() }
    pub fn sim_erase(&self, all: bool) { { let mut p = self.asking.pin.borrow_mut(); if all { p.wipe() } else { p.pop() } } self.show_sim() }
    pub fn sim_unsure(&self) { self.asking.warning.set(false); self.show_sim() }

    /// Sends it once. `sure`: the user knows that it may be the last try.
    pub fn try_sim(&self, sure: bool) {
        let a = &self.asking;
        let Some((sim, card)) = a.sim.get().and_then(|i| Some((i, self.card(i)?))) else { return };
        if card.sim != Sim::Pin || a.checking.get().is_some() || a.pin.borrow().len < 4 { return }
        let last = card.tries.is_none_or(|n| n < 2);
        a.warning.set(last && !sure);
        if a.warning.get() { return self.show_sim() }
        let pin = std::mem::take(&mut *a.pin.borrow_mut());
        a.trouble.borrow_mut().clear();
        a.checking.set(Some(sim));
        self.show_sim();
        let weak = self.ui().as_weak();
        thread::spawn(move || {
            let answer = modem::pin(sim, &pin, last);
            drop(pin);
            let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| {
                if answer == Answer::Right {
                    // Done, though the state may still say what it was.
                    s.asking.left.borrow_mut().push(sim);
                    s.asking.checking.set(None);
                    if s.asking.sim.get() == Some(sim) { s.close_sim() }
                } else {
                    *s.asking.said.borrow_mut() = Some((sim, answer));
                }
                s.ask(system::Job::Read);
            }));
        });
    }
}

/// "SIM" when there is only one.
pub fn name(sim: usize, of: usize) -> String { if of > 1 { format!("SIM {}", sim + 1) } else { "SIM".into() } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret() {
        let mut s = Secret::default();
        for d in ["1", "x", "22", "", "2", "3", "4", "5", "6", "7", "8", "9"] { s.push(d) }
        assert_eq!(s.bytes(), b"12345678", "digits, and at most eight");
        s.pop();
        assert_eq!((s.bytes(), s.digits[7]), (&b"1234567"[..], 0));
        s.wipe();
        assert_eq!((s.len, s.digits), (0, [0; 8]));
        s.pop();
    }
}
