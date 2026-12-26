// SPDX-License-Identifier: MIT
//! One SIM's side of the modem. It says what to send next and takes what
//! comes back. The modem says when something changes: nothing is asked in a
//! loop.

use std::{collections::VecDeque, net::{IpAddr, Ipv4Addr, Ipv6Addr}, sync::{atomic::{AtomicBool, Ordering}, Arc}, time::Duration};

use super::{ims, isim, profile, sit::{self, u16_at, u32_at, Message}};
use crate::{apn::{self, Access, Apn}, modem::{Ask, CallWay, Connection, Heard, Ims, Line, Network, Place, Reach, Sent, Sim, Wanted}};

const APP: usize = 63;
/// How long a SIM may take before the radio goes on without it.
const SIM_WAIT: Duration = Duration::from_secs(3);
const SIM_AGAIN: Duration = Duration::from_secs(10);
const POWER_AGAIN: Duration = Duration::from_secs(10);
/// The modem took 13 s to use a profile.
const PROFILE_WAIT: Duration = Duration::from_secs(25);
/// 5G alone, and added to 4G.
const NR_ON: u8 = 3;
const NR_OFF: u8 = 0;
/// NR + LTE + WCDMA + GSM preferred network type.
const PREF_NR_ALL: u32 = 16;
const SA_ON: &[u8] = br#"{"sa_mode":1}"#;
const RADIO_REST: Duration = Duration::from_secs(4);
const INTERNET: u8 = 1;
/// Of the file that says where the calls server is.
const RECORDS: u8 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State { #[default] Off, Starting, On, Again(Duration) }

/// One connection, for the internet or for calls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Link { state: State, failures: u32 }

impl Link {
    fn failed(&mut self, now: Duration) {
        self.state = State::Again(now + Duration::from_secs(5 << self.failures.min(6)));
        self.failures += 1;
    }
}

struct Pending { id: u16, asked: Vec<u8>, token: u32, until: Duration }

/// How long an answer may take; the slow ones wait for the network, and
/// nothing else waits for them.
/// 5, 15, 45 and 135 seconds after a refusal, then no more.
const NR_AGAIN: Duration = Duration::from_secs(5);
const NR_TRIES: u32 = 4;

fn limit(id: u16) -> Duration { Duration::from_secs(match id { sit::IMS_TEXT => 90, sit::DATA_START => 45, sit::NR_MODE => 30, _ => 10 }) }
fn slow(id: u16) -> bool { matches!(id, sit::IMS_TEXT | sit::DATA_START | sit::NR_MODE) }

pub struct Stack {
    wanted: Wanted,
    now: Duration,
    token: u32,
    todo: VecDeque<(u16, Vec<u8>)>,
    sent: Vec<Pending>,
    power_asked: Option<bool>,
    power_again: Option<Duration>,
    sim_asked: Duration,
    access: Option<Access>,
    /// Which of the internet's access points is next.
    turn: usize,
    profiles: fn(&str) -> Option<profile::Choice>,
    /// The modem is changing to its carrier's profile, until then at most.
    profile_until: Option<Duration>,
    rat: u8,
    /// What the modem was told of mobile data, here and abroad.
    allowed: Option<(bool, bool)>,
    /// Without it the modem doesn't even try to reach the data network, which
    /// is all that a data-only SIM has.
    attached: bool,
    nr_again: bool,
    /// Whether 5G was asked for, and whether the modem knows what it can do
    /// there: without that no data comes through.
    nr_on: bool,
    /// Only one SIM has 5G: after a change the other may still hold it, and
    /// this one is refused for a while. When to ask again, and how often it was.
    nr_wait: Option<Duration>,
    nr_tries: u32,
    /// Whether the 4G cell says it offers 5G beside it.
    nr_offered: bool,
    /// Megahertz of 5G in use now, beside 4G.
    nr_width: u32,
    files_given: Arc<AtomicBool>,
    internet: Link,
    /// Connections that an earlier run left on.
    left: Vec<Vec<u8>>,
    ims: Link,
    ims_answer: Vec<u8>,
    ims_app: Option<Vec<u8>>,
    /// The application that wants the PIN.
    pin_app: Vec<u8>,
    /// The size of the file's records, how many, and the one asked.
    records: (u8, u8, u8),
    servers: Vec<Ipv6Addr>,
    names: Vec<String>,
    dial: Option<String>,
    text: Option<Vec<u8>>,
    pub line: Line,
    pub heard: Vec<Heard>,
    /// Codes for the log, nothing about the owner.
    pub log: Vec<String>,
}

impl Stack {
    pub fn new(token: u32, wanted: Wanted) -> Stack {
        let mut stack = Stack {
            wanted, now: Duration::ZERO, token, todo: VecDeque::new(), sent: vec![], power_asked: None, power_again: None,
            sim_asked: Duration::ZERO, access: None, turn: 0, profiles: |_| None, profile_until: None, rat: 0, allowed: None, attached: false, nr_again: false, nr_on: false, nr_wait: None, nr_tries: 0, nr_offered: false, nr_width: 0, files_given: Arc::default(),
            internet: Link::default(), left: vec![], ims: Link::default(), ims_answer: vec![], ims_app: None, pin_app: vec![], records: (0, 0, 0),
            servers: vec![], names: vec![], dial: None, text: None, line: Line::default(), heard: vec![], log: vec![],
        };
        if !wanted.radio { stack.power_asked = Some(false) }
        // An earlier run may have left it on.
        stack.ask(sit::POWER_STATE, vec![]);
        stack.ask(sit::SIM_STATUS, vec![]);
        stack
    }

    /// How a SIM's carrier profile is found; without it none is sent.
    pub fn choosing(self, profiles: fn(&str) -> Option<profile::Choice>, files_given: Arc<AtomicBool>) -> Stack { Stack { profiles, files_given, ..self } }

    fn ask_nr(&mut self) {
        let mode = self.nr();
        if mode == NR_ON {
            self.ask(sit::PREF_NET_TYPE, PREF_NR_ALL.to_le_bytes().into());
            self.ask(sit::SA_MODE, SA_ON.into());
        }
        self.ask(sit::NR_MODE, vec![mode]);
    }
    /// 5G is for the SIM that has the internet.
    fn nr(&mut self) -> u8 {
        self.nr_on = self.wanted.data && self.files_given.load(Ordering::Relaxed);
        if self.nr_on { NR_ON } else { NR_OFF }
    }

    /// Once, however often it's asked before it goes.
    pub fn ask(&mut self, id: u16, data: Vec<u8>) {
        let item = (id, data);
        if !self.todo.contains(&item) { self.todo.push_back(item) }
    }

    /// The next request and its number: one at a time, and one slow one.
    pub fn next(&mut self) -> Option<(u32, u16, Vec<u8>)> {
        let busy = [false, true].map(|kind| self.sent.iter().any(|s| slow(s.id) == kind));
        let at = self.todo.iter().position(|(id, _)| !busy[slow(*id) as usize])?;
        let (id, asked) = self.todo.remove(at)?;
        self.token = self.token.wrapping_add(1);
        self.sent.push(Pending { id, asked: asked.clone(), token: self.token, until: self.now + limit(id) });
        Some((self.token, id, asked))
    }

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
        if wanted == self.wanted { return }
        let was_radio = self.wanted.radio;
        if wanted.data != self.wanted.data || wanted.radio != was_radio {
            (self.nr_on, self.nr_wait, self.nr_tries) = (false, None, 0);
            // Given up at once, for the SIM that takes the internet over.
            if !wanted.data && self.access.is_some() { self.ask(sit::NR_MODE, vec![NR_OFF]) }
        }
        self.wanted = wanted;
        if !wanted.radio {
            self.power_again = None;
            self.power(false);
        } else if !was_radio || (self.power_asked == Some(false) && self.power_again.is_none()) {
            self.power(true);
        }
        self.step();
    }

    pub fn tell(&mut self, ask: Ask) {
        match ask {
            // Only when the modem has no call of its own.
            Ask::Dial(number) => {
                self.dial = Some(number);
                self.todo.push_front((sit::CALLS, vec![]));
            }
            Ask::Pin(pin) => {
                let mut asked = vec![pin.len() as u8];
                asked.extend(pin.bytes());
                asked.resize(9, 0);
                asked.push(self.pin_app.len() as u8);
                asked.extend(&self.pin_app);
                asked.resize(26, 0);
                self.todo.push_front((sit::SIM_PIN, asked));
            }
            Ask::Answer => self.todo.push_front((sit::IMS_ANSWER, vec![1, 0, 1, 0, 0, 0])),
            Ask::HangUp(id) => self.todo.push_front((sit::IMS_HANG_UP, vec![id, 1, 0])),
            Ask::Tone(id, key) => self.todo.push_back((sit::IMS_TONE, vec![id, 0, key as u8])),
            Ask::Text(pdu) => {
                self.text = Some(pdu);
                self.todo.push_back((sit::TEXT_CENTRE, vec![]));
            }
            Ask::Stored(ticket) => {
                let [reference, calls] = ticket.to_le_bytes();
                self.todo.push_back((if calls == 1 { sit::IMS_TEXT_STORED } else { sit::TEXT_STORED }, vec![1, 0, 0, 0, reference, 0, 0, 0, 0]));
            }
            Ask::Resolved(servers) => {
                self.servers.extend(servers);
                self.join(false);
            }
            Ask::Reset => {
                self.log.push("radio off and on: a call didn't end".into());
                self.power_asked = Some(false);
                self.todo.push_front((sit::POWER, vec![1, 0, 0, 0, 0, 0]));
                if self.wanted.radio { self.power(true) }
            }
        }
    }

    /// Time since the start.
    pub fn tick(&mut self, now: Duration) {
        self.now = now;
        while let Some(at) = self.sent.iter().position(|s| now > s.until) {
            let Pending { id, asked, .. } = self.sent.remove(at);
            self.log.push(format!("{id:04x}: no answer"));
            // It may still start, and then nobody would know.
            if id == sit::DATA_START { self.ask(sit::DATA_END, vec![asked[0], 0]) }
            self.failed(id, &asked, Sent::Unknown);
        }
        // The files come a little after the start.
        if self.nr_wait.is_some_and(|at| now >= at) { self.nr_wait = None }
        if !self.nr_on && self.nr_wait.is_none() && self.nr_tries < NR_TRIES && self.profile_until.is_none() && self.line.packet.reach.on_network() && self.nr() == NR_ON {
            self.ask(sit::PREF_NET_TYPE, PREF_NR_ALL.to_le_bytes().into());
            self.ask(sit::SA_MODE, SA_ON.into());
            self.ask(sit::NR_MODE, vec![NR_ON]);
        }
        if self.profile_until.is_some_and(|at| now >= at) { self.profile_used() }
        if self.power_again.is_some_and(|at| now >= at) {
            self.power_asked = None;
            self.power(self.wanted.radio);
        }
        if now >= SIM_WAIT && self.power_asked.is_none() && self.access.is_none() && self.sent.is_empty() && self.todo.is_empty() && self.wanted.radio {
            self.log.push("radio on, the SIM isn't ready yet".into());
            self.power(true);
        }
        if matches!(self.line.sim, Sim::Unknown | Sim::Starting) && now >= self.sim_asked + SIM_AGAIN {
            self.sim_asked = now;
            self.ask(sit::SIM_STATUS, vec![]);
        }
        for link in [&mut self.internet, &mut self.ims] {
            if matches!(link.state, State::Again(at) if now >= at) { link.state = State::Off }
        }
        self.step();
    }

    pub fn take(&mut self, message: Message) {
        match message {
            // One that came too late is for nobody.
            Message::Answer { id, token, error, data } => {
                let Some(at) = self.sent.iter().position(|s| s.id == id && s.token == token) else { return };
                let asked = self.sent.remove(at).asked;
                if error == 0 { return self.answer(id, &asked, &data) }
                self.log.push(format!("{id:04x}: refused, {error}"));
                self.failed(id, &asked, Sent::Refused);
            }
            Message::Event { id, data } => self.event(id, &data),
        }
    }

    fn failed(&mut self, id: u16, asked: &[u8], how: Sent) {
        match id {
            sit::PROFILE => self.profile_used(),
            // Without the subscriber's network there are still calls.
            sit::IMSI if self.wanted.radio => self.power(true),
            // It may be on already.
            sit::POWER => {
                self.power_again = Some(self.now + POWER_AGAIN);
                self.ask(sit::POWER_STATE, vec![]);
            }
            // How many tries are left.
            sit::SIM_PIN => {
                self.heard.push(Heard::Pin(how));
                self.ask(sit::SIM_STATUS, vec![]);
            }
            // Some take it only with the radio on, after the carrier's profile, or on a network.
            sit::NR_MODE if self.line.radio != Some(true) || self.profile_until.is_some() || !self.line.packet.reach.on_network() => {
                self.nr_on = false;
                self.nr_again = true;
            }
            sit::NR_MODE if asked == [NR_ON] && self.wanted.data => {
                self.nr_on = false;
                self.nr_wait = Some(self.now + NR_AGAIN * 3u32.pow(self.nr_tries));
                self.nr_tries += 1;
            }
            sit::DATA_START if asked[0] == INTERNET => self.internet_failed(),
            sit::DATA_START | sit::SIM_FILE | sit::IMS_JOIN => self.ims_failed(),
            // Nothing was dialled yet.
            sit::CALLS => if self.dial.take().is_some() { self.heard.push(Heard::Dialed(Sent::Refused)) },
            sit::IMS_DIAL => self.heard.push(Heard::Dialed(how)),
            sit::IMS_ANSWER => self.heard.push(Heard::AnswerFailed),
            sit::TEXT_CENTRE => if self.text.take().is_some() { self.heard.push(Heard::TextSent(Sent::Refused)) },
            sit::IMS_TEXT => self.heard.push(Heard::TextSent(how)),
            _ => {}
        }
    }

    fn internet_failed(&mut self) {
        self.line.connection = None;
        self.turn += 1;
        // The waits grow only once every access point was tried.
        if self.access.as_ref().is_some_and(|a| self.turn % a.internet.len() != 0) {
            self.internet.state = State::Again(self.now + Duration::from_secs(1));
        } else { self.internet.failed(self.now) }
    }

    fn ims_failed(&mut self) {
        if self.ims.state == State::On { self.ask(sit::DATA_END, vec![ims::CONNECTION, 0]) }
        self.ims.failed(self.now);
        (self.line.ims, self.line.calls, self.line.texts) = (Ims::Failed, CallWay::Nothing, false);
    }

    fn answer(&mut self, id: u16, asked: &[u8], data: &[u8]) {
        match id {
            sit::SIM_STATUS => self.sim_status(data),
            sit::IMSI => {
                let digits = data.first().and_then(|n| data.get(1..1 + *n as usize)).and_then(|d| std::str::from_utf8(d).ok());
                self.access = digits.and_then(apn::find);
                self.line.access = self.access.is_some();
                self.turn = 0;
                // One that is on a network has it already.
                if let Some(choice) = digits.filter(|_| !self.line.packet.reach.on_network()).and_then(self.profiles) {
                    self.profile_until = Some(self.now + PROFILE_WAIT);
                    self.ask(sit::PROFILE, profile::request_in(&choice.folder, &choice.id));
                }
                self.set_up();
            }
            sit::SIM_PIN => {
                self.heard.push(Heard::Pin(Sent::Yes));
                self.ask(sit::SIM_STATUS, vec![]);
            }
            sit::POWER_STATE => {
                self.power_is(data);
                if self.line.radio == Some(true) {
                    self.power_asked = Some(true);
                    self.power_again = None;
                    self.todo.push_front((sit::DATA_LIST, vec![]));
                    if !self.wanted.radio { self.power(false) }
                }
            }
            sit::DATA_LIST => self.left = connections(data).unwrap_or_default().into_iter().filter(|c| usable(c)).map(<[u8]>::to_vec).collect(),
            sit::POWER => {
                self.line.radio = Some(asked[0] == 2);
                if asked[0] == 2 {
                    if std::mem::take(&mut self.nr_again) { self.ask_nr() }
                    self.look();
                } else { self.off_network() }
            }
            sit::PACKET_STATE if data.len() >= 4 => {
                let mut place = place(data[0], data[3]);
                self.nr_offered = place.network == Network::G4 && place.reach.on_network() && offers_nr(data);
                if place.network != Network::G4 || !place.reach.on_network() { self.nr_width = 0 }
                if place.network == Network::G4 && place.reach.on_network() && (self.nr_offered || self.nr_width > 0) {
                    place.network = Network::G4With5;
                }
                if place != self.line.packet {
                    let kind = if place.network == Network::G4With5 { "5G NSA" } else { place.tech };
                    self.log.push(format!("data network: {}, reject {}, {kind}", place.reach.name(), data[1]));
                }
                (self.line.packet, self.rat) = (place, data[3]);
                if self.line.calls != CallWay::Nothing { self.line.calls = way(place.network) }
                if place.reach.on_network() && self.profile_until.is_none() && std::mem::take(&mut self.nr_again) { self.ask_nr() }
                self.step();
            }
            sit::VOICE_STATE if data.len() >= 3 => {
                let place = place(data[0], data[2]);
                if place != self.line.voice { self.log.push(format!("voice network: {}, reject {}, {}", place.reach.name(), data[1], place.tech)) }
                self.line.voice = place;
            }
            sit::OPERATOR => {
                let text = |from: usize, to: usize| data.get(from..to).map_or(String::new(), |d| {
                    String::from_utf8_lossy(d.split(|b| *b == 0).next().unwrap_or(&[])).trim_end_matches('#').trim().to_string()
                });
                self.line.plmn = Some(text(0, 6)).filter(|p| p.bytes().all(|b| b.is_ascii_digit())).unwrap_or_default();
                self.line.operator = [text(6, 38), text(38, 102)].into_iter().find(|n| !n.is_empty() && !n.chars().any(char::is_control)).unwrap_or_default();
            }
            sit::PACKET_SERVICE => {
                self.attached = true;
                self.step();
            }
            sit::DATA_START if asked[0] == INTERNET => self.connected(data),
            sit::DATA_START => self.calls_connected(data),
            sit::SIM_FILE => self.sim_file(asked, data),
            sit::CALLS => if let Some(number) = self.dial.take() {
                if data == [0; 4] { self.todo.push_front((sit::IMS_DIAL, ims::dial(&number))) }
                else { self.heard.push(Heard::Dialed(Sent::Refused)) }
            },
            sit::IMS_DIAL => self.heard.push(Heard::Dialed(Sent::Yes)),
            sit::TEXT_CENTRE => if let Some(pdu) = self.text.take() {
                if data.len() == 13 && (1..=12).contains(&data[0]) && pdu.len() <= 246 {
                    let mut out = [data, &[pdu.len() as u8], &pdu].concat();
                    out.resize(260, 0);
                    self.todo.push_back((sit::IMS_TEXT, out));
                } else { self.heard.push(Heard::TextSent(Sent::Refused)) }
            },
            sit::IMS_TEXT => self.heard.push(Heard::TextSent(match u32_at(data, 249) { Some(0) => Sent::Yes, Some(_) => Sent::Refused, None => Sent::Unknown })),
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
            sit::PROFILE_DONE if self.profile_until.is_some() => {
                self.log.push(format!("carrier profile: {:?}, {:?}", u32_at(data, 0), u32_at(data, 4)));
                self.profile_used();
            }
            sit::POWER_CHANGED => self.power_is(data),
            sit::SIGNAL => self.line.signal = signal(data),
            sit::CARRIERS => {
                let width = nr_width(data);
                if width != self.nr_width { self.log.push(format!("5G beside 4G: {width} MHz")) }
                self.nr_width = width;
                if self.line.packet.reach.on_network() {
                    if width > 0 && self.line.packet.network == Network::G4 { self.line.packet.network = Network::G4With5 }
                    else if width == 0 && !self.nr_offered && self.line.packet.network == Network::G4With5 { self.line.packet.network = Network::G4 }
                }
            }
            // The network or the modem may end a connection by itself.
            sit::DATA_CHANGED => {
                if self.internet.state == State::On && !listed(data, INTERNET) {
                    self.log.push("the modem ended the connection".into());
                    self.internet_failed();
                    self.ask(sit::PACKET_STATE, vec![]);
                }
                if self.ims.state == State::On && !listed(data, ims::CONNECTION) {
                    self.log.push("the modem ended the connection for calls".into());
                    self.ask(sit::IMS_LEAVE, ims::LEAVE.into());
                    self.ims.state = State::Off;
                    self.ims_failed();
                }
            }
            sit::IMS_STATE if self.ims.state == State::On => if let Some((calls, texts)) = ims::registered(data) {
                self.log.push(format!("calls: state {}, can {}, {}", data[0], data[1], u16_at(data, 6).unwrap_or(0)));
                self.line.calls = if calls { way(self.line.packet.network) } else { CallWay::Nothing };
                self.line.texts = texts;
                self.line.ims = if calls || texts { self.ims.failures = 0; Ims::On } else { Ims::Trying };
            },
            sit::IMS_RING => if let Some((id, number)) = ims::ring(data) { self.heard.push(Heard::Ring { id, number }) },
            sit::IMS_CALL => if let Some((id, state)) = ims::call(data) { self.heard.push(Heard::Call { id, state }) },
            sit::TEXT_IN | sit::TEXT_REPORT | sit::IMS_TEXT_IN | sit::IMS_TEXT_REPORT => {
                let calls = matches!(id, sit::IMS_TEXT_IN | sit::IMS_TEXT_REPORT);
                // The service centre's number comes first.
                let content = data.get(1).and_then(|n| data.get(2..2 + *n as usize)).and_then(|d| d.get(1 + *d.first()? as usize..));
                match content {
                    Some(pdu) => {
                        let pdu = matches!(id, sit::TEXT_IN | sit::IMS_TEXT_IN).then(|| pdu.to_vec());
                        self.heard.push(Heard::Text { ticket: u16::from_le_bytes([data[0], calls as u8]), pdu });
                    }
                    // Not taken: the network has it still.
                    None => self.log.push(format!("{id:04x}: {} bytes can't be read", data.len())),
                }
            }
            _ => {}
        }
    }

    fn power_is(&mut self, data: &[u8]) {
        self.line.radio = match u32_at(data, 0) { Some(2 | 10) => Some(true), Some(0 | 1 | 3) => Some(false), _ => None };
        match self.line.radio { Some(true) => self.look(), Some(false) => self.off_network(), None => {} }
    }

    fn off_network(&mut self) {
        (self.line.packet, self.line.voice, self.line.signal, self.rat, self.nr_offered, self.nr_width) = (Place::default(), Place::default(), 0, 0, false, 0);
        self.line.plmn.clear();
        self.line.operator.clear();
        self.disconnected();
    }

    fn disconnected(&mut self) {
        (self.internet, self.ims) = (Link::default(), Link::default());
        self.left.clear();
        self.todo.retain(|(id, _)| *id != sit::DATA_START);
        (self.line.connection, self.line.ims, self.line.calls, self.line.texts) = (None, Ims::Off, CallWay::Nothing, false);
    }

    fn sim_status(&mut self, data: &[u8]) {
        self.sim_asked = self.now;
        let apps: Vec<&[u8]> = data.get(3..).unwrap_or(&[]).as_chunks::<APP>().0.iter().map(|a| &a[..]).take(data.get(2).map_or(0, |n| *n as usize)).collect();
        self.ims_app = isim::app(&apps);
        // The newer kind of SIM's application, or else the older one's.
        let app = apps.iter().find(|a| a[0] == 2).or(apps.iter().find(|a| a[0] == 1)).or(apps.first());
        let was = self.line.sim;
        self.line.sim = match (data.first(), app.map(|a| a[1])) {
            (Some(0), _) => Sim::Absent,
            (Some(2), _) => Sim::Broken,
            (Some(1), Some(2)) => Sim::Pin,
            (Some(1), Some(3)) => Sim::Puk,
            (Some(1), Some(4)) => Sim::NetworkLocked,
            (Some(1), Some(5)) => Sim::Ready,
            (Some(1), _) => Sim::Starting,
            _ => Sim::Unknown,
        };
        self.pin_app = app.filter(|a| a[3] <= 16).map_or(vec![], |a| a[4..4 + a[3] as usize].to_vec());
        self.line.pin_tries = app.filter(|_| self.line.sim == Sim::Pin).map(|a| a[59]);
        if self.line.sim == was { return }
        self.log.push(format!("SIM: {}", self.line.sim.name()));
        if self.line.sim == Sim::Ready {
            let Some(app) = app.filter(|a| (1..=16).contains(&a[3])) else { return self.set_up() };
            let mut asked = vec![app[3]];
            asked.extend(&app[4..4 + app[3] as usize]);
            asked.resize(17, 0);
            self.ask(sit::IMSI, asked);
        } else {
            (self.access, self.line.access, self.allowed, self.attached) = (None, false, None, false);
            if was == Sim::Ready { self.disconnected() }
            if self.line.sim.settled() && self.wanted.radio { self.power(true) }
        }
    }

    /// The SIM's own access points, then the radio, once.
    fn set_up(&mut self) {
        if let Some(Access { attach, internet, .. }) = self.access.clone() {
            self.ask(sit::ATTACH_APN, attach_request(&attach));
            self.ask(sit::DATA_PROFILE, profile_request(&internet[0]));
            self.step();
            self.ask(sit::PACKET_SERVICE, vec![1]);
        } else {
            self.log.push("no access point is known for this SIM".into());
        }
        if self.profile_until.is_some() {
            self.nr_again = true;
        } else {
            self.ask_nr();
            if self.wanted.radio { self.power(true) }
        }
    }

    /// The radio starts with it, or again if it was on.
    fn profile_used(&mut self) {
        if self.profile_until.take().is_none() || !self.wanted.radio { return }
        if self.line.radio == Some(true) && !self.line.packet.reach.on_network() {
            self.power_asked = Some(false);
            self.ask(sit::POWER, vec![1, 0, 0, 0, 0, 0]);
            // Back on at once, as after a PIN typed late, it never joins.
            self.power_again = Some(self.now + RADIO_REST);
            return;
        }
        self.power(true);
        if self.line.radio == Some(true) && std::mem::take(&mut self.nr_again) { self.ask_nr() }
    }

    /// The connections that are wanted, known and possible.
    fn step(&mut self) {
        let Some(access) = self.access.clone() else { return };
        let allowed = (self.wanted.data, self.wanted.data_abroad);
        if self.allowed != Some(allowed) {
            self.allowed = Some(allowed);
            self.ask(sit::DATA_ALLOWED, vec![allowed.0 as u8, allowed.1 as u8]);
        }
        let abroad = self.line.packet.reach == Reach::Abroad;
        let there = self.wanted.radio && self.attached && self.line.packet.reach.on_network();
        let may = self.wanted.radio && self.wanted.data && (self.wanted.data_abroad || !abroad);
        if there && may && self.internet.state == State::Off {
            self.start(INTERNET, &access.internet[self.turn % access.internet.len()], abroad);
        } else if self.wanted.radio && !may && self.internet.state == State::On {
            self.internet = Link::default();
            self.line.connection = None;
            self.ask(sit::DATA_END, vec![INTERNET, 0]);
        }
        if let (true, Network::G4 | Network::G4With5, State::Off, Some(calls)) = (there, self.line.packet.network, self.ims.state, &access.ims) {
            self.line.ims = Ims::Trying;
            self.ask(sit::IMS_START, ims::START.into());
            self.start(ims::CONNECTION, calls, abroad);
        }
    }

    fn start(&mut self, id: u8, apn: &Apn, abroad: bool) {
        let link = if id == INTERNET { &mut self.internet } else { &mut self.ims };
        link.state = State::Starting;
        let Some(at) = self.left.iter().position(|c| c[2] == id) else {
            return self.ask(sit::DATA_START, data_request(id, apn, abroad, self.rat));
        };
        let left = self.left.remove(at);
        self.log.push(format!("connection {id} was still on"));
        if id == INTERNET { return self.connected(&left) }
        self.ask(sit::IMS_LEAVE, ims::LEAVE.into());
        self.calls_connected(&left);
    }

    fn connected(&mut self, data: &[u8]) {
        // No longer wanted.
        if self.internet.state != State::Starting { return self.ask(sit::DATA_END, vec![INTERNET, 0]) }
        if !usable(data) || data[2] != INTERNET {
            self.log.push(format!("no connection: {:?}", u16_at(data, 0)));
            return self.internet_failed();
        }
        // Each place has room for an address of either kind, one after the other.
        let four = |at: usize| Some(Ipv4Addr::new(data[at], data[at + 1], data[at + 2], data[at + 3])).filter(|a| !a.is_unspecified());
        let six = |at: usize| data[at + 4..at + 20].try_into().ok().map(|a: [u8; 16]| Ipv6Addr::from(a)).filter(|a| !a.is_unspecified());
        let address = four(5).filter(|_| data[4] != 2);
        let address6 = six(5).filter(|_| data[4] != 1);
        self.log.push(format!("connected, {}", match (address, address6) { (Some(_), Some(_)) => "IPv4 and IPv6", (None, _) => "IPv6", _ => "IPv4" }));
        self.internet = Link { state: State::On, failures: 0 };
        self.line.connection = Some(Connection {
            // Each connection has its own, by its number.
            devices: vec![format!("rmnet{}", INTERNET - 1)],
            address, address6,
            dns: [0x1a, 0x2e].into_iter().flat_map(|at| [four(at).map(IpAddr::V4), six(at).map(IpAddr::V6)]).flatten().collect(),
        });
        self.step();
    }

    fn calls_connected(&mut self, data: &[u8]) {
        if self.ims.state != State::Starting { return self.ask(sit::DATA_END, vec![ims::CONNECTION, 0]) }
        if !usable(data) || data[2] != ims::CONNECTION {
            self.log.push(format!("no connection for calls: {:?}", u16_at(data, 0)));
            return self.ims_failed();
        }
        self.ims.state = State::On;
        self.ims_answer = data.into();
        self.servers.clear();
        self.names.clear();
        match &self.ims_app {
            Some(app) if ims::join(data, &[]).is_none() => {
                let request = isim::about(app);
                self.ask(sit::SIM_FILE, request);
            }
            _ => self.join(false),
        }
    }

    fn sim_file(&mut self, asked: &[u8], data: &[u8]) {
        if self.ims.state != State::On { return }
        let content = isim::content(data);
        if asked == isim::about(self.ims_app.as_deref().unwrap_or(&[])) {
            let (size, count) = content.and_then(isim::records).unwrap_or((0, 0));
            self.records = (size, count.min(RECORDS), 0);
        } else {
            match content.and_then(isim::server) {
                Some(isim::Server::Address(a)) => self.servers.push(a),
                Some(isim::Server::Name(n)) if !self.names.contains(&n) => self.names.push(n),
                _ => {}
            }
        }
        let (size, count, number) = &mut self.records;
        if let (true, Some(app)) = (*number < *count, &self.ims_app) {
            *number += 1;
            let request = isim::record(app, *number, *size);
            return self.ask(sit::SIM_FILE, request);
        }
        self.join(true)
    }

    /// Tells the modem's calls part where to go. `names`: the first of them
    /// may still be looked up, once.
    fn join(&mut self, names: bool) {
        if self.ims.state != State::On { return }
        if let Some(request) = ims::join(&self.ims_answer, &self.servers) {
            self.ask(sit::IMS_MENU, ims::menu());
            self.ask(sit::IMS_MENU, ims::settings_menu());
            return self.ask(sit::IMS_JOIN, request);
        }
        if !names || self.names.is_empty() {
            self.log.push("no server for calls is known".into());
            return self.ims_failed();
        }
        self.heard.push(Heard::Resolve(self.names.remove(0)));
    }
}

