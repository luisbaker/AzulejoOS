// SPDX-License-Identifier: MIT
//! What every modem has in common: what the owner chose, which SIM carries
//! the internet, the calls, the messages, and the questions that the rest of
//! the system asks.

use std::{collections::VecDeque, fs, hash::{DefaultHasher, Hash, Hasher}, io, net::Ipv6Addr, path::PathBuf, time::Duration};

use serde_json::{json, Value};

use crate::{modem::{Ask, CallState, CallWay, Connection, Heard, Ims, Line, Modem, Network, Sent, Sim, Wanted}, sms, store::{self, Store}};

/// Said in the status; the second list is for a phone without a SIM.
const EMERGENCY: [&str; 2] = ["112", "911"];
const EMERGENCY_NO_SIM: [&str; 6] = ["000", "08", "110", "118", "119", "999"];
/// And those of single countries, which are refused just the same.
const EMERGENCY_LOCAL: [&str; 27] = ["15", "17", "18", "061", "062", "091", "092", "100", "101", "102", "103", "108", "111", "113", "114", "115", "116", "117", "122", "190", "191", "192", "193", "194", "196", "197", "995"];
/// How long the modem may take to end a call.
const END_WAIT: Duration = Duration::from_secs(12);
/// How long a SIM may take to be read before the other one has the internet.
const SIM_WAIT: Duration = Duration::from_secs(10);
const ENDED_CALLS: usize = 50;

fn emergency(typed: &str) -> bool {
    let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
    EMERGENCY.iter().chain(&EMERGENCY_NO_SIM).chain(&EMERGENCY_LOCAL).any(|n| *n == digits)
}

struct Call {
    id: String,
    sim: usize,
    number: String,
    incoming: bool,
    state: CallState,
    /// The modem's own number for it, once it has one.
    modem: Option<u8>,
    since: u64,
    answering: bool,
    ending: bool,
    failed: bool,
    /// The question that waits for it to be taken.
    ticket: Option<u64>,
    /// When it must have ended.
    until: Option<Duration>,
}

impl Call {
    fn live(&self) -> bool { !matches!(self.state, CallState::Ended { .. }) }
    fn end(&mut self, normally: bool) {
        (self.state, self.failed, self.until, self.since) = (CallState::Ended { normally }, !normally, None, store::now());
    }
    fn state_name(&self) -> &'static str {
        match self.state {
            CallState::Active => "active", CallState::Held => "held", CallState::Dialing => "dialing", CallState::RingingOut => "ringing-out",
            CallState::RingingIn => "ringing-in", CallState::Waiting => "waiting", CallState::Ended { .. } => "terminated",
        }
    }
    fn say(&self, whole: bool) -> Value {
        let direction = if self.incoming { "incoming" } else { "outgoing" };
        if !whole { return json!({ "state": self.state_name(), "direction": direction }) }
        json!({
            "id": self.id, "number": self.number, "direction": direction, "state": self.state_name(), "sim": self.sim, "since": self.since,
            "reason": if self.live() { "" } else if self.failed { "error" } else { "terminated" }, "multiparty": false, "answering": self.answering,
        })
    }
}

/// A message on its way, one part after another.
struct Send { ticket: u64, key: String, sim: usize, digest: u64, parts: VecDeque<Vec<u8>>, completed: usize, waiting: bool }

/// A question may be answered at once, or when the modem has done it.
pub enum Answer { Now(Value), Later(u64), Subscribed }

fn no(error: &str) -> Value { json!({ "ok": false, "error": error }) }
fn yes(result: Value) -> Value { json!({ "ok": true, "result": result }) }

pub struct Service {
    modem: Box<dyn Modem>,
    wanted: Wanted,
    /// The owner's choices, and the SIM that the internet goes through.
    chosen: Sims,
    data_sim: Option<usize>,
    saved: PathBuf,
    store: Store,
    calls: Vec<Call>,
    sends: VecDeque<Send>,
    /// The questions that wait for a SIM to take its PIN.
    pins: Vec<(usize, u64)>,
    last: u64,
    now: Duration,
    /// Answers that were promised.
    pub replies: Vec<(u64, Value)>,
    /// Names to look up, for `resolved`.
    pub names: Vec<(usize, String)>,
    pub log: Vec<String>,
}

/// Which SIM does what. `None`: the phone chooses.
#[derive(Clone, Default)]
struct Sims { data: Option<usize>, calls: Option<usize>, off: Vec<usize> }

/// What the owner chose; mobile data abroad is off unless it says so.
fn choices(path: &PathBuf) -> (Wanted, Sims) {
    let saved: Value = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let is = |key: &str, or: bool| saved[key].as_bool().unwrap_or(or);
    let sim = |v: &Value| v.as_u64().map(|n| n as usize);
    (Wanted { radio: is("radio", true), data: is("data", true), data_abroad: is("data_abroad", false) },
        Sims { data: sim(&saved["data_sim"]), calls: sim(&saved["call_sim"]), off: saved["sims_off"].as_array().into_iter().flatten().filter_map(sim).collect() })
}

impl Service {
    /// `start` makes the modem, told whether the radio may go on.
    pub fn new(saved: PathBuf, texts: PathBuf, start: impl FnOnce(bool) -> Box<dyn Modem>) -> io::Result<Service> {
        let (wanted, chosen) = choices(&saved);
        Ok(Service {
            modem: start(wanted.radio), wanted, chosen, data_sim: None, saved, store: Store::open(texts)?, calls: vec![], sends: VecDeque::new(), pins: vec![],
            last: store::now() * 1000, now: Duration::ZERO, replies: vec![], names: vec![], log: vec![],
        })
    }

