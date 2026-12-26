// SPDX-License-Identifier: MIT
//! What the modem's service (azulejo-modemd) says of the mobile network. Only
//! read here, but for the radio, which aeroplane mode turns off, and what
//! the owner chooses for each SIM.

use std::{env, fs, path::PathBuf};

use serde_json::{json, Value};

use crate::sim::{wipe, Secret};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sim { Ready, Pin, Puk, NetworkLocked, Absent, Broken, #[default] Unknown }

/// One SIM.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub sim: Sim,
    /// PINs that can still be tried.
    pub tries: Option<u32>,
    pub operator: String,
    /// The owner turned it off.
    pub off: bool,
    /// The chip inside the phone.
    pub built_in: bool,
    /// On a network.
    pub registered: bool,
}

/// The mobile network. Whatever isn't known stays empty: nothing is guessed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// Every SIM; the one that counts is `sim`.
    pub sims: Vec<Card>,
    pub sim: Sim,
    /// `None` while the service hasn't said.
    pub radio: Option<bool>,
    /// Whether the owner wants the internet through it, if the service said.
    pub data: Option<bool>,
    /// The same abroad.
    pub abroad: Option<bool>,
    /// The SIM in use for the internet, and those the owner chose for it and
    /// for calls. `None`: the phone chooses.
    pub data_now: Option<usize>,
    pub data_sim: Option<usize>,
    pub call_sim: Option<usize>,
    /// On a network, its own or another's.
    pub registered: bool,
    pub roaming: bool,
    /// 0 to 5, on a network only.
    pub bars: i32,
    /// "2G" to "5G+", or nothing.
    pub tech: &'static str,
    /// How 5G is reached: "SA", alone, or "NSA", added to 4G.
    pub mode: &'static str,
    pub operator: String,
}

fn generation(rat: &str) -> &'static str {
    match rat {
        "GSM" | "GPRS" | "EDGE" => "2G",
        "UMTS" | "HSDPA" | "HSUPA" | "HSPA" | "HSPA+" => "3G",
        "LTE" | "LTE-CA" => "4G",
        "NR" => "5G",
        _ => "",
    }
}

fn plain(text: &str) -> String { text.chars().filter(|c| !c.is_control()).take(40).collect() }

fn card(m: &Value) -> Card {
    Card {
        sim: match m["sim"]["state"].as_str().unwrap_or("") {
            "ready" => Sim::Ready,
            "pin" => Sim::Pin,
            "puk" => Sim::Puk,
            "network-locked" => Sim::NetworkLocked,
            "absent" => Sim::Absent,
            "error" => Sim::Broken,
            _ => Sim::Unknown,
        },
        tries: m["sim"]["pin_tries"].as_u64().and_then(|n| n.try_into().ok()),
        operator: plain(m["operator_name"].as_str().unwrap_or("")),
        off: m["on"] == false,
        built_in: m["built_in"] == true,
        registered: matches!(m["registration"].as_str(), Some("home" | "roaming")),
    }
}

fn number(v: &Value) -> Option<usize> { v.as_u64().and_then(|n| n.try_into().ok()) }

/// From the service's status; nothing when it has no modem.
fn cell(status: &Value) -> Option<Cell> {
    let m = &status["modem"];
    if m["present"] != true { return None }
    let registered = matches!(m["registration"].as_str(), Some("home" | "roaming"));
    let on_it = |key: &str| m[key].as_str().filter(|_| registered).unwrap_or("");
    // With 5G added to it, the network the phone is on is still a 4G one.
    let (tech, mode) = match on_it("network") {
        "5G NSA" => ("5G", "NSA"),
        "5G SA" => ("5G+", "SA"),
        "2G" => ("2G", ""),
        "3G" => ("3G", ""),
        "4G" if m["nsa"] == true => ("5G", "NSA"),
        "4G" => ("4G", ""),
        _ => match generation(on_it("tech")) {
            "4G" if m["nsa"] == true => ("5G", "NSA"),
            "5G" => ("5G+", "SA"),
            tech => (tech, ""),
        },
    };
    Some(Cell {
        sims: status["sims"].as_array().filter(|s| !s.is_empty()).map_or_else(|| vec![card(m)], |s| s.iter().map(card).collect()),
        sim: card(m).sim,
        radio: match m["radio"].as_str() { Some("on") => Some(true), Some("off") => Some(false), _ => None },
        data: status["data"]["on"].as_bool(),
        abroad: status["data"]["abroad"].as_bool(),
        data_now: number(&status["data"]["sim"]),
        data_sim: number(&status["data"]["chosen"]),
        call_sim: number(&status["call_sim"]),
        registered,
        roaming: m["registration"] == "roaming",
        bars: if registered { (m["signal"].as_i64().unwrap_or(0).clamp(0, 100) as i32 + 19) / 20 } else { 0 },
        tech, mode,
        operator: plain(on_it("operator_name")),
    })
}