fn place(state: u8, rat: u8) -> Place {
    let reach = match state { 0 => Reach::Nothing, 1 => Reach::Home, 2 => Reach::Searching, 3 => Reach::Denied, 5 => Reach::Abroad, _ => Reach::Unknown };
    let (network, tech) = match rat {
        0 => (Network::Nothing, ""),
        1 => (Network::G2, "GPRS"), 2 => (Network::G2, "EDGE"), 16 => (Network::G2, "GSM"),
        3 => (Network::G3, "UMTS"), 9 => (Network::G3, "HSDPA"), 10 => (Network::G3, "HSUPA"), 11 => (Network::G3, "HSPA"), 15 => (Network::G3, "HSPA+"),
        // With 5G added it says so elsewhere.
        14 => (Network::G4, "LTE"), 20 => (Network::G4, "LTE-CA"),
        21 => (Network::G5, "NR"), 22 => (Network::Unknown, "NR"),
        _ => (Network::Unknown, ""),
    };
    Place { reach, network, tech }
}

/// Of the carriers in use, how much is 5G.
fn nr_width(data: &[u8]) -> u32 {
    let count = u32_at(data, 0).unwrap_or(0) as usize;
    data.get(4..).unwrap_or(&[]).as_chunks::<62>().0.iter().take(count).filter(|c| matches!(c[5], 21 | 22)).map(|c| u32_at(c, 1).unwrap_or(0) / 1000).sum()
}

