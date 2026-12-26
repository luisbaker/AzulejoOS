// SPDX-License-Identifier: MIT
//! What a kind of modem does for the service. A driver opens nothing and
//! waits for nothing: it is given what its channels say and says what to
//! write to them, so that its order can be tested without a phone.

use std::{net::{IpAddr, Ipv4Addr, Ipv6Addr}, sync::{atomic::AtomicBool, Arc}, time::Duration};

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
    pub fn settled(self) -> bool { !matches!(self, Sim::Unknown | Sim::Starting | Sim::Ready) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Reach { #[default] Nothing, Home, Searching, Denied, Abroad, Unknown }

impl Reach {
    pub fn name(self) -> &'static str {
        match self {
            Reach::Nothing => "not-registered", Reach::Home => "home", Reach::Searching => "searching",
            Reach::Denied => "denied", Reach::Abroad => "roaming", Reach::Unknown => "unknown",
        }
    }
    pub fn on_network(self) -> bool { matches!(self, Reach::Home | Reach::Abroad) }
}

/// The kind of network. 5G added to 4G isn't one that a SIM registers on, but
/// it's told apart from plain 4G and from 5G alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Network { #[default] Nothing, G2, G3, G4, G4With5, G5, Unknown }

impl Network {
    pub fn name(self) -> &'static str {
        match self {
            Network::Nothing => "", Network::G2 => "2G", Network::G3 => "3G", Network::G4 => "4G",
            Network::G4With5 => "5G NSA", Network::G5 => "5G SA", Network::Unknown => "unknown",
        }
    }
}

/// How a call goes now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CallWay {
    #[default] Nothing,
    /// By a 2G or 3G network itself.
    Circuit,
    VoLte,
    VoNr,
    /// The phone goes to an older network for it.
    Older,
    /// Calls work, but the modem doesn't say how.
    Unknown,
}

impl CallWay {
    pub fn name(self) -> &'static str {
        match self {
            CallWay::Nothing => "none", CallWay::Circuit => "cs", CallWay::VoLte => "volte", CallWay::VoNr => "vonr",
            CallWay::Older => "fallback", CallWay::Unknown => "unknown",
        }
    }
}

/// Where a SIM is, and the network's exact technology ("LTE-CA").
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place { pub reach: Reach, pub network: Network, pub tech: &'static str }

/// The internet connection. Its addresses never go to a log, so it has no
/// `Debug`.
#[derive(Clone, PartialEq)]
pub struct Connection {
    /// The network devices that may carry it, the likeliest first.
    pub devices: Vec<String>,
    /// One of them, or both.
    pub address: Option<Ipv4Addr>,
    pub address6: Option<Ipv6Addr>,
    pub dns: Vec<IpAddr>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Ims { #[default] Off, Trying, On, Failed }

/// One SIM, as its driver knows it now.
#[derive(Clone, Default, PartialEq)]
pub struct Line {
    pub sim: Sim,
    /// How many wrong PINs the SIM still takes, when it wants one.
    pub pin_tries: Option<u8>,
    pub radio: Option<bool>,
    pub packet: Place,
    pub voice: Place,
    pub plmn: String,
    pub operator: String,
    /// 0 to 100.
    pub signal: u8,
    pub connection: Option<Connection>,
    /// An access point is known for its network.
    pub access: bool,
    pub ims: Ims,
    pub calls: CallWay,
    pub texts: bool,
}

impl Line {
    /// The better of its two places.
    pub fn place(&self) -> Place { if !self.packet.reach.on_network() && self.voice.reach.on_network() { self.voice } else { self.packet } }
}

/// What the owner allows this SIM.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted { pub radio: bool, pub data: bool, pub data_abroad: bool }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CallState { Active, Held, Dialing, RingingOut, RingingIn, Waiting, Ended { normally: bool } }

/// What the service asks of a SIM. No `Debug`: it has numbers and texts.
#[derive(Clone, PartialEq)]
pub enum Ask {
    Dial(String),
    /// The SIM's PIN, as the owner typed it: once, never again by itself.
    Pin(String),
    Answer,
    HangUp(u8),
    Tone(u8, char),
    /// One part of a message, as the network carries it.
    Text(Vec<u8>),
    /// The received text of this ticket is safe on the disk.
    Stored(u16),
    /// The answer to `Heard::Resolve`.
    Resolved(Vec<Ipv6Addr>),
    /// Ends whatever goes on, by turning the radio off and on.
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sent { Yes, Refused, Unknown }

/// What a SIM's side of the modem says. No `Debug`, as above.
#[derive(Clone, PartialEq)]
pub enum Heard {
    Ring { id: u8, number: String },
    Call { id: u8, state: CallState },
    /// Taken or not; a call that was taken then has its states.
    Dialed(Sent),
    AnswerFailed,
    /// A received message; it wants `Ask::Stored` with the ticket. Without
    /// `pdu` there's nothing to keep.
    Text { ticket: u16, pdu: Option<Vec<u8>> },
    TextSent(Sent),
    Pin(Sent),
    /// A name of the network that only the phone can look up.
    Resolve(String),
}

pub trait Modem {
    fn sims(&self) -> usize;
    fn line(&self, sim: usize) -> &Line;
    /// Whether this one is the chip inside the phone, for eSIM.
    fn built_in(&self, _sim: usize) -> bool { false }
    /// The next message for a channel; one write each.
    fn next(&mut self, channel: usize) -> Option<Vec<u8>>;
    /// One message from a channel.
    fn take(&mut self, channel: usize, raw: &[u8]);
    /// Time since the start, about once a second and after every message.
    fn tick(&mut self, now: Duration);
    fn want(&mut self, sim: usize, wanted: Wanted);
    /// Which SIM the internet goes through; said once it's known, and when
    /// it changes.
    fn data_sim(&mut self, sim: usize);
    fn ask(&mut self, sim: usize, ask: Ask);
    fn heard(&mut self) -> Vec<(usize, Heard)>;
    /// Codes for the log, nothing about the owner.
    fn log(&mut self) -> Vec<String>;
    /// A message's kind and length, for the trace: never its content.
    fn describe(&self, raw: &[u8]) -> String;
}

/// What a driver is told when it starts.
pub struct Start {
    pub channels: usize,
    /// Year from 2000, month, day, hour, minute, second, as on the clock.
    pub clock: [u8; 6],
    /// Differs between runs, so that a late answer to an earlier one is known.
    pub seed: u32,
    pub radio: bool,
    /// Whether the modem got the files that it asks for.
    pub files_given: Arc<AtomicBool>,
}

/// A kind of modem, and how to know it.
pub struct Kind {
    pub name: &'static str,
    pub channels: &'static [&'static str],
    /// The device, request and answer that say that the modem is up.
    pub up: (&'static str, u32, i32),
    /// Where it asks for files as it starts, and what to say to it: the
    /// messages, and whether they are a whole file.
    pub files: Option<(&'static str, fn(&[u8]) -> (Vec<Vec<u8>>, bool))>,
    pub start: fn(Start) -> Box<dyn Modem>,
}

/// Every modem that this service knows; a new one gets a line here.
pub const KINDS: &[Kind] = &[crate::shannon::KIND];

pub fn choose(kinds: &[Kind], there: impl Fn(&str) -> bool) -> Option<&Kind> {
    kinds.iter().find(|k| k.channels.first().is_some_and(|c| there(c)))
}
