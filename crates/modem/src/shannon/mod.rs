// SPDX-License-Identifier: MIT
//! The Shannon modem of the Pixel 7 Pro: two channels, one for each SIM.

mod abilities;
mod ims;
mod isim;
mod profile;
mod sit;
mod stack;

use std::time::Duration;

use crate::modem::{Ask, Heard, Kind, Line, Modem, Start, Wanted};
use stack::Stack;

pub const KIND: Kind = Kind {
    name: "shannon", channels: &["/dev/umts_ipc0", "/dev/umts_ipc1"],
    up: ("/dev/umts_boot0", 0x6f27, 4), files: Some(("/dev/oem_ipc1", abilities::answer)), start: |start| Box::new(Shannon::new(start)),
};

struct Shannon { stacks: Vec<Stack>, log: Vec<String> }

impl Shannon {
    fn new(start: Start) -> Shannon {
        let wanted = Wanted { radio: start.radio, data: false, data_abroad: false };
        let mut stacks: Vec<Stack> = (0..start.channels as u32).map(|i| Stack::new(start.seed.wrapping_add(i << 24), wanted).choosing(profile::find, start.files_given.clone())).collect();
        // The first also takes what is for the whole modem. Not how many
        // SIMs: whether there's more than one.
        if let Some(first) = stacks.first_mut() {
            first.ask(sit::STACKS, vec![(start.channels > 1) as u8]);
            first.ask(sit::CLOCK, start.clock.into());
        }
        Shannon { stacks, log: vec![] }
    }
}

impl Modem for Shannon {
    fn sims(&self) -> usize { self.stacks.len() }
    fn line(&self, sim: usize) -> &Line { &self.stacks[sim].line }
    fn next(&mut self, channel: usize) -> Option<Vec<u8>> {
        loop {
            let (token, id, data) = self.stacks[channel].next()?;
            let raw = sit::request(id, token, &data);
            if raw.is_some() { return raw }
            self.log.push(format!("{id:04x} may not be sent"));
        }
    }
    /// The tray is on the first channel and the chip on the second.
    fn built_in(&self, sim: usize) -> bool { sim == 1 }
    fn take(&mut self, channel: usize, raw: &[u8]) {
        match sit::message(raw) {
            Some(message) => self.stacks[channel].take(message),
            None => self.log.push(format!("a message of {} bytes can't be read", raw.len())),
        }
    }
    fn tick(&mut self, now: Duration) { for s in &mut self.stacks { s.tick(now) } }
    fn want(&mut self, sim: usize, wanted: Wanted) { self.stacks[sim].want(wanted) }
    fn data_sim(&mut self, sim: usize) { self.stacks[0].ask(sit::DATA_STACK, vec![sim as u8]) }
    fn ask(&mut self, sim: usize, ask: Ask) { self.stacks[sim].tell(ask) }
    fn heard(&mut self) -> Vec<(usize, Heard)> {
        self.stacks.iter_mut().enumerate().flat_map(|(i, s)| s.heard.drain(..).map(move |h| (i, h))).collect()
    }
    fn log(&mut self) -> Vec<String> {
        let lines = self.stacks.iter_mut().enumerate().flat_map(|(i, s)| s.log.drain(..).map(move |l| format!("SIM {}: {l}", i + 1)));
        self.log.drain(..).chain(lines).collect()
    }
    fn describe(&self, raw: &[u8]) -> String { sit::message(raw).map_or("unknown".into(), |m| format!("{m:?}")) }
}