fn folder() -> PathBuf { env::var_os("AZULEJO_SIT").map_or_else(|| "/run/azulejo-modem".into(), PathBuf::from) }

/// One question to the service, and its answer.
fn ask(question: Value, seconds: u64) -> Option<Value> {
    let answer = talk(format!("{question}\n").as_bytes(), seconds)?;
    (answer["ok"] == true).then(|| answer["result"].clone())
}
#[cfg(unix)]
fn talk(question: &[u8], seconds: u64) -> Option<Value> {
    use std::{io::{BufRead, BufReader, Read, Write}, os::unix::net::UnixStream, time::Duration};
    let mut service = UnixStream::connect(folder().join("socket")).ok()?;
    let limit = Some(Duration::from_secs(seconds));
    service.set_read_timeout(limit).ok()?;
    service.set_write_timeout(limit).ok()?;
    service.write_all(question).ok()?;
    let mut line = String::new();
    BufReader::new(service.take(1 << 20)).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}
#[cfg(not(unix))]
fn talk(_: &[u8], _: u64) -> Option<Value> { None }

/// The public file, which has no phone numbers in it, or else the socket,
/// where the file can't be reached.
pub fn read() -> Option<Cell> {
    let public = fs::read_to_string(folder().join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    cell(&public.or_else(|| ask(json!({ "action": "status" }), 5))?)
}

/// Refused during a call.
pub fn radio(on: bool) -> bool { ask(json!({ "action": "radio", "on": on }), 60).is_some() }

pub fn data(on: bool) -> bool { ask(json!({ "action": "data", "on": on }), 10).is_some() }

/// What the owner can choose for the SIMs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    On(usize, bool),
    /// `None`: the phone chooses.
    Internet(Option<usize>),
    Calls(Option<usize>),
    Abroad(bool),
}

/// Refused for a SIM with a call.
pub fn choose(what: Choice) -> bool {
    ask(match what {
        Choice::On(sim, on) => json!({ "action": "sim", "sim": sim, "on": on }),
        Choice::Internet(sim) => json!({ "action": "data_sim", "sim": sim }),
        Choice::Calls(sim) => json!({ "action": "call_sim", "sim": sim }),
        Choice::Abroad(on) => json!({ "action": "data_abroad", "on": on }),
    }, 10).is_some()
}