    pub fn next(&mut self, channel: usize) -> Option<Vec<u8>> { self.modem.next(channel) }
    pub fn take(&mut self, channel: usize, raw: &[u8]) { self.modem.take(channel, raw) }
    pub fn describe(&self, raw: &[u8]) -> String { self.modem.describe(raw) }
    pub fn connection(&self) -> Option<&Connection> { self.data_sim.and_then(|i| self.modem.line(i).connection.as_ref()) }
    pub fn resolved(&mut self, sim: usize, found: Vec<Ipv6Addr>) { self.modem.ask(sim, Ask::Resolved(found)) }

    fn lines(&self) -> impl DoubleEndedIterator<Item = (usize, &Line)> { (0..self.modem.sims()).map(|i| (i, self.modem.line(i))) }
    fn fresh(&mut self) -> u64 { self.last += 1; self.last }

    /// After every message and about once a second.
    pub fn step(&mut self, now: Duration) {
        self.now = now;
        self.modem.tick(now);
        for (sim, heard) in self.modem.heard() { self.hear(sim, heard) }
        self.share();
        for i in 0..self.calls.len() {
            let (sim, off) = (self.calls[i].sim, self.modem.line(self.calls[i].sim).radio == Some(false));
            let call = &mut self.calls[i];
            if !call.live() { continue }
            if off { call.end(call.ending) }
            else if call.until.is_some_and(|t| now >= t) {
                call.end(false);
                self.modem.ask(sim, Ask::Reset);
            }
        }
        while self.calls.iter().filter(|c| !c.live()).count() > ENDED_CALLS {
            if let Some(at) = self.calls.iter().position(|c| !c.live()) { self.calls.remove(at); }
        }
        if let Some(send) = self.sends.front_mut().filter(|s| !s.waiting) {
            if let Some(part) = send.parts.pop_front() {
                send.waiting = true;
                self.modem.ask(send.sim, Ask::Text(part));
            }
        }
        self.log.extend(self.modem.log());
    }

    /// The internet goes through one SIM: the owner's choice, or the first
    /// that can. It doesn't change by itself while that one is there.
    fn share(&mut self) {
        let can = |i: usize| i < self.modem.sims() && !self.chosen.off.contains(&i) && self.modem.line(i).sim == Sim::Ready && self.modem.line(i).access;
        let known = self.now >= SIM_WAIT || self.lines().all(|(i, l)| can(i) || l.sim.settled() || self.chosen.off.contains(&i));
        let choice = self.chosen.data.filter(|i| can(*i)).or(self.data_sim.filter(|i| self.chosen.data.is_none() && can(*i)))
            .or_else(|| (0..self.modem.sims()).find(|i| can(*i)).filter(|_| known)).or(self.data_sim.filter(|i| !self.chosen.off.contains(i)));
        if choice != self.data_sim {
            self.data_sim = choice;
            if let Some(sim) = choice { self.modem.data_sim(sim) }
        }
        for i in 0..self.modem.sims() {
            self.modem.want(i, Wanted { radio: self.wanted.radio && !self.chosen.off.contains(&i), data: self.wanted.data && self.data_sim == Some(i), ..self.wanted });
        }
    }

    fn hear(&mut self, sim: usize, heard: Heard) {
        match heard {
            Heard::Ring { id, number } => match self.calls.iter_mut().find(|c| c.live() && c.sim == sim && c.modem == Some(id)) {
                Some(call) => call.number = number,
                None => self.incoming(sim, id, number, CallState::RingingIn),
            },
            Heard::Call { id, state } => {
                let mut at = self.calls.iter().position(|c| c.live() && c.sim == sim && c.modem == Some(id));
                let arriving = matches!(state, CallState::RingingIn | CallState::Waiting);
                if at.is_none() && arriving { return self.incoming(sim, id, String::new(), state) }
                if at.is_none() { at = self.calls.iter().position(|c| c.live() && c.sim == sim && !c.incoming && c.modem.is_none()) }
                let Some(call) = at.map(|i| &mut self.calls[i]) else { return };
                if call.modem.is_none() && call.ending && !matches!(state, CallState::Ended { .. }) { self.modem.ask(sim, Ask::HangUp(id)) }
                call.modem = Some(id);
                if let CallState::Ended { normally } = state { return call.end(normally || call.ending) }
                if state == CallState::Active { call.answering = false }
                if call.state != state { (call.state, call.since) = (state, store::now()) }
                if !call.ending { call.until = None }
            }
            Heard::Dialed(how) => {
                let Some(call) = self.calls.iter_mut().find(|c| c.sim == sim && c.ticket.is_some()) else { return };
                let Some(ticket) = call.ticket.take() else { return };
                let answer = match how {
                    Sent::Yes => yes(json!({ "call": call.id, "number": call.number })),
                    Sent::Refused => {
                        call.end(false);
                        no("The carrier rejected the call")
                    }
                    Sent::Unknown => {
                        if call.modem.is_none() { call.until = Some(self.now + END_WAIT) }
                        no("Call setup is uncertain; checking the modem")
                    }
                };
                self.replies.push((ticket, answer));
            }
            Heard::AnswerFailed => for call in self.calls.iter_mut().filter(|c| c.sim == sim) { call.answering = false },
            Heard::Text { ticket, pdu } => {
                match pdu.map_or(Ok(()), |pdu| self.store.keep(sim, &pdu)) {
                    Ok(()) => self.modem.ask(sim, Ask::Stored(ticket)),
                    // The network keeps it and sends it again.
                    Err(e) => self.log.push(format!("a message couldn't be kept: {}", e.kind())),
                }
            }
            Heard::TextSent(how) => self.text_sent(sim, how),
            Heard::Pin(how) => {
                let Some(at) = self.pins.iter().position(|p| p.0 == sim) else { return };
                self.replies.push((self.pins.remove(at).1, match how {
                    Sent::Yes => yes(json!({})),
                    Sent::Refused => no("The SIM did not accept this PIN"),
                    Sent::Unknown => no("The SIM did not answer; check its state before trying again"),
                }));
            }
            Heard::Resolve(name) => self.names.push((sim, name)),
        }
    }