/// Whether this 4G cell offers 5G beside it, and the modem may use it.
fn offers_nr(packet_state: &[u8]) -> bool { packet_state.get(39) == Some(&1) && packet_state.get(41) == Some(&1) }

/// How a call through IMS goes there.
fn way(network: Network) -> CallWay {
    if matches!(network, Network::G4 | Network::G4With5) { CallWay::VoLte } else { CallWay::Unknown }
}

/// An answer that says that a connection is on.
fn usable(data: &[u8]) -> bool { data.len() >= 132 && u16_at(data, 0) == Some(0) && matches!(data[3], 1 | 2) && data[5..25].iter().any(|b| *b != 0) }

/// 4G's, of what the modem measures: -140 to -44 dBm as 0 to 100.
fn signal(data: &[u8]) -> u8 {
    let lte = u16_at(data, 0).is_some_and(|kinds| kinds & 4 != 0) && data.len() >= 198;
    match u32_at(data, 0x42) {
        Some(dbm @ 44..=140) if lte => ((140 - dbm) * 100 / 96) as u8,
        _ => 0,
    }
}

/// The items of a list of connections; `None` in an unknown form.
fn connections(data: &[u8]) -> Option<Vec<&[u8]>> {
    let (&count, items) = data.split_first()?;
    if count == 0 { return Some(vec![]) }
    let size = items.len() / count as usize;
    (size >= 132 && items.len() % count as usize == 0).then(|| items.chunks(size).collect())
}
/// Whether it's still on. A list that can't be read ends nothing.
fn listed(data: &[u8], id: u8) -> bool { connections(data).is_none_or(|c| c.iter().any(|i| i[2] == id && i[3] != 0)) }

