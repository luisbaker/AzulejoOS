// SPDX-License-Identifier: MIT
//! What the modem's service (azulejo-modemd) says of the mobile network. Only
//! read here, but for the mobile data and its radio, which aeroplane mode
//! turns off.

use std::{env, fs, path::PathBuf};

use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sim { Ready, Pin, Puk, NetworkLocked, Absent, Broken, #[default] Unknown }

/// The mobile network. Whatever isn't known stays empty: nothing is guessed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub sim: Sim,
    /// `None` while the service hasn't said.
    pub radio: Option<bool>,
    /// Whether the owner wants the internet through it, if the service said.
    pub data: Option<bool>,
    /// On a network, its own or another's.
    pub registered: bool,
    pub roaming: bool,
    /// 0 to 5, on a network only.
    pub bars: i32,
    /// "2G" to "5G", or nothing.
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

/// From the service's status; nothing when it has no modem.
fn cell(status: &Value) -> Option<Cell> {
    let m = &status["modem"];
    if m["present"] != true { return None }
    let registered = matches!(m["registration"].as_str(), Some("home" | "roaming"));
    let on_it = |key: &str| m[key].as_str().filter(|_| registered).unwrap_or("");
    // With 5G added to it, the network the phone is on is still a 4G one.
    let (tech, mode) = match generation(on_it("tech")) {
        "4G" if m["nsa"] == true => ("5G", "NSA"),
        "5G" => ("5G", "SA"),
        tech => (tech, ""),
    };
    Some(Cell {
        sim: match m["sim"]["state"].as_str().unwrap_or("") {
            "ready" => Sim::Ready,
            "pin" => Sim::Pin,
            "puk" => Sim::Puk,
            "network-locked" => Sim::NetworkLocked,
            "absent" => Sim::Absent,
            "error" => Sim::Broken,
            _ => Sim::Unknown,
        },
        radio: match m["radio"].as_str() { Some("on") => Some(true), Some("off") => Some(false), _ => None },
        data: status["data"]["on"].as_bool(),
        registered,
        roaming: m["registration"] == "roaming",
        bars: if registered { (m["signal"].as_i64().unwrap_or(0).clamp(0, 100) as i32 + 19) / 20 } else { 0 },
        tech, mode,
        operator: on_it("operator_name").chars().filter(|c| !c.is_control()).take(40).collect(),
    })
}

fn folder() -> PathBuf { env::var_os("AZULEJO_SIT").map_or_else(|| "/run/azulejo-modem".into(), PathBuf::from) }

/// One question to the service, and its answer.
#[cfg(unix)]
fn ask(question: Value, seconds: u64) -> Option<Value> {
    use std::{io::{BufRead, BufReader, Read, Write}, os::unix::net::UnixStream, time::Duration};
    let mut service = UnixStream::connect(folder().join("socket")).ok()?;
    let limit = Some(Duration::from_secs(seconds));
    service.set_read_timeout(limit).ok()?;
    service.set_write_timeout(limit).ok()?;
    writeln!(service, "{question}").ok()?;
    let mut line = String::new();
    BufReader::new(service.take(1 << 20)).read_line(&mut line).ok()?;
    let answer: Value = serde_json::from_str(&line).ok()?;
    (answer["ok"] == true).then(|| answer["result"].clone())
}
#[cfg(not(unix))]
fn ask(_: Value, _: u64) -> Option<Value> { None }

/// The public file, which has no phone numbers in it, or else the socket,
/// where the file can't be reached.
pub fn read() -> Option<Cell> {
    let public = fs::read_to_string(folder().join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok());
    cell(&public.or_else(|| ask(json!({ "action": "status" }), 5))?)
}

/// Refused during a call.
pub fn radio(on: bool) -> bool { ask(json!({ "action": "radio", "on": on }), 60).is_some() }

pub fn data(on: bool) -> bool { ask(json!({ "action": "data", "on": on }), 10).is_some() }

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
        assert_eq!(["EDGE", "HSPA+", "NR", "99"].map(|t| say("home", t, 50, "ready").tech), ["2G", "3G", "5G", ""]);
        let added = |tech: &str, registration: &str| cell(&json!({ "modem": { "present": true, "registration": registration, "tech": tech, "nsa": true }})).unwrap();
        assert_eq!((added("LTE", "home").tech, added("LTE", "home").mode), ("5G", "NSA"));
        assert_eq!((added("LTE", "searching").tech, added("HSPA", "home").tech), ("", "3G"));
        assert_eq!((say("home", "NR", 50, "ready").mode, home.mode), ("SA", ""));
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
        assert_eq!(read().unwrap().tech, "5G");
    }
}