    fn incoming(&mut self, sim: usize, modem: u8, number: String, state: CallState) {
        let id = self.fresh().to_string();
        self.calls.push(Call { id, sim, number, incoming: true, state, modem: Some(modem), since: store::now(), answering: false, ending: false, failed: false, ticket: None, until: None });
    }

    fn text_sent(&mut self, sim: usize, how: Sent) {
        let Some(send) = self.sends.front_mut().filter(|s| s.waiting && s.sim == sim) else { return };
        send.waiting = false;
        send.completed += (how == Sent::Yes) as usize;
        let (state, error) = match how {
            Sent::Yes if !send.parts.is_empty() => ("sending", ""),
            Sent::Yes => ("sent", ""),
            Sent::Refused if send.completed == 0 => ("failed", "The carrier rejected this message"),
            Sent::Refused => ("unknown", "Some message parts were sent; check with the recipient before sending again"),
            Sent::Unknown => ("unknown", "Delivery uncertain; check with the recipient before sending again"),
        };
        let result = json!({ "state": state, "error": error, "completed": send.completed, "digest": send.digest });
        if let Err(e) = self.store.save_sent(&send.key, &result) { self.log.push(format!("a sent message couldn't be noted: {}", e.kind())) }
        if state == "sending" { return }
        self.replies.push((send.ticket, yes(outcome(&result))));
        self.sends.pop_front();
    }

    /// The SIM the owner chose for calls and texts, while it can be used at all.
    fn calls_through(&self) -> Option<usize> {
        self.chosen.calls.filter(|i| *i < self.modem.sims() && !self.chosen.off.contains(i) && self.modem.line(*i).sim != Sim::Absent)
    }

    /// The SIM that counts: the one chosen, one on a network, or else one that's ready.
    fn main(&self) -> usize {
        if let Some(i) = self.calls_through() { return i }
        self.lines().rev().max_by_key(|(i, l)| (!self.chosen.off.contains(i), l.place().reach.on_network(), l.sim == Sim::Ready, !matches!(l.sim, Sim::Absent | Sim::Unknown))).map_or(0, |(i, _)| i)
    }

    /// `whole`: with the numbers, for the socket only.
    pub fn status(&self, whole: bool) -> Value {
        let one = |i: usize, l: &Line| {
            let place = l.place();
            let on = place.reach.on_network();
            json!({
                "present": true, "on": !self.chosen.off.contains(&i), "built_in": self.modem.built_in(i), "stage": "running", "radio": match l.radio { Some(true) => "on", Some(false) => "off", None => "unknown" },
                "sim": { "state": l.sim.name(), "pin_tries": l.pin_tries }, "registration": place.reach.name(), "state": if on { "registered" } else { "searching" },
                "network": place.network.name(), "tech": place.tech, "nsa": on && place.network == Network::G4With5, "signal": if on { l.signal } else { 0 },
                "plmn": l.plmn, "operator_name": l.operator, "operator": if l.operator.is_empty() { &l.plmn } else { &l.operator },
                "data": l.connection.is_some(), "data_available": l.access,
                "voice": l.calls != CallWay::Nothing, "ready": l.calls != CallWay::Nothing, "calls_by": l.calls.name(), "sms": l.texts,
                "ims": match l.ims { Ims::Off => "off", Ims::Trying => "registering", Ims::On => "registered", Ims::Failed => "failed" },
                // Calls have no sound yet.
                "audio": false,
                "emergency_numbers": EMERGENCY.iter().chain(EMERGENCY_NO_SIM.iter().filter(|_| l.sim == Sim::Absent)).collect::<Vec<_>>(),
                "emergency_calls": false,
            })
        };
        let main = (self.modem.sims() > 0).then(|| self.main());
        let modem = main.map_or_else(
            || json!({ "present": false, "on": false, "stage": "unavailable", "state": "unavailable" }),
            |i| one(i, self.modem.line(i)),
        );
        let mut out = json!({
            "modem": modem, "sims": self.lines().map(|(i, l)| one(i, l)).collect::<Vec<_>>(), "main": main,
            "data": { "on": self.wanted.data, "abroad": self.wanted.data_abroad, "sim": self.data_sim, "chosen": self.chosen.data },
            "call_sim": self.chosen.calls,
            "calls": self.calls.iter().map(|c| c.say(whole)).collect::<Vec<_>>(),
        });
        let ids = self.store.ids(store::now());
        if whole {
            out["sms"] = json!({ "received": ids });
            out["audio"] = json!({ "available": false, "running": false, "mute": false, "speaker": false, "speaker_available": false, "error": "Calls have no sound yet" });
        } else { out["sms"] = json!({ "unread": ids.len() }) }
        out
    }

    pub fn ask(&mut self, asked: &Value) -> Answer { self.dispatch(asked).unwrap_or_else(|e| Answer::Now(no(e))) }

