// SPDX-License-Identifier: MIT
//! One SIM's side of the modem. It says what to send next and takes what
//! comes back; it opens nothing and waits for nothing, so the order can be
//! tested. The modem says when something changes: nothing is asked in a loop.

use std::{collections::VecDeque, time::Duration};

use crate::{apn::{self, Access, Apn}, sit::{self, u16_at, u32_at, Message}};

const APP: usize = 63;
/// How long a SIM may take before the radio goes on without it.
const SIM_WAIT: Duration = Duration::from_secs(3);
const SIM_AGAIN: Duration = Duration::from_secs(10);
const POWER_AGAIN: Duration = Duration::from_secs(10);
const INTERNET: u8 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sim { #[default] Unknown, Absent, Starting, Pin, Puk, NetworkLocked, Ready, Broken }

impl Sim {
    pub fn name(self) -> &'static str {
        match self {
            Sim::Unknown => "unknown", Sim::Absent => "absent", Sim::Starting => "detected", Sim::Pin => "pin",
            Sim::Puk => "puk", Sim::NetworkLocked => "network-locked", Sim::Ready => "ready", Sim::Broken => "error",
        }
    }
    /// Nothing more comes without the owner.
    fn settled(self) -> bool { !matches!(self, Sim::Unknown | Sim::Starting | Sim::Ready) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place { pub state: u8, pub reject: u8, pub rat: u8 }

impl Place {
    pub fn on_network(self) -> bool { matches!(self.state, 1 | 5) }
    pub fn abroad(self) -> bool { self.state == 5 }
    pub fn name(self) -> &'static str {
        match self.state { 0 => "none", 1 => "home", 2 => "searching", 3 => "denied", 5 => "roaming", _ => "unknown" }
    }
    pub fn tech(self) -> &'static str {
        match self.rat {
            1 => "GPRS", 2 => "EDGE", 3 => "UMTS", 9 => "HSDPA", 10 => "HSUPA", 11 => "HSPA", 14 => "LTE",
            15 => "HSPA+", 16 => "GSM", 20 => "LTE-CA", 21 | 22 => "NR", _ => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Data { Off, Starting, On, Again(Duration) }

/// What the owner allows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted { pub radio: bool, pub data: bool, pub data_abroad: bool }

pub struct Stack {
    first: bool,
    wanted: Wanted,
    now: Duration,
    todo: VecDeque<(u16, Vec<u8>)>,
    sent: Option<(u16, Vec<u8>)>,
    power_asked: Option<bool>,
    sim_asked: Duration,
    access: Option<Access>,
    data: Data,
    /// Asked, and then answered: without it the modem doesn't even try to
    /// reach the data network, which is all that a data-only SIM has.
    allow: bool,
    allowed: bool,
    failures: u32,
    nr_again: bool,
    power_again: Option<Duration>,
    pub sim: Sim,
    pub radio: Option<bool>,
    pub packet: Place,
    pub voice: Place,
    pub plmn: String,
    pub operator: String,
    /// 0 to 100.
    pub signal: u8,
    /// The modem's own answer about the connection: addresses, so private.
    pub connection: Option<Vec<u8>>,
    /// Codes for the log, nothing about the owner.
    pub log: Vec<String>,
}

impl Stack {
    /// `clock`: year from 2000, month, day, hour, minute, second.
    /// `first`: the stack that also takes what is for the whole modem.
    pub fn new(first: bool, stacks: u8, clock: [u8; 6], wanted: Wanted) -> Stack {
        let mut stack = Stack {
            first, wanted, now: Duration::ZERO, todo: VecDeque::new(), sent: None, power_asked: None, sim_asked: Duration::ZERO,
            access: None, data: Data::Off, allow: false, allowed: false, failures: 0, nr_again: false, power_again: None, sim: Sim::Unknown, radio: None, packet: Place::default(),
            voice: Place::default(), plmn: String::new(), operator: String::new(), signal: 0, connection: None, log: vec![],
        };
        if stack.first {
            // Not how many: whether there is more than one.
            stack.ask(sit::STACKS, vec![(stacks > 1) as u8]);
            stack.ask(sit::CLOCK, clock.into());
        }
        // An earlier run may have left it on.
        stack.ask(sit::POWER_STATE, vec![]);
        stack.ask(sit::SIM_STATUS, vec![]);
        stack
    }

    fn ask(&mut self, id: u16, data: Vec<u8>) {
        let item = (id, data);
        if !self.todo.contains(&item) { self.todo.push_back(item) }
    }

    /// The next request, one at a time.
    pub fn next(&mut self) -> Option<(u16, Vec<u8>)> {
        if self.sent.is_some() { return None }
        self.sent = self.todo.pop_front();
        self.sent.clone()
    }

    pub fn waiting(&self) -> bool { self.sent.is_some() }

    fn power(&mut self, on: bool) {
        if self.power_asked == Some(on) { return }
        self.power_asked = Some(on);
        self.power_again = None;
        self.ask(sit::POWER, vec![if on { 2 } else { 1 }, 0, 0, 0, 0, 0]);
    }

    fn look(&mut self) {
        self.ask(sit::PACKET_STATE, vec![]);
        self.ask(sit::VOICE_STATE, vec![]);
        self.ask(sit::OPERATOR, vec![]);
    }

    pub fn want(&mut self, wanted: Wanted) {
        self.wanted = wanted;
        if !wanted.radio { self.power(false) }
        else if self.power_asked == Some(false) { self.power(true) }
        self.data_step();
    }

    /// Time since the start.
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        if self.power_again.is_some_and(|at| now >= at) {
            self.power_asked = None;
            self.power(self.wanted.radio);
        }
        if now >= SIM_WAIT && self.power_asked.is_none() && self.access.is_none() && self.sent.is_none() && self.todo.is_empty() && self.wanted.radio {
            self.log.push("radio on, the SIM isn't ready yet".into());
            self.power(true);
        }
        if matches!(self.sim, Sim::Unknown | Sim::Starting) && now >= self.sim_asked + SIM_AGAIN {
            self.sim_asked = now;
            self.ask(sit::SIM_STATUS, vec![]);
        }
        if matches!(self.data, Data::Again(at) if now >= at) { self.data = Data::Off; self.data_step() }
    }

    pub fn take(&mut self, message: Message) {
        match message {
            Message::Answer { id, error, data, .. } => {
                let Some((_, asked)) = self.sent.take_if(|(sent, _)| *sent == id) else { return };
                if error == 0 { self.answer(id, &asked, &data) } else { self.refused(id, error) }
            }
            Message::Event { id, data } => self.event(id, &data),
        }
    }

    /// No answer came in time.
    pub fn silent(&mut self) {
        if let Some((id, _)) = self.sent.take() { self.log.push(format!("{id:04x}: no answer")); self.failed(id) }
    }

    fn refused(&mut self, id: u16, error: u8) {
        self.log.push(format!("{id:04x}: refused, {error}"));
        self.failed(id);
    }

    fn failed(&mut self, id: u16) {
        match id {
            // Without the subscriber's network there are still calls.
            sit::IMSI if self.wanted.radio => self.power(true),
            sit::POWER => self.power_again = Some(self.now + POWER_AGAIN),
            // Some take it only with the radio on.
            sit::NR_MODE if self.radio != Some(true) => self.nr_again = true,
            sit::DATA_START => self.data_failed(),
            sit::PACKET_SERVICE => self.allow = false,
            _ => {}
        }
    }

    fn data_failed(&mut self) {
        self.connection = None;
        self.data = Data::Again(self.now + Duration::from_secs(5 << self.failures.min(6)));
        self.failures += 1;
    }

    fn answer(&mut self, id: u16, asked: &[u8], data: &[u8]) {
        match id {
            sit::SIM_STATUS => self.sim_status(data),
            sit::IMSI => {
                let digits = data.first().and_then(|n| data.get(1..1 + *n as usize)).and_then(|d| std::str::from_utf8(d).ok());
                self.access = digits.and_then(apn::find);
                self.set_up();
            }
            sit::POWER_STATE => {
                self.power_is(data);
                if self.radio == Some(true) { self.power_asked = Some(true) }
            }
            sit::POWER => {
                self.radio = Some(asked[0] == 2);
                if asked[0] == 2 {
                    if std::mem::take(&mut self.nr_again) { self.ask(sit::NR_MODE, vec![0]) }
                    self.look();
                } else { self.off_network() }
            }
            sit::PACKET_STATE if data.len() >= 4 => {
                let place = Place { state: data[0], reject: data[1], rat: data[3] };
                if place != self.packet { self.log.push(format!("data network: {}, reject {}, {}", place.name(), place.reject, place.tech())) }
                self.packet = place;
                self.data_step();
            }
            sit::VOICE_STATE if data.len() >= 3 => {
                let place = Place { state: data[0], reject: data[1], rat: data[2] };
                if place != self.voice { self.log.push(format!("voice network: {}, reject {}, {}", place.name(), place.reject, place.tech())) }
                self.voice = place;
            }
            sit::OPERATOR => {
                let text = |from: usize, to: usize| data.get(from..to).map_or(String::new(), |d| {
                    String::from_utf8_lossy(d.split(|b| *b == 0).next().unwrap_or(&[])).trim_end_matches('#').trim().to_string()
                });
                self.plmn = Some(text(0, 6)).filter(|p| p.bytes().all(|b| b.is_ascii_digit())).unwrap_or_default();
                self.operator = [text(6, 38), text(38, 102)].into_iter().find(|n| !n.is_empty() && !n.chars().any(char::is_control)).unwrap_or_default();
            }
            sit::PACKET_SERVICE => {
                self.allowed = true;
                self.data_step();
            }
            sit::DATA_START => self.connected(data),
            _ => {}
        }
    }

    fn event(&mut self, id: u16, data: &[u8]) {
        match id {
            sit::SIM_CHANGED => self.ask(sit::SIM_STATUS, vec![]),
            sit::NETWORK_CHANGED => self.look(),
            sit::REFUSED => {
                self.log.push(format!("the network refused: {:?}", data.get(6..9).unwrap_or(&[])));
                self.look();
            }
            sit::POWER_CHANGED => self.power_is(data),
            sit::SIGNAL => self.signal = signal(data),
            // The network or the modem may end the connection by itself.
            sit::DATA_CHANGED if self.data == Data::On && !listed(data, INTERNET) => {
                self.log.push("the modem ended the connection".into());
                self.data_failed();
                self.ask(sit::PACKET_STATE, vec![]);
            }
            _ => {}
        }
    }

    fn power_is(&mut self, data: &[u8]) {
        self.radio = match u32_at(data, 0) { Some(2 | 10) => Some(true), Some(0 | 1 | 3) => Some(false), _ => None };
        if self.radio == Some(true) { self.look() } else { self.off_network() }
    }

    fn off_network(&mut self) {
        (self.packet, self.voice, self.signal, self.connection, self.data) = (Place::default(), Place::default(), 0, None, Data::Off);
        self.plmn.clear();
        self.operator.clear();
    }

    fn sim_status(&mut self, data: &[u8]) {
        self.sim_asked = self.now;
        let apps: Vec<&[u8]> = data.get(3..).unwrap_or(&[]).chunks_exact(APP).take(data.get(2).map_or(0, |n| *n as usize)).collect();
        // The newer kind of SIM's application, or else the older one's.
        let app = apps.iter().find(|a| a[0] == 2).or(apps.iter().find(|a| a[0] == 1)).or(apps.first());
        let was = self.sim;
        self.sim = match (data.first(), app.map(|a| a[1])) {
            (Some(0), _) => Sim::Absent,
            (Some(2), _) => Sim::Broken,
            (Some(1), Some(2)) => Sim::Pin,
            (Some(1), Some(3)) => Sim::Puk,
            (Some(1), Some(4)) => Sim::NetworkLocked,
            (Some(1), Some(5)) => Sim::Ready,
            (Some(1), _) => Sim::Starting,
            _ => Sim::Unknown,
        };
        if self.sim == was { return }
        self.log.push(format!("SIM: {}", self.sim.name()));
        if self.sim == Sim::Ready {
            let Some(app) = app.filter(|a| (1..=16).contains(&a[3])) else { return self.set_up() };
            let mut asked = vec![app[3]];
            asked.extend(&app[4..4 + app[3] as usize]);
            asked.resize(17, 0);
            self.ask(sit::IMSI, asked);
        } else {
            self.access = None;
            if was == Sim::Ready { self.data = Data::Off; self.connection = None }
            if self.sim.settled() && self.wanted.radio { self.power(true) }
        }
    }

    /// The SIM's own access points, then the radio, once.
    fn set_up(&mut self) {
        if let Some(Access { attach, internet }) = self.access.clone() {
            self.ask(sit::ATTACH_APN, attach_request(&attach));
            self.ask(sit::DATA_PROFILE, profile_request(&internet));
        } else {
            self.log.push("no access point is known for this SIM".into());
        }
        self.data_step();
        // 5G registers here but carries nothing yet.
        self.ask(sit::NR_MODE, vec![0]);
        if self.wanted.radio { self.power(true) }
    }

    /// Mobile data when it's wanted, known and possible.
    fn data_step(&mut self) {
        let allow = self.wanted.data && self.access.is_some();
        if allow != self.allow {
            (self.allow, self.allowed) = (allow, false);
            self.ask(sit::DATA_ALLOWED, vec![allow as u8, 0]);
            if allow { self.ask(sit::PACKET_SERVICE, vec![1]) }
        }
        let may = self.wanted.radio && allow && self.allowed && self.packet.on_network()
            && (self.wanted.data_abroad || !self.packet.abroad());
        if let (true, Data::Off, Some(access)) = (may, self.data, &self.access) {
            let request = data_request(&access.internet, self.packet);
            self.data = Data::Starting;
            self.ask(sit::DATA_START, request);
        } else if !may && self.data == Data::On {
            self.data = Data::Off;
            self.connection = None;
            self.ask(0x0601, vec![INTERNET, 0]);
        }
    }

    fn connected(&mut self, data: &[u8]) {
        if self.data != Data::Starting { return }
        let on = data.len() >= 132 && u16_at(data, 0) == Some(0) && data[2] == INTERNET && matches!(data[3], 1 | 2);
        if !on {
            self.log.push(format!("no connection: {:?}", u16_at(data, 0)));
            return self.data_failed();
        }
        self.log.push("connected".into());
        (self.data, self.failures, self.connection) = (Data::On, 0, Some(data.into()));
        self.data_step();
    }

    pub fn access(&self) -> Option<&Access> { self.access.as_ref() }
}

/// 4G's, of what the modem measures: -140 to -44 dBm as 0 to 100.
fn signal(data: &[u8]) -> u8 {
    let lte = u16_at(data, 0).is_some_and(|kinds| kinds & 4 != 0) && data.len() >= 198;
    match u32_at(data, 0x42) {
        Some(dbm @ 44..=140) if lte => ((140 - dbm) * 100 / 96) as u8,
        _ => 0,
    }
}

/// Whether the list of connections has this one, still active. A list in an
/// unknown form ends nothing.
fn listed(data: &[u8], id: u8) -> bool {
    let Some((&count, items)) = data.split_first() else { return true };
    if count == 0 { return false }
    let size = items.len() / count as usize;
    if size < 132 || items.len() % count as usize != 0 { return true }
    items.chunks(size).any(|i| i[2] == id && i[3] != 0)
}

/// Offsets below are of the whole message, as the modem's own; the header's
/// 12 bytes come off.
fn put(out: &mut [u8], at: usize, data: &[u8]) { out[at - 12..at - 12 + data.len()].copy_from_slice(data) }

fn front(length: usize, apn: &Apn, rat: u8) -> Vec<u8> {
    let mut out = vec![0; length - 12];
    put(&mut out, 0x0c, &[INTERNET, rat]);
    put(&mut out, 0x10, apn.name.as_bytes());
    put(&mut out, 0x75, apn.user.as_bytes());
    put(&mut out, 0xa7, apn.password.as_bytes());
    put(&mut out, 0xd9, &[apn.auth, apn.ip]);
    out
}

fn attach_request(apn: &Apn) -> Vec<u8> {
    let mut out = front(251, apn, 14);
    put(&mut out, 0xf5, &[2]);
    put(&mut out, 0xf8, &[apn.ip_abroad]);
    out
}

fn data_request(apn: &Apn, place: Place) -> Vec<u8> {
    let mut out = front(983, &Apn { ip: if place.abroad() { apn.ip_abroad } else { apn.ip }, ..*apn }, place.rat);
    put(&mut out, 0xf1, &1u32.to_le_bytes());
    put(&mut out, 0xf5, &[2]);
    put(&mut out, 0xfc, &[0xff; 4]);
    put(&mut out, 0x101, &[0xff; 4]);
    put(&mut out, 0x105, &[1]);
    out
}

/// Without the sign-in, whose place here isn't known: the connection has it.
fn profile_request(apn: &Apn) -> Vec<u8> {
    let mut out = vec![0; 246 - 12];
    put(&mut out, 0x10, apn.name.as_bytes());
    put(&mut out, 0x75, &[apn.ip, apn.ip_abroad]);
    put(&mut out, 0xe9, &[1]);
    put(&mut out, 0xea, &1u32.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Wanted = Wanted { radio: true, data: true, data_abroad: false };

    fn sim(state: u8) -> Vec<u8> {
        let mut out = vec![1, 0, 1];
        out.extend([2, state, 0, 7, 0xa0, 0, 0, 0, 0x87, 0x10, 2]);
        out.resize(3 + APP, 0);
        out
    }
    fn imsi(digits: &str) -> Vec<u8> { [&[digits.len() as u8], digits.as_bytes()].concat() }
    fn connection(status: u8) -> Vec<u8> { let mut out = vec![0; 292]; out[0] = status; out[2] = 1; out[3] = 2; out }

    fn radio_is(s: &mut Stack, state: u8) {
        assert_eq!(s.next().unwrap().0, sit::POWER_STATE);
        s.take(Message::Answer { id: sit::POWER_STATE, token: 0, error: 0, data: vec![state, 0, 0, 0] });
    }

    #[test]
    fn the_radio_is_not_asked_over_and_over() {
        // Already on, from an earlier run.
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        radio_is(&mut s, 2);
        assert!(!run(&mut s, 1, "208010000000001").contains(&sit::POWER));
        // Refused: again only after a while.
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        radio_is(&mut s, 1);
        let mut asked = 0;
        for second in 0..60 {
            s.tick(Duration::from_secs(second));
            while let Some((id, _)) = s.next() {
                asked += (id == sit::POWER) as u32;
                s.take(Message::Answer { id, token: 0, error: if id == sit::POWER { 2 } else { 0 }, data: if id == sit::SIM_STATUS { vec![0, 0, 0] } else { vec![] } });
            }
        }
        assert_eq!(asked, 6);
    }

    /// Answers everything until nothing is left to send, and says what was.
    fn run(s: &mut Stack, state: u8, subscriber: &str) -> Vec<u16> {
        let mut sent = vec![];
        while let Some((id, _)) = s.next() {
            assert!(sit::request(id, 1, &[]).is_some(), "{id:04x} may be sent");
            sent.push(id);
            let data = match id {
                sit::SIM_STATUS => sim(5),
                sit::POWER_STATE => vec![1, 0, 0, 0],
                sit::IMSI => imsi(subscriber),
                sit::PACKET_STATE => vec![state, 0, 0, 14],
                sit::VOICE_STATE => vec![state, 0, 14],
                sit::OPERATOR => { let mut o = vec![0; 107]; o[..6].copy_from_slice(b"20801#"); o[6..14].copy_from_slice(b"Orange F"); o }
                sit::DATA_START => connection(0),
                _ => vec![],
            };
            s.take(Message::Answer { id, token: 0, error: 0, data });
        }
        sent
    }

    #[test]
    fn from_start_to_internet() {
        let mut s = Stack::new(true, 2, [26, 12, 25, 1, 2, 3], ALL);
        let sent = run(&mut s, 1, "208010000000001");
        assert_eq!(sent, [sit::STACKS, sit::CLOCK, sit::POWER_STATE, sit::SIM_STATUS, sit::IMSI, sit::ATTACH_APN, sit::DATA_PROFILE, sit::DATA_ALLOWED, sit::PACKET_SERVICE, sit::NR_MODE, sit::POWER,
            sit::PACKET_STATE, sit::VOICE_STATE, sit::OPERATOR, sit::DATA_START]);
        assert_eq!((s.sim, s.radio, s.packet.name(), s.packet.tech(), s.plmn.as_str(), s.operator.as_str()), (Sim::Ready, Some(true), "home", "LTE", "20801", "Orange F"));
        assert!(s.connection.is_some());
        assert!(!s.log.join(" ").contains("2080100"), "no subscriber in the log");
        s.tick(Duration::from_secs(600));
        assert_eq!(s.next(), None, "nothing is asked in a loop");
    }

    #[test]
    fn events_are_followed() {
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        run(&mut s, 2, "208010000000001");
        assert_eq!((s.packet.name(), s.connection.is_some()), ("searching", false));
        for _ in 0..5 { s.take(Message::Event { id: sit::NETWORK_CHANGED, data: vec![] }) }
        assert_eq!(run(&mut s, 1, ""), [sit::PACKET_STATE, sit::VOICE_STATE, sit::OPERATOR, sit::DATA_START]);
        s.take(Message::Event { id: sit::DATA_CHANGED, data: vec![0] });
        assert_eq!(s.connection, None);
        assert_eq!(run(&mut s, 1, ""), [sit::PACKET_STATE], "not at once");
        s.tick(Duration::from_secs(6));
        assert!(run(&mut s, 1, "").contains(&sit::DATA_START) && s.connection.is_some());
        s.take(Message::Event { id: sit::POWER_CHANGED, data: vec![1, 0, 0, 0] });
        assert_eq!((s.radio, s.packet.on_network(), s.connection.is_some(), s.operator.as_str()), (Some(false), false, false, ""));
    }

    #[test]
    fn no_data_abroad_unless_allowed() {
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        assert!(!run(&mut s, 5, "208010000000001").contains(&sit::DATA_START));
        s.want(Wanted { data_abroad: true, ..ALL });
        assert!(run(&mut s, 5, "").contains(&sit::DATA_START));
        s.want(ALL);
        assert_eq!((s.connection.is_some(), run(&mut s, 5, "")), (false, vec![0x0601]));
    }

    #[test]
    fn aeroplane_mode() {
        let mut s = Stack::new(false, 2, [0; 6], Wanted { radio: false, ..ALL });
        assert!(!run(&mut s, 1, "208010000000001").contains(&sit::POWER));
        s.want(Wanted { radio: false, ..ALL });
        assert_eq!(s.next(), Some((sit::POWER, vec![1, 0, 0, 0, 0, 0])));
        s.take(Message::Answer { id: sit::POWER, token: 0, error: 0, data: vec![] });
        s.want(ALL);
        assert_eq!(s.next(), Some((sit::POWER, vec![2, 0, 0, 0, 0, 0])));
    }

    #[test]
    fn a_missing_or_locked_sim_still_gets_the_radio() {
        for (data, sim_) in [(vec![0, 0, 0], Sim::Absent), (sim(2), Sim::Pin), (sim(3), Sim::Puk), (sim(4), Sim::NetworkLocked)] {
            let mut s = Stack::new(false, 2, [0; 6], ALL);
            radio_is(&mut s, 1);
            assert_eq!(s.next().unwrap().0, sit::SIM_STATUS);
            s.take(Message::Answer { id: sit::SIM_STATUS, token: 0, error: 0, data });
            assert_eq!((s.sim, s.next().unwrap().0), (sim_, sit::POWER));
        }
        // One that never gets ready doesn't hold it for long.
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        radio_is(&mut s, 1);
        s.next();
        s.take(Message::Answer { id: sit::SIM_STATUS, token: 0, error: 0, data: sim(1) });
        s.tick(Duration::from_secs(1));
        assert_eq!(s.next(), None);
        s.tick(Duration::from_secs(4));
        assert_eq!(s.next().unwrap().0, sit::POWER);
    }

    #[test]
    fn what_goes_wrong() {
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        for _ in 0..40 {
            if s.next().is_none() { break }
            s.silent();
        }
        assert_eq!(s.next(), None);
        for junk in [vec![], vec![1], vec![1, 0, 9], vec![1, 0, 1, 2], vec![255; 9]] {
            for id in 0..=0x0fff {
                s.take(Message::Event { id, data: junk.clone() });
                s.sent = Some((id, vec![2]));
                s.take(Message::Answer { id, token: 0, error: 0, data: junk.clone() });
            }
        }
        // A refused connection is tried again later and later.
        let mut s = Stack::new(false, 2, [0; 6], ALL);
        run(&mut s, 2, "208010000000001");
        s.packet = Place { state: 1, reject: 0, rat: 14 };
        s.data = Data::Starting;
        s.connected(&connection(33));
        assert_eq!(s.data, Data::Again(Duration::from_secs(5)));
        s.data = Data::Starting;
        s.connected(&connection(33));
        assert_eq!(s.data, Data::Again(Duration::from_secs(10)));
    }

    #[test]
    fn requests_have_the_modems_layout() {
        let apn = Apn { name: "net", ip: 3, ip_abroad: 1, auth: 1, user: "u", password: "p" };
        let attach = attach_request(&apn);
        assert_eq!((attach.len(), &attach[..8], attach[0xd9 - 12], attach[0xda - 12], attach[0xf8 - 12]), (239, &[1, 14, 0, 0, b'n', b'e', b't', 0][..], 1, 3, 1));
        let data = data_request(&apn, Place { state: 5, reject: 0, rat: 14 });
        assert_eq!((data.len(), data[0x75 - 12], data[0xa7 - 12], data[0xda - 12], data[0xf1 - 12], data[0x105 - 12]), (971, b'u', b'p', 1, 1, 1));
        assert_eq!(profile_request(&apn).len(), 234);
    }

    #[test]
    fn signals() {
        let of = |kinds: u8, dbm: u32| { let mut d = vec![0; 198]; d[0] = kinds; d[0x42..0x46].copy_from_slice(&dbm.to_le_bytes()); signal(&d) };
        assert_eq!([of(4, 140), of(4, 92), of(4, 44), of(4, 0x7fffffff), of(1, 92), signal(&[4, 0])], [0, 50, 100, 0, 0, 0]);
    }
}