impl Cell {
    /// The same at once in what is shown, until the service says it.
    pub fn choose(&mut self, what: Choice) {
        match what {
            Choice::On(sim, on) => if let Some(c) = self.sims.get_mut(sim) { c.off = !on; c.registered &= on },
            Choice::Internet(sim) => self.data_sim = sim,
            Choice::Calls(sim) => self.call_sim = sim,
            Choice::Abroad(on) => self.abroad = Some(on),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Right,
    Wrong,
    /// Not tried: it would be the last one.
    Last,
    /// Nothing certain, so it may have counted.
    Unknown,
}

/// Tries a PIN, once. `last`: the user agreed to what a wrong one does.
pub fn pin(sim: usize, pin: &Secret, last: bool) -> Answer {
    let mut question = Vec::with_capacity(96); // more than it needs, so no copy is left behind
    question.extend_from_slice(format!(r#"{{"action":"sim-pin","sim":{sim},{}"pin":""#, if last { r#""last":true,"# } else { "" }).as_bytes());
    question.extend_from_slice(pin.bytes());
    question.extend_from_slice(b"\"}\n");
    let answer = talk(&question, 60);
    wipe(&mut question);
    let Some(answer) = answer else { return Answer::Unknown };
    match answer["error"].as_str().unwrap_or("") {
        _ if answer["ok"] == true => Answer::Right,
        "The SIM did not accept this PIN" => Answer::Wrong,
        "Only one try is left" => Answer::Last,
        _ => Answer::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_service_says() {
        let say = |registration: &str, tech: &str, signal: i32, sim: &str| cell(&json!({ "modem": {
            "present": true, "registration": registration, "tech": tech, "signal": signal, "radio": "on",
            "operator_name": "Rede\n Azul", "sim": { "state": sim },
        }})).unwrap();
        let home = say("home", "LTE-CA", 61, "ready");
        assert_eq!((home.registered, home.bars, home.tech, home.operator.as_str(), home.sim), (true, 4, "4G", "Rede Azul", Sim::Ready));
        assert_eq!([0, 1, 20, 100].map(|s| say("roaming", "NR", s, "ready").bars), [0, 1, 1, 5]);
        assert!(say("roaming", "NR", 50, "ready").roaming);
        assert_eq!(["EDGE", "HSPA+", "NR", "99"].map(|t| say("home", t, 50, "ready").tech), ["2G", "3G", "5G+", ""]);
        let added = |tech: &str, registration: &str| cell(&json!({ "modem": { "present": true, "registration": registration, "tech": tech, "nsa": true }})).unwrap();
        assert_eq!((added("LTE", "home").tech, added("LTE", "home").mode), ("5G", "NSA"));
        assert_eq!((added("LTE-CA", "home").tech, added("LTE-CA", "home").mode), ("5G", "NSA"));
        assert_eq!((added("LTE", "searching").tech, added("HSPA", "home").tech), ("", "3G"));
        let named = |network: &str, tech: &str, registration: &str| cell(&json!({ "modem": { "present": true, "registration": registration, "network": network, "tech": tech }})).unwrap();
        assert_eq!((named("5G NSA", "LTE", "home").tech, named("5G NSA", "LTE", "home").mode), ("5G", "NSA"));
        assert_eq!((named("5G SA", "NR", "home").tech, named("5G SA", "NR", "home").mode), ("5G+", "SA"));
        assert_eq!((named("4G", "LTE-CA", "home").tech, named("4G", "LTE-CA", "home").mode), ("4G", ""));
        assert_eq!((named("5G NSA", "LTE", "searching").tech, named("5G SA", "NR", "searching").mode), ("", ""));
        assert_eq!((say("home", "NR", 50, "ready").mode, home.mode), ("SA", ""));
        let two = cell(&json!({ "modem": { "present": true }, "sims": [{ "sim": { "state": "pin", "pin_tries": 3 } }, { "sim": { "state": "puk", "pin_tries": 0 }, "operator_name": "Rede" }] })).unwrap().sims;
        assert_eq!(two, [Card { sim: Sim::Pin, tries: Some(3), ..Default::default() }, Card { sim: Sim::Puk, tries: Some(0), operator: "Rede".into(), ..Default::default() }]);
        let mut chosen = cell(&json!({ "modem": { "present": true }, "sims": [{ "on": true, "registration": "home" }, { "on": false, "built_in": true }], "data": { "on": true, "abroad": false, "sim": 0, "chosen": null }, "call_sim": 1 })).unwrap();
        assert_eq!((chosen.data_now, chosen.data_sim, chosen.call_sim, chosen.abroad), (Some(0), None, Some(1), Some(false)));
        assert_eq!(chosen.sims.iter().map(|c| (c.off, c.built_in, c.registered)).collect::<Vec<_>>(), [(false, false, true), (true, true, false)]);
        chosen.choose(Choice::On(1, true));
        chosen.choose(Choice::Internet(Some(1)));
        assert_eq!((chosen.sims[1].off, chosen.data_sim), (false, Some(1)));
        assert_eq!((home.sims.len(), home.sims[0].tries), (1, None));
        // Off the network there is no signal, whatever was last measured.
        let none = say("denied", "LTE", 80, "absent");
        assert_eq!((none.registered, none.bars, none.tech, none.operator.as_str(), none.sim), (false, 0, "", "", Sim::Absent));
        assert_eq!(cell(&json!({ "modem": { "present": true }, "data": { "on": false } })).unwrap().data, Some(false));
        assert_eq!(cell(&json!({})), None);
        assert_eq!(cell(&json!({ "modem": { "present": false } })), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_first_and_then_the_socket() {
        use std::{io::{BufRead, BufReader, Write}, os::unix::net::UnixListener};
        let run = tempfile::tempdir().unwrap();
        env::set_var("AZULEJO_SIT", run.path());
        assert_eq!(read(), None, "no service");
        let service = UnixListener::bind(run.path().join("socket")).unwrap();
        let answers = std::thread::spawn(move || {
            [r#"{"ok":true,"result":{"modem":{"present":true,"registration":"home","tech":"LTE","signal":50}}}"#, r#"{"ok":false,"error":"call"}"#].map(|answer| {
                let (mut client, _) = service.accept().unwrap();
                let mut asked = String::new();
                BufReader::new(&client).read_line(&mut asked).unwrap();
                writeln!(client, "{answer}").unwrap();
                serde_json::from_str::<Value>(&asked).unwrap()
            })
        });
        assert_eq!(read().unwrap().tech, "4G");
        assert!(!radio(false), "refused");
        assert_eq!(answers.join().unwrap(), [json!({ "action": "status" }), json!({ "action": "radio", "on": false })]);
        fs::write(run.path().join("state.json"), r#"{"modem":{"present":true,"registration":"home","tech":"NR","signal":50}}"#).unwrap();
        assert_eq!(read().unwrap().tech, "5G+");
    }
}