    fn dispatch(&mut self, asked: &Value) -> Result<Answer, &'static str> {
        let done = Ok(Answer::Now(yes(json!({}))));
        match asked["action"].as_str().unwrap_or("") {
            "status" => Ok(Answer::Now(yes(self.status(true)))),
            "subscribe" => Ok(Answer::Subscribed),
            action @ ("radio" | "data" | "data_abroad") => {
                let on = asked["on"].as_bool().ok_or("Invalid or unavailable phone request")?;
                if action == "radio" && !on && self.calls.iter().any(Call::live) { return Err("Call in progress") }
                let mut wanted = self.wanted;
                match action { "radio" => wanted.radio = on, "data" => wanted.data = on, _ => wanted.data_abroad = on }
                self.save(wanted, self.chosen.clone())?;
                Ok(Answer::Now(yes(if action == "radio" { json!({ "radio": if on { "on" } else { "off" } }) } else { json!({}) })))
            }
            action @ ("data_sim" | "call_sim") => {
                let sim = match &asked["sim"] { Value::Null => None, n => Some(n.as_u64().filter(|n| (*n as usize) < self.modem.sims()).ok_or("There is no such SIM")? as usize) };
                let mut chosen = self.chosen.clone();
                if action == "data_sim" { chosen.data = sim } else { chosen.calls = sim }
                self.save(self.wanted, chosen)?;
                done
            }
            // One SIM off, or on again: the others stay as they are.
            "sim" => {
                let sim = asked["sim"].as_u64().map(|n| n as usize).filter(|n| *n < self.modem.sims()).ok_or("There is no such SIM")?;
                let on = asked["on"].as_bool().ok_or("Invalid or unavailable phone request")?;
                if !on && self.calls.iter().any(|c| c.live() && c.sim == sim) { return Err("Call in progress") }
                let mut chosen = self.chosen.clone();
                chosen.off.retain(|n| *n != sim);
                if !on { chosen.off.push(sim) }
                self.save(self.wanted, chosen)?;
                done
            }
            // Never kept: it's asked again after each start.
            "sim-pin" => {
                let sim = asked["sim"].as_u64().map(|n| n as usize).filter(|n| *n < self.modem.sims()).ok_or("There is no such SIM")?;
                let pin = asked["pin"].as_str().filter(|p| (4..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit())).ok_or("A PIN has 4 to 8 digits")?;
                let line = self.modem.line(sim);
                if line.sim != Sim::Pin { return Err("This SIM does not want a PIN") }
                if self.pins.iter().any(|p| p.0 == sim) { return Err("The SIM is still checking a PIN") }
                // A wrong one now would lock the SIM until its PUK is typed.
                if line.pin_tries.is_none_or(|n| n < 2) && asked["last"] != true { return Err("Only one try is left") }
                let ticket = self.fresh();
                self.pins.push((sim, ticket));
                self.modem.ask(sim, Ask::Pin(pin.into()));
                Ok(Answer::Later(ticket))
            }
            "dial" => self.dial(asked),
            "accept" => {
                let live = self.calls.iter().filter(|c| c.live()).count();
                let call = self.call(asked)?;
                if !call.live() || call.answering { return done }
                if !matches!(call.state, CallState::RingingIn | CallState::Waiting) { return Err("Call is not ringing") }
                if live != 1 { return Err("Call waiting is not supported yet") }
                call.answering = true;
                let sim = call.sim;
                self.modem.ask(sim, Ask::Answer);
                done
            }
            "hangup" => {
                let until = self.now + END_WAIT;
                let call = self.call(asked)?;
                if !call.live() || call.ending { return done }
                (call.ending, call.until) = (true, Some(until));
                // Without the modem's number, as soon as it has one.
                if let (sim, Some(id)) = (call.sim, call.modem) { self.modem.ask(sim, Ask::HangUp(id)) }
                done
            }
            "delete-call" => {
                let call = self.call(asked)?;
                if call.live() { return Err("Call has not ended") }
                let id = call.id.clone();
                self.calls.retain(|c| c.id != id);
                done
            }
            "dtmf" => {
                let keys = asked["keys"].as_str().unwrap_or("");
                let call = self.call(asked)?;
                let (sim, Some(id), CallState::Active) = (call.sim, call.modem, call.state) else { return Err("Touch tones require an active call") };
                if !(1..=32).contains(&keys.len()) || !keys.bytes().all(|k| k.is_ascii_digit() || b"*#".contains(&k)) { return Err("Invalid touch tones") }
                for key in keys.chars() { self.modem.ask(sim, Ask::Tone(id, key)) }
                done
            }
            "audio" => Err("Calls have no sound yet"),
            "sms-list" => Ok(Answer::Now(yes(json!(self.store.list(store::now()))))),
            "sms-delete" => {
                let id = asked["id"].as_str().ok_or("Invalid or unavailable phone request")?;
                self.store.delete(id, store::now()).map_err(|_| "The message could not be deleted")?;
                done
            }
            "sms-send" => self.send(asked),
            "sms-status" => Ok(Answer::Now(yes(match key(asked).and_then(|k| self.store.sent(&k)) {
                Some(sent) => outcome(&sent),
                None => json!({ "state": "unknown", "error": "Send outcome has not been confirmed" }),
            }))),
            _ => Err("Unsupported phone action"),
        }
    }

    fn save(&mut self, wanted: Wanted, chosen: Sims) -> Result<(), &'static str> {
        let text = json!({ "radio": wanted.radio, "data": wanted.data, "data_abroad": wanted.data_abroad, "data_sim": chosen.data, "call_sim": chosen.calls, "sims_off": chosen.off }).to_string();
        store::replace(&self.saved, text.as_bytes(), 0o600).map_err(|_| "The choice could not be saved")?;
        (self.wanted, self.chosen) = (wanted, chosen);
        self.share();
        Ok(())
    }

    fn call(&mut self, asked: &Value) -> Result<&mut Call, &'static str> {
        let id = asked["id"].as_str().unwrap_or("");
        self.calls.iter_mut().find(|c| c.id == id).ok_or("This call is no longer available")
    }

    /// The SIM asked for or chosen, which another never stands in for as it
    /// may cost more, or the first of the best that can.
    fn sim_for(&self, asked: &Value, can: impl Fn(&Line) -> bool) -> Result<usize, &'static str> {
        let sims = match asked["sim"].as_u64().map(|n| n as usize).or(self.calls_through()) { Some(n) => vec![n], None => [self.main()].into_iter().chain(0..self.modem.sims()).collect() };
        sims.into_iter().find(|i| *i < self.modem.sims() && !self.chosen.off.contains(i) && can(self.modem.line(*i))).ok_or("Cellular service is not registered yet")
    }

    fn dial(&mut self, asked: &Value) -> Result<Answer, &'static str> {
        let typed = asked["number"].as_str().unwrap_or("");
        if emergency(typed) { return Err("Emergency calls are not possible with this phone yet") }
        let number = sms::number(typed).ok_or("Enter a phone number")?;
        // Too close to an emergency number of some country.
        if number.trim_start_matches('+').len() < 4 { return Err("Short numbers can't be called yet") }
        if self.calls.iter().any(Call::live) { return Err("End the current call before placing another") }
        let sim = self.sim_for(asked, |l| l.calls != CallWay::Nothing)?;
        let (id, ticket) = (self.fresh().to_string(), self.fresh());
        self.calls.push(Call { id, sim, number: number.clone(), incoming: false, state: CallState::Dialing, modem: None, since: store::now(), answering: false, ending: false, failed: false, ticket: Some(ticket), until: None });
        self.modem.ask(sim, Ask::Dial(number));
        Ok(Answer::Later(ticket))
    }

    fn send(&mut self, asked: &Value) -> Result<Answer, &'static str> {
        let key = key(asked).ok_or("Invalid send request identifier")?;
        let (typed, text) = (asked["number"].as_str().unwrap_or(""), asked["text"].as_str().unwrap_or(""));
        if emergency(typed) { return Err("Messages to emergency numbers are not possible with this phone yet") }
        let number = sms::number(typed).ok_or("Enter a phone number")?;
        let mut hasher = DefaultHasher::new();
        (&number, text).hash(&mut hasher);
        let digest = hasher.finish();
        // Asked again, it's never sent twice.
        if let Some(before) = self.store.sent(&key) {
            return if before["digest"] == digest { Ok(Answer::Now(yes(outcome(&before)))) } else { Err("Send request identifier was reused") };
        }
        let ticket = self.fresh();
        let parts = sms::submit(&number, text, ticket as u8).ok_or("Enter a message of 1 to 1600 characters")?;
        let sim = self.sim_for(asked, |l| l.texts)?;
        self.store.save_sent(&key, &json!({ "state": "sending", "error": "", "completed": 0, "digest": digest })).map_err(|_| "The message could not be saved")?;
        self.sends.push_back(Send { ticket, key, sim, digest, parts: parts.into(), completed: 0, waiting: false });
        Ok(Answer::Later(ticket))
    }

    /// Before the service stops: a call must not go on by itself. Says
    /// whether one still does.
    pub fn end_calls(&mut self) -> bool {
        let ids: Vec<String> = self.calls.iter().filter(|c| c.live()).map(|c| c.id.clone()).collect();
        for id in &ids { self.ask(&json!({ "action": "hangup", "id": id })); }
        !ids.is_empty()
    }
}