/// Offsets below are of the whole message, as the modem's own; the header's
/// 12 bytes come off.
fn put(out: &mut [u8], at: usize, data: &[u8]) { out[at - 12..at - 12 + data.len()].copy_from_slice(data) }

fn front(length: usize, id: u8, apn: &Apn, rat: u8) -> Vec<u8> {
    let mut out = vec![0; length - 12];
    put(&mut out, 0x0c, &[id, rat]);
    put(&mut out, 0x10, apn.name.as_bytes());
    put(&mut out, 0x75, apn.user.as_bytes());
    put(&mut out, 0xa7, apn.password.as_bytes());
    put(&mut out, 0xd9, &[apn.auth, apn.ip]);
    out
}

fn attach_request(apn: &Apn) -> Vec<u8> {
    let mut out = front(251, INTERNET, apn, 14);
    put(&mut out, 0xf5, &[2]);
    put(&mut out, 0xf8, &[apn.ip_abroad]);
    out
}

fn data_request(id: u8, apn: &Apn, abroad: bool, rat: u8) -> Vec<u8> {
    let ip = if abroad { apn.ip_abroad } else { apn.ip };
    let mut out = front(983, id, &Apn { ip, ..*apn }, rat);
    let calls = id == ims::CONNECTION;
    if calls {
        put(&mut out, 0x0f, &[1]);
        put(&mut out, 0xdb, &[ip]);
    }
    put(&mut out, 0xf1, &if calls { 0x40u32 } else { 1 }.to_le_bytes());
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
    use crate::modem::CallState;

    const ALL: Wanted = Wanted { radio: true, data: true, data_abroad: false };
    const FRANCE: &str = "208010000000001";

    fn sim(state: u8) -> Vec<u8> {
        let mut out = vec![1, 0, 2];
        for (kind, last) in [(2, 2), (5, 4)] {
            let at = out.len();
            out.extend([kind, state, 0, 7, 0xa0, 0, 0, 0, 0x87, 0x10, last]);
            out.resize(at + APP, 0);
        }
        out
    }
    fn connection(id: u8, status: u8) -> Vec<u8> {
        let mut out = vec![0; 292];
        (out[0], out[2], out[3], out[4]) = (status, id, 2, 3);
        out[5..9].copy_from_slice(&[192, 0, 2, id]);
        out[9..11].copy_from_slice(&[0x20, 1]);
        out[0x1a..0x1e].copy_from_slice(&[192, 0, 2, 53]);
        if id == 2 { (out[0x42], out[0x43]) = (1, 192) }
        out
    }
    fn event(s: &mut Stack, id: u16, data: &[u8]) { s.take(Message::Event { id, data: data.into() }) }

    type Special<'a> = &'a dyn Fn(u16, &[u8]) -> Option<(u8, Vec<u8>)>;

    /// Answers with this, or as a good modem does.
    fn reply(s: &mut Stack, state: u8, subscriber: &str, special: Special) -> Vec<(u16, Vec<u8>)> {
        let mut sent = vec![];
        while let Some((token, id, asked)) = s.next() {
            assert!(sit::request(id, 1, &asked).is_some(), "{id:04x} may be sent");
            let (error, data) = special(id, &asked).unwrap_or_else(|| (0, match id {
                sit::SIM_STATUS => sim(5),
                sit::POWER_STATE => vec![1, 0, 0, 0],
                sit::IMSI => [&[subscriber.len() as u8], subscriber.as_bytes()].concat(),
                sit::PACKET_STATE => vec![state, 0, 0, 14],
                sit::VOICE_STATE => vec![state, 0, 14],
                sit::OPERATOR => { let mut o = vec![0; 107]; o[..6].copy_from_slice(b"20801#"); o[6..14].copy_from_slice(b"Orange F"); o }
                sit::DATA_START => connection(asked[0], 0),
                sit::DATA_LIST => vec![0],
                sit::CALLS => vec![0; 4],
                sit::TEXT_CENTRE => vec![7; 13],
                sit::IMS_TEXT => vec![0; 253],
                _ => vec![],
            }));
            sent.push((id, asked));
            s.take(Message::Answer { id, token, error, data });
            assert!(sent.len() < 200, "it goes round and round");
        }
        sent
    }
    fn run(s: &mut Stack, state: u8, subscriber: &str) -> Vec<u16> { reply(s, state, subscriber, &|_, _| None).into_iter().map(|(id, _)| id).collect() }
    fn on() -> Stack { let mut s = Stack::new(0, ALL); run(&mut s, 1, FRANCE); event(&mut s, sit::IMS_STATE, &[2, 3, 0, 0, 0, 0, 0, 0]); s }
    fn ids(sent: Vec<(u16, Vec<u8>)>) -> Vec<u16> { sent.into_iter().map(|(id, _)| id).collect() }

    #[test]
    fn from_start_to_internet_and_calls() {
        let mut s = Stack::new(7, ALL);
        let sent = run(&mut s, 1, FRANCE);
        assert_eq!(sent, [sit::POWER_STATE, sit::SIM_STATUS, sit::IMSI, sit::ATTACH_APN, sit::DATA_PROFILE, sit::DATA_ALLOWED, sit::PACKET_SERVICE, sit::NR_MODE, sit::POWER,
            sit::PACKET_STATE, sit::VOICE_STATE, sit::OPERATOR, sit::DATA_START, sit::IMS_START, sit::DATA_START, sit::IMS_MENU, sit::IMS_MENU, sit::IMS_JOIN]
            .into_iter().collect::<Vec<_>>(), "{sent:04x?}");
        assert_eq!((s.line.sim, s.line.radio, s.line.packet, s.line.plmn.as_str(), s.line.operator.as_str()),
            (Sim::Ready, Some(true), Place { reach: Reach::Home, network: Network::G4, tech: "LTE" }, "20801", "Orange F"));
        let c = s.line.connection.as_ref().unwrap();
        assert_eq!((c.address, &c.dns[..], c.devices[0].as_str(), c.devices.contains(&"rmnet1".into())), (Some(Ipv4Addr::new(192, 0, 2, 1)), &[IpAddr::from([192, 0, 2, 53])][..], "rmnet0", false));
        assert_eq!((s.line.ims, s.line.calls, s.line.texts), (Ims::Trying, CallWay::Nothing, false));
        event(&mut s, sit::IMS_STATE, &[2, 3, 0, 0, 0, 0, 0, 0]);
        assert_eq!((s.line.ims, s.line.calls, s.line.texts), (Ims::On, CallWay::VoLte, true));
        event(&mut s, sit::IMS_STATE, &[1, 0, 0, 0, 0, 0, 3, 0]);
        assert_eq!((s.line.ims, s.line.calls, s.line.texts), (Ims::Trying, CallWay::Nothing, false));
        assert!(!s.log.join(" ").contains("2080100") && !s.log.join(" ").contains("192."), "nothing private in the log");
        s.tick(Duration::from_secs(600));
        assert!(s.next().is_none(), "nothing is asked in a loop");
    }

    #[test]
    fn what_the_modem_is_told_of_data() {
        let mut s = Stack::new(0, Wanted { data: false, ..ALL });
        let sent = reply(&mut s, 1, FRANCE, &|_, _| None);
        assert!(sent.contains(&(sit::DATA_ALLOWED, vec![0, 0])) && !sent.iter().any(|(id, a)| *id == sit::DATA_START && a[0] == INTERNET), "calls don't need mobile data");
        s.want(Wanted { data_abroad: true, ..ALL });
        let sent = reply(&mut s, 1, "", &|_, _| None);
        assert_eq!((sent[0].clone(), sent[1].0, sent.len()), ((sit::DATA_ALLOWED, vec![1, 1]), sit::DATA_START, 2));
    }

    /// The modem sees every network and joins none until it has the profile.
    #[test]
    fn the_carriers_profile_comes_first() {
        let start = || Stack { profiles: |imsi| imsi.starts_with("20801").then(|| profile::Choice::stock([7; 20])), ..Stack::new(0, ALL) };
        let mut s = start();
        let sent = run(&mut s, 0, FRANCE);
        assert!(sent.contains(&sit::PROFILE) && !sent.contains(&sit::POWER), "{sent:04x?}");
        event(&mut s, sit::PROFILE_DONE, &[1, 0, 0, 0, 0, 0, 0, 0]);
        let sent = run(&mut s, 1, "");
        assert!(sent.contains(&sit::POWER) && !sent.contains(&sit::PROFILE) && s.line.connection.is_some());
        // The radio is on already: off, a rest, then on.
        let mut s = start();
        reply(&mut s, 0, FRANCE, &|id, _| (id == sit::POWER_STATE).then(|| (0, vec![2, 0, 0, 0])));
        event(&mut s, sit::PROFILE_DONE, &[1, 0, 0, 0, 0, 0, 0, 0]);
        let powers = |sent: Vec<(u16, Vec<u8>)>| sent.into_iter().filter(|(id, _)| *id == sit::POWER).map(|(_, a)| a[0]).collect::<Vec<_>>();
        assert_eq!(powers(reply(&mut s, 0, "", &|_, _| None)), [1]);
        s.want(Wanted { data_abroad: true, ..ALL });
        s.tick(Duration::from_secs(3));
        assert!(powers(reply(&mut s, 0, "", &|_, _| None)).is_empty(), "still resting");
        s.tick(RADIO_REST);
        let after = reply(&mut s, 1, "", &|_, _| None);
        assert_eq!(powers(after.clone()), [2]);
        assert!(after.iter().any(|(id, _)| *id == sit::NR_MODE) && s.line.connection.is_some());
        // Aeroplane mode during the rest cancels the restart.
        let mut s = start();
        reply(&mut s, 0, FRANCE, &|id, _| (id == sit::POWER_STATE).then(|| (0, vec![2, 0, 0, 0])));
        event(&mut s, sit::PROFILE_DONE, &[1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(powers(reply(&mut s, 0, "", &|_, _| None)), [1]);
        s.want(Wanted { radio: false, ..ALL });
        s.tick(RADIO_REST + Duration::from_secs(5));
        assert!(powers(reply(&mut s, 0, "", &|_, _| None)).is_empty());
        // On a network it's left alone.
        let mut s = start();
        assert!(!ids(reply(&mut s, 1, FRANCE, &|id, _| (id == sit::POWER_STATE).then(|| (0, vec![2, 0, 0, 0])))).contains(&sit::PROFILE));
        // Refused, or never done: the radio starts all the same.
        let mut s = start();
        assert!(ids(reply(&mut s, 1, FRANCE, &|id, _| (id == sit::PROFILE).then(|| (2, vec![])))).contains(&sit::POWER));
        let mut s = start();
        run(&mut s, 1, FRANCE);
        s.tick(Duration::from_secs(30));
        assert!(run(&mut s, 1, "").contains(&sit::POWER));
    }

    #[test]
    fn no_5g_before_the_modem_has_its_files() {
        let given = Arc::new(AtomicBool::new(false));
        let mut s = Stack::new(0, ALL).choosing(|_| None, given.clone());
        let nr = |sent: Vec<(u16, Vec<u8>)>| sent.into_iter().filter(|(id, _)| *id == sit::NR_MODE).map(|(_, a)| a[0]).collect::<Vec<_>>();
        assert_eq!(nr(reply(&mut s, 1, FRANCE, &|_, _| None)), [0]);
        given.store(true, Ordering::Relaxed);
        for _ in 0..2 { s.tick(Duration::from_secs(9)) }
        let enabled = reply(&mut s, 1, "", &|_, _| None);
        assert_eq!(nr(enabled.clone()), [3]);
        assert!(enabled.contains(&(sit::PREF_NET_TYPE, PREF_NR_ALL.to_le_bytes().to_vec())));
        assert!(enabled.contains(&(sit::SA_MODE, SA_ON.to_vec())));
        // The other SIM stays without it.
        let mut s = Stack::new(0, Wanted { data: false, ..ALL }).choosing(|_| None, given.clone());
        assert_eq!(nr(reply(&mut s, 1, FRANCE, &|_, _| None)), [0]);
        s.tick(Duration::from_secs(9));
        assert!(nr(reply(&mut s, 1, "", &|_, _| None)).is_empty());
        // Refused before radio on and before on a network: tried again on each, never in a loop.
        let mut s = Stack::new(0, ALL).choosing(|_| None, given.clone());
        let refused = reply(&mut s, 2, FRANCE, &|id, _| (id == sit::NR_MODE).then(|| (2, vec![])));
        assert_eq!(nr(refused), [3, 3]);
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        assert_eq!(nr(reply(&mut s, 1, "", &|_, _| None)), [3]);
        // Radio already on, refused before registration, then still refused on network: stops cleanly.
        let mut s = Stack::new(0, ALL).choosing(|_| None, given.clone());
        let refused = reply(&mut s, 2, FRANCE, &|id, _| match id {
            sit::POWER_STATE => Some((0, vec![2, 0, 0, 0])),
            sit::NR_MODE => Some((2, vec![])),
            _ => None,
        });
        assert_eq!(nr(refused), [3]);
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        assert_eq!(nr(reply(&mut s, 1, "", &|id, _| (id == sit::NR_MODE).then(|| (2, vec![])))), [3]);
        // The other SIM may still hold it: a few times more, further and further apart.
        let mut when = vec![];
        for second in 1..600 {
            s.tick(Duration::from_secs(second));
            if !nr(reply(&mut s, 1, "", &|id, _| (id == sit::NR_MODE).then(|| (2, vec![])))).is_empty() { when.push(second) }
        }
        assert_eq!(when, [5, 20, 65], "never in a loop");
        // The internet goes to the other SIM, and comes back.
        s.want(Wanted { data: false, ..ALL });
        assert_eq!(nr(reply(&mut s, 1, "", &|_, _| None)), [0]);
        s.want(ALL);
        s.tick(Duration::from_secs(601));
        assert_eq!(nr(reply(&mut s, 1, "", &|_, _| None)), [3]);
        s.tick(Duration::from_secs(700));
        assert!(nr(reply(&mut s, 1, "", &|_, _| None)).is_empty());
        // Late PIN with a carrier's profile: off, rest, on, then 5G.
        let mut s = Stack::new(0, ALL).choosing(|imsi| imsi.starts_with("20801").then(|| profile::Choice::stock([7; 20])), given);
        let mut locked = sim(2);
        locked[3 + 59] = 3;
        reply(&mut s, 0, "", &|id, _| (id == sit::SIM_STATUS).then(|| (0, locked.clone())));
        assert_eq!(s.line.radio, Some(true));
        s.tell(Ask::Pin("1234".into()));
        let sent = reply(&mut s, 0, FRANCE, &|_, _| None);
        assert!(sent.iter().any(|(id, _)| *id == sit::PROFILE) && nr(sent).is_empty());
        event(&mut s, sit::PROFILE_DONE, &[1, 0, 0, 0, 0, 0, 0, 0]);
        assert!(nr(reply(&mut s, 0, "", &|_, _| None)).is_empty());
        s.tick(RADIO_REST);
        assert_eq!(nr(reply(&mut s, 1, "", &|_, _| None)), [3]);
    }

    #[test]
    fn five_g_beside_four_g_and_alone() {
        let packet = |state: u8, rat: u8, endc: u8, nr: u8| {
            let mut d = vec![0; 42];
            (d[0], d[3], d[39], d[41]) = (state, rat, endc, nr);
            d
        };
        let carrier = |rat: u8, khz: u32| {
            let mut d = vec![0; 4 + 62];
            d[..4].copy_from_slice(&1u32.to_le_bytes());
            (d[4], d[4 + 5]) = (2, rat);
            d[5..9].copy_from_slice(&khz.to_le_bytes());
            d
        };
        let mut s = on();
        assert_eq!(s.line.packet, Place { reach: Reach::Home, network: Network::G4, tech: "LTE" });
        // A 4G cell that offers 5G beside it shows 5G NSA before any 5G carrier is added.
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        reply(&mut s, 1, "", &|id, _| (id == sit::PACKET_STATE).then(|| (0, packet(1, 14, 1, 1))));
        assert_eq!(s.line.packet, Place { reach: Reach::Home, network: Network::G4With5, tech: "LTE" });
        // Adding and dropping a 5G carrier logs its width and keeps 5G NSA while the cell offers it.
        event(&mut s, sit::CARRIERS, &carrier(21, 100_000));
        assert!(s.log.iter().any(|l| l == "5G beside 4G: 100 MHz"));
        assert_eq!(s.line.packet.network, Network::G4With5);
        event(&mut s, sit::CARRIERS, &carrier(14, 20_000));
        assert!(s.log.iter().any(|l| l == "5G beside 4G: 0 MHz"));
        assert_eq!(s.line.packet.network, Network::G4With5);
        // Without the offer, only an active 5G carrier makes it 5G NSA.
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        reply(&mut s, 1, "", &|id, _| (id == sit::PACKET_STATE).then(|| (0, packet(1, 20, 0, 0))));
        assert_eq!(s.line.packet, Place { reach: Reach::Home, network: Network::G4, tech: "LTE-CA" });
        event(&mut s, sit::CARRIERS, &carrier(21, 80_000));
        assert_eq!(s.line.packet.network, Network::G4With5);
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        reply(&mut s, 1, "", &|id, _| (id == sit::PACKET_STATE).then(|| (0, packet(1, 20, 0, 0))));
        assert_eq!(s.line.packet.network, Network::G4With5);
        event(&mut s, sit::CARRIERS, &carrier(14, 20_000));
        assert_eq!(s.line.packet.network, Network::G4);
        // 5G alone, and off the network.
        event(&mut s, sit::CARRIERS, &carrier(21, 100_000));
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        reply(&mut s, 1, "", &|id, _| (id == sit::PACKET_STATE).then(|| (0, packet(1, 21, 0, 0))));
        assert_eq!(s.line.packet, Place { reach: Reach::Home, network: Network::G5, tech: "NR" });
        assert_eq!(s.nr_width, 0);
        event(&mut s, sit::NETWORK_CHANGED, &[]);
        reply(&mut s, 2, "", &|id, _| (id == sit::PACKET_STATE).then(|| (0, packet(2, 14, 1, 1))));
        assert_eq!(s.line.packet, Place { reach: Reach::Searching, network: Network::G4, tech: "LTE" });
    }

    #[test]
    fn the_next_access_point_when_one_is_refused() {
        let mut s = Stack::new(0, ALL);
        let v6 = |id: u8| { let mut c = connection(id, 0); c[4] = 2; c[5..9].fill(0); c[9] = 0x20; c[24] = 1; c[0x1a..0x1e].fill(0); c[0x1e] = 0x20; c[0x2d] = 0x53; c };
        let asked = std::cell::RefCell::new(vec![]);
        let special = |id: u16, a: &[u8]| (id == sit::DATA_START && a[0] == INTERNET).then(|| {
            let name = String::from_utf8_lossy(&a[4..].split(|b| *b == 0).next().unwrap()).into_owned();
            let good = name.starts_with("ebouyg");
            asked.borrow_mut().push((name, a[0xda - 12]));
            (0, if good { v6(1) } else { connection(1, 133) })
        });
        for second in 0..3 { s.tick(Duration::from_secs(second)); reply(&mut s, 1, "208200000000001", &special); }
        assert_eq!(*asked.borrow(), [("mmsbouygtel.com".to_string(), 2), ("ebouygtel.com".to_string(), 2)]);
        let c = s.line.connection.unwrap();
        assert_eq!((c.address, c.address6.map(|a| a.segments()[7]), c.dns.len(), c.dns[0].is_ipv6()), (None, Some(1), 1, true));
    }

    #[test]
    fn a_pin_goes_once() {
        let mut s = Stack::new(0, ALL);
        let mut locked = sim(2);
        locked[3 + 59] = 3;
        let mut wrong = locked.clone();
        wrong[3 + 59] = 2;
        reply(&mut s, 0, "", &|id, _| (id == sit::SIM_STATUS).then(|| (0, locked.clone())));
        assert_eq!((s.line.sim, s.line.pin_tries), (Sim::Pin, Some(3)));
        s.tell(Ask::Pin("1234".into()));
        let sent = reply(&mut s, 0, "", &|id, _| match id { sit::SIM_PIN => Some((3, vec![])), sit::SIM_STATUS => Some((0, wrong.clone())), _ => None });
        assert_eq!((&sent[0].1[..9], sent[0].1.len()), (&b"\x041234\0\0\0\0"[..], 26));
        assert!(s.heard.pop() == Some(Heard::Pin(Sent::Refused)) && s.line.pin_tries == Some(2));
        for second in 0..200 { s.tick(Duration::from_secs(second)); assert!(!run(&mut s, 0, "").contains(&sit::SIM_PIN)) }
        // Without an answer neither.
        s.tell(Ask::Pin("1234".into()));
        while s.next().is_some() {}
        s.tick(Duration::from_secs(300));
        assert!(s.heard.pop() == Some(Heard::Pin(Sent::Unknown)) && !run(&mut s, 0, "").contains(&sit::SIM_PIN));
        assert!(!s.log.join(" ").contains("1234"), "never in the log");
    }

    #[test]
    fn a_radio_that_is_on_is_left_alone() {
        let mut s = Stack::new(0, ALL);
        let asks = std::cell::Cell::new(0);
        for second in 0..60 {
            s.tick(Duration::from_secs(second));
            reply(&mut s, 1, "", &|id, _| match id {
                sit::POWER => { asks.set(asks.get() + 1); Some((2, vec![])) }
                sit::POWER_STATE => Some((0, vec![if asks.get() > 0 { 2 } else { 1 }, 0, 0, 0])),
                sit::SIM_STATUS => Some((0, vec![0, 0, 0])),
                _ => None,
            });
        }
        assert_eq!((asks.get(), s.line.radio), (1, Some(true)));
    }

    #[test]
    fn the_radio_is_not_asked_over_and_over() {
        // Already on, from an earlier run, with its connection.
        let mut s = Stack::new(0, ALL);
        let left = [&[1][..], &connection(1, 0)].concat();
        let sent = reply(&mut s, 1, FRANCE, &|id, _| match id { sit::POWER_STATE => Some((0, vec![2, 0, 0, 0])), sit::DATA_LIST => Some((0, left.clone())), _ => None });
        assert!(!sent.iter().any(|(id, a)| *id == sit::POWER || *id == sit::DATA_START && a[0] == INTERNET) && s.line.connection.is_some());
        // Refused: again only after a while.
        let mut s = Stack::new(0, ALL);
        let mut asked = 0;
        for second in 0..60 {
            s.tick(Duration::from_secs(second));
            asked += reply(&mut s, 1, "", &|id, _| match id { sit::POWER => Some((2, vec![])), sit::SIM_STATUS => Some((0, vec![0, 0, 0])), _ => None }).iter().filter(|(id, _)| *id == sit::POWER).count();
        }
        assert_eq!(asked, 6);
    }

    #[test]
    fn events_are_followed() {
        let mut s = Stack::new(0, ALL);
        run(&mut s, 2, FRANCE);
        assert_eq!((s.line.packet.reach, s.line.connection.is_some()), (Reach::Searching, false));
        for _ in 0..5 { event(&mut s, sit::NETWORK_CHANGED, &[]) }
        assert_eq!(run(&mut s, 1, "")[..4], [sit::PACKET_STATE, sit::VOICE_STATE, sit::OPERATOR, sit::DATA_START]);
        // The calls' one goes on.
        event(&mut s, sit::DATA_CHANGED, &[&[1][..], &connection(2, 0)].concat());
        assert!(s.line.connection.is_none());
        assert_eq!(run(&mut s, 1, ""), [sit::PACKET_STATE], "not at once");
        s.tick(Duration::from_secs(6));
        assert_eq!((run(&mut s, 1, ""), s.line.connection.is_some()), (vec![sit::DATA_START], true));
        event(&mut s, sit::DATA_CHANGED, &[&[1][..], &connection(1, 0)].concat());
        assert_eq!((run(&mut s, 1, ""), s.line.ims, s.line.connection.is_some()), (vec![sit::IMS_LEAVE], Ims::Failed, true));
        event(&mut s, sit::POWER_CHANGED, &[1, 0, 0, 0]);
        assert_eq!((s.line.radio, s.line.packet, s.line.connection.is_some(), s.line.operator.as_str(), s.line.ims), (Some(false), Place::default(), false, "", Ims::Off));
    }

    #[test]
    fn no_data_abroad_unless_allowed() {
        let internet = |sent: Vec<(u16, Vec<u8>)>| sent.iter().any(|(id, a)| *id == sit::DATA_START && a[0] == INTERNET);
        let mut s = Stack::new(0, ALL);
        assert!(!internet(reply(&mut s, 5, FRANCE, &|_, _| None)));
        s.want(Wanted { data_abroad: true, ..ALL });
        assert!(internet(reply(&mut s, 5, "", &|_, _| None)));
        s.want(ALL);
        assert_eq!((s.line.connection.is_some(), run(&mut s, 5, "")), (false, vec![sit::DATA_ALLOWED, sit::DATA_END]));
    }

    #[test]
    fn aeroplane_mode() {
        let mut s = Stack::new(0, Wanted { radio: false, ..ALL });
        assert!(!run(&mut s, 1, FRANCE).contains(&sit::POWER));
        s.want(ALL);
        assert_eq!(run(&mut s, 1, "")[0], sit::POWER);
        s.want(Wanted { radio: false, ..ALL });
        assert_eq!(reply(&mut s, 0, "", &|_, _| None), [(sit::POWER, vec![1, 0, 0, 0, 0, 0])]);
        s.want(ALL);
        assert_eq!(reply(&mut s, 0, "", &|_, _| None)[0], (sit::POWER, vec![2, 0, 0, 0, 0, 0]));
        // Left on by an earlier run.
        let mut s = Stack::new(0, Wanted { radio: false, ..ALL });
        let sent = reply(&mut s, 0, FRANCE, &|id, _| (id == sit::POWER_STATE).then(|| (0, vec![2, 0, 0, 0])));
        assert!(sent.contains(&(sit::POWER, vec![1, 0, 0, 0, 0, 0])) && s.line.radio == Some(false));
    }

    #[test]
    fn a_missing_or_locked_sim_still_gets_the_radio() {
        for (data, state) in [(vec![0, 0, 0], Sim::Absent), (sim(2), Sim::Pin), (sim(3), Sim::Puk), (sim(4), Sim::NetworkLocked)] {
            let mut s = Stack::new(0, ALL);
            let sent = ids(reply(&mut s, 0, "", &|id, _| (id == sit::SIM_STATUS).then(|| (0, data.clone()))));
            assert_eq!((s.line.sim, sent[2]), (state, sit::POWER));
        }
        // One that never gets ready doesn't hold it for long.
        let starting = |id: u16, _: &[u8]| (id == sit::SIM_STATUS).then(|| (0, sim(1)));
        let mut s = Stack::new(0, ALL);
        assert_eq!(ids(reply(&mut s, 0, "", &starting)), [sit::POWER_STATE, sit::SIM_STATUS]);
        s.tick(Duration::from_secs(1));
        assert!(s.next().is_none());
        s.tick(Duration::from_secs(4));
        assert_eq!(s.next().unwrap().1, sit::POWER);
    }

    #[test]
    fn a_call_doesnt_wait_for_a_connection() {
        let mut s = on();
        event(&mut s, sit::DATA_CHANGED, &[&[1][..], &connection(2, 0)].concat());
        reply(&mut s, 1, "", &|_, _| None);
        s.tick(Duration::from_secs(6));
        assert_eq!(s.next().unwrap().1, sit::DATA_START);
        s.tell(Ask::Dial("+12025550123".into()));
        let sent = reply(&mut s, 1, "", &|_, _| None);
        assert_eq!((sent[0].0, sent[1].0, &sent[1].1[5..17]), (sit::CALLS, sit::IMS_DIAL, &b"+12025550123"[..]));
        assert!(s.heard.drain(..).eq([Heard::Dialed(Sent::Yes)]));
        event(&mut s, sit::IMS_CALL, &[1, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(s.heard.drain(..).eq([Heard::Call { id: 9, state: CallState::Active }]));
        for ask in [Ask::Tone(9, '1'), Ask::Tone(9, '1'), Ask::HangUp(9)] { s.tell(ask) }
        assert_eq!(reply(&mut s, 1, "", &|_, _| None), [(sit::IMS_HANG_UP, vec![9, 1, 0]), (sit::IMS_TONE, vec![9, 0, b'1']), (sit::IMS_TONE, vec![9, 0, b'1'])]);
        // The modem has a call already; it refuses; it says nothing.
        for (id, answer, how) in [(sit::CALLS, Some((0, vec![1, 0, 0, 0])), Sent::Refused), (sit::IMS_DIAL, Some((2, vec![])), Sent::Refused)] {
            s.tell(Ask::Dial("+12025550123".into()));
            reply(&mut s, 1, "", &|i, _| if i == id { answer.clone() } else { None });
            assert!(s.heard.drain(..).eq([Heard::Dialed(how)]));
        }
        s.tell(Ask::Dial("+12025550123".into()));
        let (token, id, _) = s.next().unwrap();
        s.take(Message::Answer { id, token, error: 0, data: vec![0; 4] });
        s.next();
        s.tick(Duration::from_secs(17));
        assert!(s.heard.drain(..).eq([Heard::Dialed(Sent::Unknown)]));
        s.tell(Ask::Reset);
        let powers: Vec<u8> = reply(&mut s, 1, "", &|_, _| None).into_iter().filter(|(id, _)| *id == sit::POWER).map(|(_, a)| a[0]).collect();
        assert_eq!(powers, [1, 2]);
    }

    #[test]
    fn messages() {
        let mut s = on();
        s.tell(Ask::Text(vec![1, 2, 3]));
        let sent = reply(&mut s, 1, "", &|_, _| None);
        assert_eq!((sent[1].0, sent[1].1.len(), &sent[1].1[12..17]), (sit::IMS_TEXT, 260, &[7, 3, 1, 2, 3][..]));
        s.tell(Ask::Text(vec![1]));
        reply(&mut s, 1, "", &|id, _| (id == sit::IMS_TEXT).then(|| (0, { let mut d = vec![0; 253]; d[249] = 1; d })));
        s.tell(Ask::Text(vec![1]));
        reply(&mut s, 1, "", &|id, _| (id == sit::TEXT_CENTRE).then(|| (0, vec![])));
        assert!(s.heard.drain(..).eq([Sent::Yes, Sent::Refused, Sent::Refused].map(Heard::TextSent)));
        // The centre's number in front goes; the ticket remembers the way.
        event(&mut s, sit::IMS_TEXT_IN, &[5, 4, 1, 0x91, 8, 9]);
        event(&mut s, sit::TEXT_IN, &[6, 2, 0, 8]);
        event(&mut s, sit::TEXT_REPORT, &[7, 2, 0, 8]);
        event(&mut s, sit::TEXT_IN, &[6, 9, 0, 8]);
        assert!(s.heard.drain(..).eq([(261, Some(vec![8, 9])), (6, Some(vec![8])), (7, None)].map(|(ticket, pdu)| Heard::Text { ticket, pdu })));
        assert!(s.next().is_none(), "only the service says that it was stored");
        s.tell(Ask::Stored(261));
        s.tell(Ask::Stored(6));
        assert_eq!(reply(&mut s, 1, "", &|_, _| None), [(sit::IMS_TEXT_STORED, vec![1, 0, 0, 0, 5, 0, 0, 0, 0]), (sit::TEXT_STORED, vec![1, 0, 0, 0, 6, 0, 0, 0, 0])]);
    }

    #[test]
    fn the_sim_says_where_the_calls_server_is() {
        // The connection's answer doesn't.
        let silent = |id: u16, asked: &[u8], record: &[u8]| match id {
            sit::DATA_START => Some((0, { let mut c = connection(asked[0], 0); c[0x42] = 0; c })),
            sit::SIM_FILE if asked[0] == 0xc0 => Some((0, vec![0x90, 0, 9, 0, 0x62, 7, 0x82, 5, 0x42, 0x21, 0, 80, 2])),
            sit::SIM_FILE => Some((0, [&[0x90, 0, record.len() as u8, 0], record].concat())),
            _ => None,
        };
        let address = [&[0x80, 17, 2, 0x20, 1][..], &[0; 14]].concat();
        let mut s = Stack::new(0, ALL);
        let sent = ids(reply(&mut s, 1, FRANCE, &|id, a| silent(id, a, &address)));
        assert_eq!(sent[sent.len() - 6..], [sit::SIM_FILE, sit::SIM_FILE, sit::SIM_FILE, sit::IMS_MENU, sit::IMS_MENU, sit::IMS_JOIN]);
        let mut s = Stack::new(0, ALL);
        reply(&mut s, 1, FRANCE, &|id, a| silent(id, a, b"\x80\x0e\x00pcscf.example"));
        assert!(s.heard.drain(..).eq([Heard::Resolve("pcscf.example".into())]));
        s.tell(Ask::Resolved(vec!["2001:db8::1".parse().unwrap()]));
        assert_eq!(run(&mut s, 1, "").last(), Some(&sit::IMS_JOIN));
        // Nothing is known: it's let go, and tried again later.
        let mut s = Stack::new(0, ALL);
        reply(&mut s, 1, FRANCE, &|id, a| silent(id, a, &[0xff; 20]));
        assert_eq!((s.line.ims, s.ims.state), (Ims::Failed, State::Again(Duration::from_secs(5))));
    }

    #[test]
    fn what_goes_wrong() {
        let mut s = Stack::new(0, ALL);
        for second in 1..400 {
            s.next();
            s.tick(Duration::from_secs(second));
        }
        // Too late, or another's.
        s.take(Message::Answer { id: sit::SIM_STATUS, token: 1, error: 0, data: sim(5) });
        assert_eq!(s.line.sim, Sim::Unknown);
        for junk in [vec![], vec![1], vec![1, 0, 9], vec![1, 0, 1, 2], vec![255; 9], vec![1; 140], vec![2; 300]] {
            let mut s = on();
            for (id, state) in (0..=0x0fff).flat_map(|id| [State::Off, State::Starting, State::On].map(|s| (id, s))) {
                (s.internet.state, s.ims.state, s.dial, s.text) = (state, state, Some("1".into()), Some(vec![1]));
                event(&mut s, id, &junk);
                s.sent = vec![Pending { id, asked: vec![2, 0], token: 1, until: Duration::MAX }];
                s.take(Message::Answer { id, token: 1, error: 0, data: junk.clone() });
                s.todo.clear();
                s.log.clear();
            }
        }
        // A refused connection is tried again later and later.
        let mut s = Stack::new(0, ALL);
        reply(&mut s, 1, FRANCE, &|id, a| (id == sit::DATA_START).then(|| (0, connection(a[0], 33))));
        assert_eq!(s.internet, Link { state: State::Again(Duration::from_secs(5)), failures: 1 });
        s.tick(Duration::from_secs(5));
        reply(&mut s, 1, "", &|id, a| (id == sit::DATA_START).then(|| (0, connection(a[0], 33))));
        assert_eq!(s.internet, Link { state: State::Again(Duration::from_secs(15)), failures: 2 });
        // No answer: it may still start, so it's ended.
        let mut s = on();
        s.start(INTERNET, &Apn { name: "a", ip: 1, ip_abroad: 1, auth: 0, user: "", password: "" }, false);
        s.next();
        s.tick(Duration::from_secs(46));
        assert_eq!(s.next().map(|(_, id, a)| (id, a)), Some((sit::DATA_END, vec![1, 0])));
    }

    #[test]
    fn networks() {
        let of = |rat| { let p = place(1, rat); (p.network.name(), p.tech) };
        assert_eq!([2, 11, 20, 21, 99].map(of), [("2G", "EDGE"), ("3G", "HSPA"), ("4G", "LTE-CA"), ("5G SA", "NR"), ("unknown", "")]);
        assert_eq!((place(9, 14).reach, way(Network::G5), way(Network::G4)), (Reach::Unknown, CallWay::Unknown, CallWay::VoLte), "nothing is guessed");
    }

    #[test]
    fn requests_have_the_modems_layout() {
        let apn = Apn { name: "net", ip: 3, ip_abroad: 1, auth: 1, user: "u", password: "p" };
        let attach = attach_request(&apn);
        assert_eq!((attach.len(), &attach[..8], attach[0xd9 - 12], attach[0xda - 12], attach[0xf8 - 12]), (239, &[1, 14, 0, 0, b'n', b'e', b't', 0][..], 1, 3, 1));
        let data = data_request(INTERNET, &apn, true, 14);
        assert_eq!((data.len(), data[3], data[0x75 - 12], data[0xa7 - 12], data[0xda - 12], data[0xdb - 12], data[0xf1 - 12], data[0x105 - 12]), (971, 0, b'u', b'p', 1, 0, 1, 1));
        let calls = data_request(ims::CONNECTION, &apn, false, 14);
        assert_eq!((calls[0], calls[3], calls[0xda - 12], calls[0xdb - 12], calls[0xf1 - 12]), (2, 1, 3, 3, 0x40));
        assert_eq!(profile_request(&apn).len(), 234);
    }

    #[test]
    fn signals() {
        let of = |kinds: u8, dbm: u32| { let mut d = vec![0; 198]; d[0] = kinds; d[0x42..0x46].copy_from_slice(&dbm.to_le_bytes()); signal(&d) };
        assert_eq!([of(4, 140), of(4, 92), of(4, 44), of(4, 0x7fffffff), of(1, 92), signal(&[4, 0])], [0, 50, 100, 0, 0, 0]);
    }
}