fn key(asked: &Value) -> Option<String> {
    asked["request_id"].as_str().filter(|k| k.len() == 32 && k.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).map(str::to_string)
}

fn outcome(sent: &Value) -> Value { json!({ "state": sent["state"], "error": sent["error"], "completed": sent["completed"] }) }

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use super::*;
    use crate::modem::{choose, Kind, Network, Place, Reach};

    /// A made-up modem that has nothing of a real one: one channel for all of
    /// its SIMs, and messages in plain words.
    #[derive(Default)]
    struct Words { lines: Vec<Line>, out: VecDeque<String>, heard: Vec<(usize, Heard)>, wanted: Vec<Option<Wanted>>, told: Rc<RefCell<Vec<String>>> }

    impl Modem for Words {
        fn sims(&self) -> usize { self.lines.len() }
        fn line(&self, sim: usize) -> &Line { &self.lines[sim] }
        fn next(&mut self, _: usize) -> Option<Vec<u8>> { self.out.pop_front().map(String::into_bytes) }
        fn take(&mut self, _: usize, raw: &[u8]) {
            let text = String::from_utf8_lossy(raw);
            let words: Vec<&str> = text.split(' ').collect();
            let sim: usize = words[0].parse().unwrap();
            let id = || words[2].parse().unwrap();
            let call = |state| Heard::Call { id: words[2].parse().unwrap(), state };
            let line = &mut self.lines[sim];
            let heard = match words[1] {
                "ready" => { (line.sim, line.access, line.radio) = (Sim::Ready, true, Some(true)); return }
                "none" => { line.sim = Sim::Absent; return }
                "off" => { line.radio = Some(false); return }
                "4g" => { line.packet = Place { reach: Reach::Home, network: Network::G4, tech: "LTE" }; return }
                "5g" => { line.packet = Place { reach: Reach::Home, network: Network::G5, tech: "NR" }; return }
                "calls" => {
                    (line.calls, line.texts, line.ims) = (CallWay::VoNr, true, Ims::On);
                    line.packet = Place { reach: Reach::Home, network: Network::G4With5, tech: "LTE" };
                    return;
                }
                "locked" => { (line.sim, line.pin_tries) = (Sim::Pin, Some(id())); return }
                "pin" => Heard::Pin(if words[2] == "good" { Sent::Yes } else { Sent::Refused }),
                "ring" => Heard::Ring { id: id(), number: words[3].into() },
                "ringing" => call(CallState::RingingIn),
                "active" => call(CallState::Active),
                "ended" => call(CallState::Ended { normally: true }),
                "dialed" => Heard::Dialed(Sent::Yes),
                "undialed" => Heard::Dialed(Sent::Refused),
                "lost" => Heard::Dialed(Sent::Unknown),
                "sent" => Heard::TextSent(Sent::Yes),
                "unsent" => Heard::TextSent(Sent::Refused),
                other => panic!("{other}"),
            };
            self.heard.push((sim, heard));
        }
        fn tick(&mut self, _: Duration) {}
        fn want(&mut self, sim: usize, wanted: Wanted) {
            if self.wanted[sim] != Some(wanted) { self.told.borrow_mut().push(format!("{sim} radio {} data {} abroad {}", wanted.radio, wanted.data, wanted.data_abroad)) }
            self.wanted[sim] = Some(wanted);
        }
        fn data_sim(&mut self, sim: usize) { self.told.borrow_mut().push(format!("internet through {sim}")) }
        fn ask(&mut self, sim: usize, ask: Ask) {
            self.told.borrow_mut().push(match ask {
                Ask::Dial(n) => format!("{sim} dial {n}"), Ask::Pin(p) => format!("{sim} pin {p}"), Ask::Answer => format!("{sim} answer"), Ask::HangUp(id) => format!("{sim} hang up {id}"),
                Ask::Tone(id, key) => format!("{sim} tone {id} {key}"), Ask::Text(pdu) => format!("{sim} text {}", pdu.len()),
                Ask::Stored(t) => format!("{sim} stored {t}"), Ask::Resolved(a) => format!("{sim} resolved {}", a.len()), Ask::Reset => format!("{sim} reset"),
            });
        }
        fn heard(&mut self) -> Vec<(usize, Heard)> { std::mem::take(&mut self.heard) }
        fn log(&mut self) -> Vec<String> { vec![] }
        fn describe(&self, _: &[u8]) -> String { String::new() }
    }

    struct Bench { service: Service, told: Rc<RefCell<Vec<String>>>, folder: tempfile::TempDir, second: u64 }

    impl Bench {
        fn new() -> Bench { Bench::again(tempfile::tempdir().unwrap()) }
        fn again(folder: tempfile::TempDir) -> Bench {
            let told = Rc::new(RefCell::new(vec![]));
            let words = Words { lines: vec![Line::default(), Line::default()], wanted: vec![None; 2], told: told.clone(), ..Words::default() };
            let service = Service::new(folder.path().join("choices.json"), folder.path().join("texts"), |_| Box::new(words)).unwrap();
            Bench { service, told, folder, second: 0 }
        }
        fn ready() -> Bench {
            let mut b = Bench::new();
            b.hear(&["0 none", "1 ready", "1 calls"]);
            b.told();
            b
        }
        fn hear(&mut self, words: &[&str]) { for w in words { self.service.take(0, w.as_bytes()) } self.step() }
        fn step(&mut self) { self.service.step(Duration::from_secs(self.second)) }
        fn told(&mut self) -> Vec<String> { std::mem::take(&mut *self.told.borrow_mut()) }
        fn ask(&mut self, asked: Value) -> Value {
            match self.service.ask(&asked) { Answer::Now(v) => v, Answer::Later(t) => json!({ "later": t }), Answer::Subscribed => json!("subscribed") }
        }
        fn error(&mut self, asked: Value) -> String { self.ask(asked)["error"].as_str().unwrap_or("none").into() }
        fn reply(&mut self) -> Value { assert_eq!(self.service.replies.len(), 1); self.service.replies.remove(0).1 }
        fn calls(&self) -> Vec<(String, String)> {
            let text = |v: &Value| v.as_str().unwrap().to_string();
            self.service.status(true)["calls"].as_array().unwrap().iter().map(|c| (text(&c["state"]), text(&c["reason"]))).collect()
        }
        fn call(&self) -> String { self.service.status(true)["calls"][0]["id"].as_str().unwrap().into() }
    }

    #[test]
    fn a_modem_is_chosen_by_what_is_there() {
        fn start(s: crate::modem::Start) -> Box<dyn Modem> { Box::new(Words { lines: vec![Line::default(); s.channels], ..Words::default() }) }
        let kinds = [Kind { name: "first", channels: &["/a", "/b"], up: ("/up", 1, 2), files: None, start }, Kind { name: "words", channels: &["/c"], up: ("/up", 1, 2), files: None, start }];
        assert_eq!(choose(&kinds, |p| p == "/c").map(|k| k.name), Some("words"));
        assert_eq!(choose(&kinds, |p| p != "/c").map(|k| k.name), Some("first"));
        assert!(choose(&kinds, |_| false).is_none());
        assert!(choose(crate::modem::KINDS, |p| p == "/dev/umts_ipc0").is_some());
    }

    #[test]
    fn the_internet_goes_through_one_sim() {
        let mut b = Bench::new();
        b.hear(&["1 ready"]);
        assert!(!b.told().join(" ").contains("internet"), "the other may still come");
        b.hear(&["0 none"]);
        assert_eq!(b.told(), ["internet through 1", "1 radio true data true abroad false"]);
        b.hear(&["0 ready"]);
        assert!(b.told().is_empty(), "it stays where it is");
        b.ask(json!({ "action": "data_sim", "sim": 0 }));
        assert_eq!(b.told(), ["internet through 0", "0 radio true data true abroad false", "1 radio true data false abroad false"]);
        b.ask(json!({ "action": "data_abroad", "on": true }));
        assert_eq!(b.told()[0], "0 radio true data true abroad true");
        assert_eq!(b.error(json!({ "action": "data_sim", "sim": 2 })), "There is no such SIM");
        // The choices are still there after a restart.
        let mut b = Bench::again(b.folder);
        b.hear(&["0 ready", "1 ready"]);
        assert!(b.told().contains(&"0 radio true data true abroad true".into()));
        // A SIM that's never read doesn't hold the internet for ever.
        let mut b = Bench::new();
        b.hear(&["1 ready"]);
        b.second = 10;
        b.step();
        assert!(b.told().contains(&"internet through 1".into()));
    }

    #[test]
    fn calls_go_through_the_sim_that_was_chosen() {
        let mut b = Bench::new();
        b.hear(&["0 ready", "0 calls", "1 ready", "1 calls"]);
        let dial = json!({ "action": "dial", "number": "+12025550199" });
        assert_eq!((&b.service.status(true)["main"], &b.service.status(true)["call_sim"]), (&json!(0), &Value::Null));
        b.ask(json!({ "action": "call_sim", "sim": 1 }));
        assert_eq!(b.service.status(true)["main"], 1);
        b.told();
        b.ask(dial.clone());
        assert_eq!(b.told(), ["1 dial +12025550199"]);
        b.hear(&["1 undialed"]);
        // Off, it can't be: the phone chooses. The choice is back with the SIM.
        b.ask(json!({ "action": "sim", "sim": 1, "on": false }));
        assert_eq!((&b.service.status(true)["main"], &b.service.status(true)["call_sim"]), (&json!(0), &json!(1)));
        b.ask(json!({ "action": "sim", "sim": 1, "on": true }));
        // And after a restart; without a network the other isn't used instead.
        let mut b = Bench::again(b.folder);
        b.hear(&["0 ready", "0 calls", "1 ready"]);
        assert_eq!(b.error(dial.clone()), "Cellular service is not registered yet");
        b.ask(json!({ "action": "call_sim", "sim": null }));
        b.told();
        b.ask(dial);
        assert_eq!(b.told(), ["0 dial +12025550199"]);
    }

    #[test]
    fn one_sim_is_turned_off() {
        let mut b = Bench::new();
        b.hear(&["0 ready", "1 ready"]);
        b.told();
        b.ask(json!({ "action": "sim", "sim": 0, "on": false }));
        assert_eq!(b.told(), ["internet through 1", "0 radio false data false abroad false", "1 radio true data true abroad false"]);
        assert_eq!(b.service.status(true)["sims"][0]["on"], false);
        assert_eq!(b.error(json!({ "action": "sim", "sim": 2, "on": false })), "There is no such SIM");
        // Also after a restart, until it's wanted again.
        let mut b = Bench::again(b.folder);
        b.hear(&["0 ready", "1 ready"]);
        let told = b.told();
        assert!(told.contains(&"0 radio false data false abroad false".into()) && told.contains(&"internet through 1".into()), "{told:?}");
        b.ask(json!({ "action": "sim", "sim": 0, "on": true }));
        assert_eq!(b.told(), ["0 radio true data false abroad false"]);
    }

    #[test]
    fn a_pin_is_typed_by_the_owner() {
        let mut b = Bench::ready();
        b.told();
        let pin = |pin: &str| json!({ "action": "sim-pin", "sim": 1, "pin": pin });
        assert_eq!(b.error(pin("1234")), "This SIM does not want a PIN");
        b.hear(&["1 locked 3"]);
        for bad in ["", "123", "123456789", "12a4", "+123"] { assert_eq!(b.error(pin(bad)), "A PIN has 4 to 8 digits") }
        b.service.ask(&pin("1234"));
        assert_eq!(b.told(), ["1 pin 1234"]);
        assert_eq!(b.error(pin("1234")), "The SIM is still checking a PIN");
        b.hear(&["1 pin bad", "1 locked 1"]);
        assert_eq!(b.reply()["ok"], false);
        assert_eq!((b.error(pin("1234")).as_str(), b.told().len()), ("Only one try is left", 0));
        let mut last = pin("4321");
        last["last"] = json!(true);
        b.service.ask(&last);
        b.hear(&["1 pin good"]);
        assert_eq!((b.reply()["ok"].clone(), b.told()), (json!(true), vec!["1 pin 4321".to_string()]));
    }

    #[test]
    fn a_call_out() {
        let mut b = Bench::ready();
        assert!(b.ask(json!({ "action": "dial", "number": "+1 202 555 0123" }))["later"].is_u64());
        assert_eq!(b.told(), ["1 dial +12025550123"]);
        assert_eq!(b.error(json!({ "action": "dial", "number": "+12025550123" })), "End the current call before placing another");
        assert_eq!(b.error(json!({ "action": "radio", "on": false })), "Call in progress");
        b.hear(&["1 dialed"]);
        let id = b.call();
        assert_eq!(b.reply(), json!({ "ok": true, "result": { "call": id, "number": "+12025550123" } }));
        assert_eq!(b.error(json!({ "action": "dtmf", "id": id, "keys": "1" })), "Touch tones require an active call");
        b.hear(&["1 active 4"]);
        b.ask(json!({ "action": "dtmf", "id": id, "keys": "11#" }));
        assert_eq!(b.error(json!({ "action": "dtmf", "id": id, "keys": "1a" })), "Invalid touch tones");
        assert_eq!(b.error(json!({ "action": "delete-call", "id": id })), "Call has not ended");
        b.ask(json!({ "action": "hangup", "id": id }));
        assert_eq!(b.told(), ["1 tone 4 1", "1 tone 4 1", "1 tone 4 #", "1 hang up 4"]);
        b.hear(&["1 ended 4"]);
        assert_eq!(b.calls(), [("terminated".into(), "terminated".into())]);
        b.ask(json!({ "action": "delete-call", "id": id }));
        assert!(b.calls().is_empty());
    }

    #[test]
    fn a_call_that_goes_wrong() {
        let dial = json!({ "action": "dial", "number": "+12025550123" });
        let mut b = Bench::ready();
        b.ask(dial.clone());
        b.hear(&["1 undialed"]);
        assert_eq!((b.reply()["ok"].clone(), b.calls()), (json!(false), vec![("terminated".into(), "error".into())]));
        // Ended before the modem had a number for it.
        let mut b = Bench::ready();
        b.ask(dial.clone());
        let id = b.call();
        b.ask(json!({ "action": "hangup", "id": id }));
        b.told();
        b.hear(&["1 dialed", "1 active 2"]);
        assert_eq!(b.told(), ["1 hang up 2"]);
        // And the modem never says that it ended.
        b.second = 12;
        b.step();
        assert_eq!((b.told(), b.calls()), (vec!["1 reset".into()], vec![("terminated".into(), "error".into())]));
        // Nobody knows whether it started; then it did.
        let mut b = Bench::ready();
        b.ask(dial.clone());
        b.hear(&["1 lost"]);
        b.hear(&["1 active 2"]);
        b.second = 60;
        b.step();
        assert_eq!(b.calls()[0].0, "active");
        b.hear(&["1 off"]);
        assert_eq!(b.calls()[0].0, "terminated");
    }

    #[test]
    fn a_call_in() {
        for first in [["1 ring 3 +12025550123", "1 ringing 3"], ["1 ringing 3", "1 ring 3 +12025550123"]] {
            let mut b = Bench::ready();
            b.hear(&first);
            assert_eq!((b.calls().len(), &b.service.status(true)["calls"][0]["number"]), (1, &json!("+12025550123")));
            assert!(!b.service.status(false).to_string().contains("555"), "no number in the public file");
            let id = b.call();
            b.ask(json!({ "action": "accept", "id": id }));
            b.ask(json!({ "action": "accept", "id": id }));
            assert_eq!(b.told(), ["1 answer"]);
            b.hear(&["1 active 3", "1 ring 5 +12025550199"]);
            let second = b.service.status(true)["calls"][1]["id"].clone();
            assert_eq!(b.error(json!({ "action": "accept", "id": second })), "Call waiting is not supported yet");
            assert!(b.service.end_calls());
            assert_eq!(b.told(), ["1 hang up 3", "1 hang up 5"]);
        }
    }

    #[test]
    fn emergency_numbers_never_go_out() {
        let mut b = Bench::ready();
        for number in ["112", "911", "+112", "1 1 2", "1-1-2", "(112)", "15", "17", "18", "08", "999", "000", "115", "112;", "112,", "tel:112", "*112#"] {
            for action in ["dial", "sms-send"] {
                assert!(b.error(json!({ "action": action, "number": number, "text": "a", "request_id": "0".repeat(32) })).contains("mergency"), "{number}");
            }
        }
        assert_eq!(b.error(json!({ "action": "dial", "number": "123" })), "Short numbers can't be called yet");
        for bad in ["", "*31#0612345678", "abc"] { assert_eq!(b.error(json!({ "action": "dial", "number": bad })), "Enter a phone number") }
        assert!(b.told().is_empty() && b.calls().is_empty());
    }

    #[test]
    fn sending() {
        let mut b = Bench::ready();
        let send = |key: &str, text: &str| json!({ "action": "sms-send", "number": "+12025550123", "text": text, "request_id": key.repeat(32) });
        let long = "a".repeat(200);
        assert!(b.ask(send("a", &long))["later"].is_u64() && b.ask(send("b", "hi"))["later"].is_u64());
        b.step();
        b.step();
        assert_eq!(b.told().len(), 1, "one part at a time");
        assert_eq!(b.ask(send("a", &long))["result"]["state"], "sending", "asked again, it isn't sent again");
        assert_eq!(b.error(send("a", "other")), "Send request identifier was reused");
        b.hear(&["1 sent"]);
        assert_eq!((b.service.replies.len(), b.told().len()), (0, 1));
        b.hear(&["1 sent"]);
        assert_eq!(b.reply()["result"], json!({ "state": "sent", "error": "", "completed": 2 }));
        b.hear(&["1 unsent"]);
        assert_eq!(b.reply()["result"]["state"], "failed");
        assert_eq!(b.ask(json!({ "action": "sms-status", "request_id": "a".repeat(32) }))["result"]["state"], "sent");
        assert_eq!(b.ask(json!({ "action": "sms-status", "request_id": "../a" }))["result"]["state"], "unknown");
        assert_eq!(b.error(json!({ "action": "sms-send", "number": "+12025550123", "text": "a", "request_id": "../../etc" })), "Invalid send request identifier");
    }

    #[test]
    fn a_message_is_kept_before_the_network_hears_of_it() {
        let mut b = Bench::ready();
        let pdu = sms::arriving("+12025550123", "Olá").remove(0);
        b.service.hear(1, Heard::Text { ticket: 260, pdu: Some(pdu.clone()) });
        b.service.hear(1, Heard::Text { ticket: 5, pdu: None });
        assert_eq!(b.told(), ["1 stored 260", "1 stored 5"]);
        let list = b.ask(json!({ "action": "sms-list" }))["result"].clone();
        assert_eq!((&list[0]["text"], &b.service.status(true)["sms"]["received"][0], &b.service.status(false)["sms"]["unread"]), (&json!("Olá"), &list[0]["id"], &json!(1)));
        // No room for it: nothing is said, so that it comes again.
        fs::remove_dir_all(b.folder.path().join("texts")).unwrap();
        b.service.hear(1, Heard::Text { ticket: 6, pdu: Some(sms::arriving("+12025550123", "não").remove(0)) });
        assert!(b.told().is_empty() && !b.service.log.is_empty());
    }

    #[test]
    fn what_the_status_says() {
        let mut b = Bench::ready();
        let s = b.ask(json!({ "action": "status" }))["result"].clone();
        let m = &s["modem"];
        // The exact network, and the technology that the shell reads.
        assert_eq!([&m["network"], &m["tech"], &m["nsa"], &m["calls_by"], &m["registration"], &m["sim"]["state"], &m["audio"], &s["main"]],
            [&json!("5G NSA"), &json!("LTE"), &json!(true), &json!("vonr"), &json!("home"), &json!("ready"), &json!(false), &json!(1)]);
        b.hear(&["1 4g"]);
        let m = b.service.status(true)["modem"].clone();
        assert_eq!([&m["network"], &m["tech"], &m["nsa"]], [&json!("4G"), &json!("LTE"), &json!(false)]);
        b.hear(&["1 5g"]);
        let m = b.service.status(true)["modem"].clone();
        assert_eq!([&m["network"], &m["tech"], &m["nsa"]], [&json!("5G SA"), &json!("NR"), &json!(false)]);
        assert_eq!(b.ask(json!({ "action": "subscribe" })), "subscribed");
        assert_eq!(b.error(json!({ "action": "screen-state" })), "Unsupported phone action");
        let mut b = Bench::new();
        assert_eq!(b.error(json!({ "action": "dial", "number": "+12025550123" })), "Cellular service is not registered yet");
        assert_eq!([&b.service.status(true)["modem"]["registration"], &b.service.status(true)["modem"]["nsa"]], [&json!("not-registered"), &json!(false)]);
    }
}
