// SPDX-License-Identifier: MIT
//! Calls, texts, contacts and the SIM.
//!
//! On the phone this talks to azulejo-modemd (`/run/azulejo-modem/state.json`
//! and `/run/azulejo-modem/socket`), and keeps call history and message
//! conversations in the user's own database (`azulejo/phone.db`). The
//! simulator stands in on a PC: it places no call and sends no text.

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use crate::{lang::tr, notifications::{Kind, Notification, Notifications}, paths, service::{talk, NO_SERVICE}};

/// All emergency numbers refused here (matches azulejo-modemd).
const EMERGENCY: [&str; 35] = [
    "112", "911", "000", "08", "110", "118", "119", "999",
    "15", "17", "18", "061", "062", "091", "092", "100", "101", "102", "103", "108",
    "111", "113", "114", "115", "116", "117", "122", "190", "191", "192", "193", "194", "196", "197", "995",
];

/// The phone can't place these calls, so nobody may be left waiting for one.
pub fn emergency_text() -> String { tr("Emergency calls (112, 911) don't work on this phone yet. Use another phone.") }

/// What changed. Sent from any thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Calls,
    Network,
    /// The log, the texts or the contacts.
    Data,
    /// Words for the user.
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub id: String,
    pub number: String,
    pub name: String,
    pub direction: String,
    /// dialing, ringing-out, ringing-in, active, held, waiting, terminated
    pub state: String,
    pub started_ms: i64,
    pub answered_ms: i64,
}
impl Call {
    pub fn ringing(&self) -> bool { self.state == "ringing-in" || self.state == "waiting" }
}

#[derive(Clone, Debug, Default)]
struct Calls { calls: Vec<Call>, muted: bool, speaker: bool }

/// What azulejo-modemd says of the modem, SIM and mobile network.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    /// Whether azulejo-modemd is reachable (state file or socket).
    pub service: bool,
    pub modem: bool,
    /// "running", "starting", etc.
    pub stage: String,
    /// "on", "off", "unknown"
    pub radio: String,
    /// "ready", "absent", "detected", "pin", "puk", "network-locked", "error", "unknown"
    pub sim: String,
    /// True if any SIM wants its PIN.
    pub sim_pin: bool,
    /// "home", "roaming", "searching", "not-registered", "denied", "unknown"
    pub registration: String,
    /// Short state key ("registered", "searching", "no-sim", "pin", "off", ...).
    pub state: String,
    /// "2G", "3G", "4G", "5G NSA", "5G SA", or ""
    pub network: String,
    /// Status-bar generation ("2G", "3G", "4G", "5G", "5G+"), or ""
    pub tech: String,
    pub operator: String,
    pub roaming: bool,
    /// Whether any SIM can place calls now.
    pub voice: bool,
    /// "none", "cs", "volte", "vonr", "fallback", "unknown"
    pub calls_by: String,
    /// Whether any SIM can send texts now.
    pub sms: bool,
    /// "off", "registering", "registered", "failed"
    pub ims: String,
    pub audio: bool,
}

impl Network {
    pub fn registered(&self) -> bool { matches!(self.registration.as_str(), "home" | "roaming") }

    /// Whether a SIM PIN button can help right now.
    pub fn wants_pin(&self) -> bool { self.service && self.modem && self.radio != "off" && self.sim_pin }

    fn starting(&self) -> bool {
        (!self.stage.is_empty() && self.stage != "running")
            || (matches!(self.sim.as_str(), "detected" | "unknown") && !self.registered())
    }

    /// Short status for a header bar.
    pub fn summary(&self) -> String {
        if !self.service { return tr("service off") }
        if !self.modem { return tr("no modem") }
        if self.radio == "off" { return tr("aeroplane mode") }
        if !self.stage.is_empty() && self.stage != "running" { return tr("starting") }
        match self.sim.as_str() {
            "absent" => return tr("no SIM"),
            "pin" => return tr("SIM wants PIN"),
            "puk" => return tr("SIM wants PUK"),
            "network-locked" => return tr("SIM not accepted"),
            "error" => return tr("SIM error"),
            "detected" | "unknown" if !self.registered() => return tr("starting"),
            _ => {}
        }
        if self.registration == "denied" { return tr("network refused") }
        if !self.registered() { return tr("looking for a network") }
        let on = if !self.operator.is_empty() && !self.tech.is_empty() {
            format!("{} · {}", self.operator, self.tech)
        } else if !self.operator.is_empty() {
            self.operator.clone()
        } else if !self.tech.is_empty() {
            tr("{} network").replace("{}", &self.tech)
        } else {
            tr("connected")
        };
        let on = if self.roaming { tr("{} (roaming)").replace("{}", &on) } else { on };
        if !self.voice { tr("{} · no calls").replace("{}", &on) } else { on }
    }

    /// Plain reason why calls aren't ready, or empty when calls can work.
    pub fn call_problem(&self) -> String {
        if let Some(common) = self.common_problem(true) { return common }
        if !self.voice {
            return if self.sim_pin {
                tr("This SIM can't make calls. Another SIM wants its PIN.")
            } else {
                tr("Connected to the network, but this SIM has no calls (data only or no voice service).")
            };
        }
        if !self.audio { return tr("Calls have no sound yet.") }
        String::new()
    }

    /// Plain reason why SMS isn't ready, or empty when messages can be sent.
    pub fn sms_problem(&self) -> String {
        if let Some(common) = self.common_problem(false) { return common }
        if !self.sms {
            return if self.sim_pin {
                tr("This SIM can't send messages. Another SIM wants its PIN.")
            } else {
                tr("Connected to the network, but this SIM can't send or receive messages.")
            };
        }
        String::new()
    }

    fn common_problem(&self, for_calls: bool) -> Option<String> {
        if !self.service { return Some(tr("The modem service isn't running.")) }
        if !self.modem { return Some(tr("No mobile modem was found.")) }
        if self.radio == "off" {
            return Some(if for_calls {
                tr("Aeroplane mode is on. Turn it off to make calls.")
            } else {
                tr("Aeroplane mode is on. Turn it off to send messages.")
            });
        }
        if !self.stage.is_empty() && self.stage != "running" { return Some(tr("The modem is starting. Wait a moment.")) }
        match self.sim.as_str() {
            "absent" => return Some(tr("There is no SIM in this phone.")),
            "error" => return Some(tr("The SIM can't be read.")),
            "pin" => return Some(tr("This SIM wants its PIN before it can join a network.")),
            "puk" => return Some(tr("This SIM is locked and needs its PUK from the operator.")),
            "network-locked" => return Some(tr("This SIM isn't accepted by this phone.")),
            _ if self.starting() => return Some(tr("The modem is starting. Wait a moment.")),
            _ => {}
        }
        if self.registration == "denied" { return Some(tr("The network refused this SIM.")) }
        if !self.registered() { return Some(tr("Looking for a mobile network.")) }
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Contact { pub name: String, pub number: String }

#[derive(Clone, Debug, PartialEq)]
pub struct Logged { pub name: String, pub number: String, pub incoming: bool, pub outcome: String, pub at: i64 }

#[derive(Clone, Debug, PartialEq)]
pub struct Conversation { pub id: i64, pub name: String, pub number: String, pub people: i64, pub body: String, pub at: i64, pub unread: i64 }

#[derive(Clone, Debug, PartialEq)]
pub struct Message { pub id: i64, pub outgoing: bool, pub body: String, pub at: i64, pub state: String }

type Listener = Arc<dyn Fn(Event) + Send + Sync>;
type Job = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy, Default)]
struct SeenCall { started_ms: i64, answered_ms: i64, declined: bool }

struct Inner {
    modem_dir: PathBuf,
    data_dir: PathBuf,
    calls: Mutex<Calls>,
    seen_calls: Mutex<HashMap<String, SeenCall>>,
    deleted_calls: Mutex<HashSet<String>>,
    ingested_sms: Mutex<HashSet<String>>,
    network: Mutex<Network>,
    contacts: Mutex<Option<Vec<Contact>>>,
    listener: Mutex<Option<Listener>>,
    fake: Option<Mutex<Fake>>,
    texts: mpsc::Sender<Job>,
}

/// `Phone::start` once per app; clones share it.
#[derive(Clone)]
pub struct Phone(Arc<Inner>);

pub fn now_ms() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64 }

fn digits(number: &str) -> String { number.chars().filter(|c| c.is_ascii_digit() || "+*#".contains(*c)).collect() }

pub fn same_number(a: &str, b: &str) -> bool {
    let (a, b) = (digits(a), digits(b));
    let (a, b) = (a.trim_start_matches('+'), b.trim_start_matches('+'));
    a == b || (a.len() >= 9 && b.len() >= 9 && a[a.len() - 9..] == b[b.len() - 9..])
}

/// Whether this is an emergency number, which the phone can't call.
/// However it is written: "+112", "112#", with a prefix that hides the
/// caller ("#31#112"), or with tones to send after it ("112,1").
pub fn emergency(number: &str) -> bool {
    let n = digits(number.split([',', ';', 'p', 'P', 'w', 'W']).next().unwrap_or(""));
    let n = n.trim_end_matches(['*', '#']);
    EMERGENCY.contains(&n.rsplit(['*', '#']).next().unwrap_or("").trim_start_matches('+'))
}

/// One row per number, from folders of vCards.
pub fn read_contacts(base: &Path) -> Vec<Contact> {
    contact_files(base).into_iter().map(|(_, contact)| contact).collect()
}

pub(crate) fn contact_files(base: &Path) -> Vec<(PathBuf, Contact)> {
    let files = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let mut rows = Vec::new();
    for file in files(base).iter().flat_map(|book| files(book)).filter(|f| f.extension().is_some_and(|e| e == "vcf")) {
        let Ok(bytes) = fs::read(&file) else { continue };
        // Long lines go on after a line break and a space.
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
        // A file can hold more than one card.
        let (mut name, mut numbers) = (String::new(), Vec::new());
        for (key, value) in text.lines().filter_map(|l| l.split_once(':')) {
            let field = key.split(';').next().unwrap_or("").rsplit('.').next().unwrap_or("");
            if field.eq_ignore_ascii_case("FN") {
                name = value.replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").trim().into();
            } else if field.eq_ignore_ascii_case("TEL") {
                numbers.push(value.trim_start_matches("tel:").trim().to_string());
            } else if field.eq_ignore_ascii_case("END") {
                rows.extend(numbers.drain(..).filter(|n| !n.is_empty()).map(|number| (file.clone(), Contact {
                    name: if name.is_empty() { number.clone() } else { name.clone() }, number,
                })));
                name.clear();
            }
        }
    }
    rows.sort_by_key(|(_, c)| (c.name.to_lowercase(), c.number.clone()));
    rows
}

fn modem_dir() -> PathBuf {
    env::var_os("AZULEJO_MODEM_RUN")
        .filter(|v| !v.is_empty())
        .or_else(|| env::var_os("AZULEJO_SIT").filter(|v| !v.is_empty()))
        .map_or_else(|| PathBuf::from("/run/azulejo-modem"), PathBuf::from)
}

fn plain(text: &str) -> String { text.chars().filter(|c| !c.is_control()).take(40).collect() }

/// Parses `azulejo-modemd`'s status JSON (from `state.json` or the socket).
pub fn parse_network(status: &Value) -> Network {
    let m = &status["modem"];
    let sims = status["sims"].as_array();
    let present = m["present"] == true;
    let stage = m["stage"].as_str().unwrap_or(if present { "running" } else { "" }).to_string();
    let radio = m["radio"].as_str().unwrap_or("unknown").to_string();
    let sim = m["sim"]["state"].as_str().unwrap_or("unknown").to_string();
    let sim_pin = sim == "pin" || sims.is_some_and(|s| s.iter().any(|c| c["sim"]["state"] == "pin"));
    let registration = m["registration"].as_str().unwrap_or("unknown").to_string();
    let roaming = registration == "roaming";
    let registered = matches!(registration.as_str(), "home" | "roaming");
    let (network, tech) = if !registered {
        ("", "")
    } else {
        match m["network"].as_str().unwrap_or("") {
            "5G NSA" => ("5G NSA", "5G"),
            "5G SA" => ("5G SA", "5G+"),
            "2G" => ("2G", "2G"),
            "3G" => ("3G", "3G"),
            "4G" if m["nsa"] == true => ("5G NSA", "5G"),
            "4G" => ("4G", "4G"),
            _ => match m["tech"].as_str().unwrap_or("") {
                "GSM" | "GPRS" | "EDGE" => ("2G", "2G"),
                "UMTS" | "HSDPA" | "HSUPA" | "HSPA" | "HSPA+" => ("3G", "3G"),
                "LTE" | "LTE-CA" if m["nsa"] == true => ("5G NSA", "5G"),
                "LTE" | "LTE-CA" => ("4G", "4G"),
                "NR" => ("5G SA", "5G+"),
                _ => ("", ""),
            },
        }
    };
    let operator = plain(
        m["operator_name"].as_str().filter(|s| !s.is_empty())
            .or_else(|| m["operator"].as_str())
            .filter(|_| registered)
            .unwrap_or(""),
    );
    let voice = m["voice"] == true || sims.is_some_and(|s| s.iter().any(|c| c["voice"] == true));
    let calls_by = m["calls_by"].as_str().unwrap_or(if voice { "unknown" } else { "none" }).to_string();
    let sms = m["sms"] == true || sims.is_some_and(|s| s.iter().any(|c| c["sms"] == true));
    let ims = m["ims"].as_str().unwrap_or("off").to_string();
    let audio = status["audio"]["available"].as_bool().or_else(|| m["audio"].as_bool()).unwrap_or(false);
    let state = if !present {
        "no-modem"
    } else if !stage.is_empty() && stage != "running" {
        "starting"
    } else if radio == "off" {
        "off"
    } else {
        match sim.as_str() {
            "absent" => "no-sim",
            "pin" => "pin",
            "puk" => "puk",
            "network-locked" => "network-locked",
            "error" => "sim-error",
            "detected" | "unknown" if !registered => "starting",
            _ if registered => "registered",
            _ if registration == "denied" => "denied",
            _ => "searching",
        }
    }.to_string();
    Network {
        service: true, modem: present, stage, radio, sim, sim_pin, registration, state,
        network: network.into(), tech: tech.into(), operator, roaming, voice, calls_by, sms, ims, audio,
    }
}

fn request_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    let pid = std::process::id() as u64;
    let a = ns ^ seq.rotate_left(17);
    let b = pid.rotate_left(32) ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("{a:016x}{b:016x}")
}

fn parse_time_ms(text: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(text).map(|d| d.timestamp_millis()).unwrap_or_else(|_| now_ms())
}

// ------------------------------------------------------------ local store
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS calls (
        id INTEGER PRIMARY KEY,
        modem_id TEXT UNIQUE,
        number TEXT NOT NULL,
        incoming INTEGER NOT NULL,
        outcome TEXT NOT NULL,
        started_at INTEGER NOT NULL,
        seen INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE IF NOT EXISTS conversations (
        id INTEGER PRIMARY KEY,
        number TEXT NOT NULL,
        last_at INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE IF NOT EXISTS messages (
        id INTEGER PRIMARY KEY,
        conversation_id INTEGER NOT NULL,
        modem_id TEXT UNIQUE,
        request_id TEXT UNIQUE,
        outgoing INTEGER NOT NULL,
        body TEXT NOT NULL,
        at INTEGER NOT NULL,
        state TEXT NOT NULL,
        read INTEGER NOT NULL DEFAULT 0
    );
";

fn db_path(data_dir: &Path) -> PathBuf { data_dir.join("azulejo").join("phone.db") }

fn open_read(data_dir: &Path) -> Option<rusqlite::Connection> {
    let file = db_path(data_dir);
    if !file.is_file() { return None }
    let con = rusqlite::Connection::open_with_flags(&file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let _ = con.busy_timeout(Duration::from_secs(2));
    Some(con)
}

fn open_write(data_dir: &Path) -> rusqlite::Result<rusqlite::Connection> {
    let file = db_path(data_dir);
    if let Some(dir) = file.parent() { let _ = fs::create_dir_all(dir); }
    let con = rusqlite::Connection::open(&file)?;
    con.busy_timeout(Duration::from_secs(2))?;
    let _ = con.pragma_update(None, "journal_mode", "WAL");
    con.execute_batch(SCHEMA)?;
    Ok(con)
}

/// All of `f` or nothing, with no other program in between.
fn whole<T>(con: &rusqlite::Connection, f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>) -> Option<T> {
    con.execute_batch("BEGIN IMMEDIATE").ok()?;
    match f(con).and_then(|v| con.execute_batch("COMMIT").map(|()| v)) {
        Ok(v) => Some(v),
        Err(_) => { let _ = con.execute_batch("ROLLBACK"); None }
    }
}

const PHONE: &str = "azulejo.phone";
const MESSAGES: &str = "azulejo.messages";
fn text_tag(id: i64) -> String { format!("text/{id}") }
fn missed_tag(id: i64) -> String { format!("missed/{id}") }
fn ids(con: &rusqlite::Connection, query: &str, with: &[&dyn rusqlite::ToSql]) -> Vec<i64> {
    con.prepare(query).and_then(|mut q| q.query_map(with, |r| r.get(0)).map(|rows| rows.filter_map(Result::ok).collect())).unwrap_or_default()
}

fn find_or_create_conversation(con: &rusqlite::Connection, number: &str, at: i64) -> rusqlite::Result<i64> {
    let mut q = con.prepare("SELECT id, number FROM conversations")?;
    let existing = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .filter_map(Result::ok)
        .find(|(_, n)| same_number(n, number))
        .map(|(id, _)| id);
    if let Some(id) = existing {
        con.execute("UPDATE conversations SET last_at = max(last_at, ?) WHERE id = ?", rusqlite::params![at, id])?;
        return Ok(id);
    }
    con.execute("INSERT INTO conversations (number, last_at) VALUES (?, ?)", rusqlite::params![number, at])?;
    Ok(con.last_insert_rowid())
}

// --------------------------------------------------- azulejo-modemd socket
fn read_state_file(dir: &Path) -> Option<Value> {
    fs::read_to_string(dir.join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok())
}

impl Phone {
    /// `simulate`: made-up people and a pretend modem.
    pub fn start(simulate: bool) -> Self {
        if simulate { Self::start_simulated() } else { Self::connect(modem_dir(), paths::data()) }
    }

    fn start_simulated() -> Self {
        let (texts, jobs) = mpsc::channel::<Job>();
        thread::spawn(move || jobs.into_iter().for_each(|job| job()));
        let inner = Arc::new(Inner {
            modem_dir: PathBuf::new(),
            data_dir: paths::data(),
            calls: Default::default(),
            seen_calls: Default::default(),
            deleted_calls: Default::default(),
            ingested_sms: Default::default(),
            network: Mutex::new(Network {
                service: true, modem: true, stage: "running".into(), radio: "on".into(),
                sim: "ready".into(), sim_pin: false, registration: "home".into(), state: "registered".into(),
                network: "5G SA".into(), tech: "5G+".into(), operator: String::new(), roaming: false,
                voice: true, calls_by: "vonr".into(), sms: true, ims: "registered".into(), audio: true,
            }),
            contacts: Default::default(),
            listener: Default::default(),
            fake: Some(Mutex::new(Fake::new())),
            texts,
        });
        Phone(inner)
    }

    /// Connects to an `azulejo-modemd` run folder and local data folder.
    pub fn connect(modem_dir: PathBuf, data_dir: PathBuf) -> Self {
        let (texts, jobs) = mpsc::channel::<Job>();
        // One at a time, so texts leave in the order they were written.
        thread::spawn(move || jobs.into_iter().for_each(|job| job()));
        let initial = read_state_file(&modem_dir).map(|v| parse_network(&v)).unwrap_or_default();
        let inner = Arc::new(Inner {
            modem_dir,
            data_dir,
            calls: Default::default(),
            seen_calls: Default::default(),
            deleted_calls: Default::default(),
            ingested_sms: Default::default(),
            network: Mutex::new(initial),
            contacts: Default::default(),
            listener: Default::default(),
            fake: None,
            texts,
        });
        watch_modem(&inner);
        watch_store(&inner);
        Phone(inner)
    }

    /// Called from any thread, after something changed.
    pub fn listen(&self, f: impl Fn(Event) + Send + Sync + 'static) { *self.0.listener.lock().unwrap() = Some(Arc::new(f)); }

    // ------------------------------------------------------------- calls
    pub fn calls(&self) -> Vec<Call> {
        let calls = self.0.calls.lock().unwrap().calls.clone();
        calls.into_iter().filter(|c| c.state != "terminated").map(|mut c| {
            if c.name.is_empty() { c.name = self.name(&c.number); }
            c
        }).collect()
    }
    pub fn muted(&self) -> bool { self.0.calls.lock().unwrap().muted }
    pub fn speaker(&self) -> bool { self.0.calls.lock().unwrap().speaker }
    pub fn network(&self) -> Network { self.0.network.lock().unwrap().clone() }

    /// Says whether the call was tried. Emergency numbers are refused.
    pub fn dial(&self, number: &str) -> bool {
        let n = digits(number);
        if emergency(number) {
            self.0.emit(Event::Failed(emergency_text()));
            return false;
        }
        if n.is_empty() { return false }
        if self.0.fake.is_some() {
            self.fake_dial(&n);
        } else {
            self.ask_call(json!({ "action": "dial", "number": n }), 60);
        }
        true
    }
    pub fn answer(&self, id: &str) {
        if self.0.fake.is_some() { self.fake_connect() }
        else { self.ask_call(json!({ "action": "accept", "id": id }), 15) }
    }
    pub fn decline(&self, id: &str) {
        if self.0.fake.is_some() {
            self.fake_end();
        } else {
            let started = {
                let mut seen = self.0.seen_calls.lock().unwrap();
                let call = seen.entry(id.to_string()).or_default();
                call.declined = true;
                call.started_ms
            };
            // At once: another program that follows the calls would take it for a missed one.
            let number = self.0.calls.lock().unwrap().calls.iter().find(|c| c.id == id && c.direction == "incoming").map(|c| c.number.clone());
            if let (Some(number), Ok(con)) = (number, open_write(&self.0.data_dir)) {
                let at = if started > 0 { started } else { now_ms() };
                let _ = con.execute("INSERT OR IGNORE INTO calls (modem_id, number, incoming, outcome, started_at) VALUES (?, ?, 1, 'rejected', ?)", rusqlite::params![id, number, at]);
            }
            self.ask_call(json!({ "action": "hangup", "id": id }), 15);
        }
    }
    pub fn hangup(&self, id: &str) {
        if self.0.fake.is_some() { self.fake_end() }
        else { self.ask_call(json!({ "action": "hangup", "id": id }), 15) }
    }
    pub fn tones(&self, id: &str, keys: &str) {
        if self.0.fake.is_none() { self.ask_call(json!({ "action": "dtmf", "id": id, "keys": keys }), 10) }
    }
    pub fn set_muted(&self, on: bool) {
        if self.0.fake.is_some() { self.fake_state(|c| c.muted = on) }
        else { self.ask_call(json!({ "action": "audio", "what": "mute", "value": if on { "on" } else { "off" } }), 10) }
    }
    pub fn set_speaker(&self, on: bool) {
        if self.0.fake.is_some() { self.fake_state(|c| c.speaker = on) }
        else { self.ask_call(json!({ "action": "audio", "what": "speaker", "value": if on { "on" } else { "off" } }), 10) }
    }
    pub fn missed_seen(&self) {
        if self.0.fake.is_some() { return }
        if db_path(&self.0.data_dir).is_file() {
            if let Ok(con) = open_write(&self.0.data_dir) {
                let missed = ids(&con, "SELECT id FROM calls WHERE seen = 0 AND outcome = 'missed'", &[]);
                let _ = con.execute("UPDATE calls SET seen = 1 WHERE seen = 0", []);
                Notifications::open(PHONE).dismiss_all(missed.into_iter().map(missed_tag));
            }
        }
    }

    pub fn log(&self) -> Vec<Logged> {
        let mut rows = match &self.0.fake {
            Some(f) => f.lock().unwrap().log.clone(),
            None => open_read(&self.0.data_dir).and_then(|con| {
                let mut q = con.prepare("SELECT number, incoming, outcome, started_at FROM calls ORDER BY started_at DESC, id DESC LIMIT 200").ok()?;
                let list = q.query_map([], |r| Ok(Logged {
                    name: String::new(), number: r.get(0)?, incoming: r.get::<_, i64>(1)? != 0, outcome: r.get(2)?, at: r.get(3)?,
                })).ok()?.filter_map(Result::ok).collect();
                Some(list)
            }).unwrap_or_default(),
        };
        for r in &mut rows { r.name = self.name(&r.number); }
        rows
    }

    // ---------------------------------------------------- people and texts
    pub fn contacts(&self) -> Vec<Contact> {
        self.0.contacts.lock().unwrap().get_or_insert_with(|| match &self.0.fake {
            Some(f) => f.lock().unwrap().people.clone(),
            None => read_contacts(&self.0.data_dir.join("contacts")),
        }).clone()
    }
    /// The contact with this number, or nothing.
    pub fn name(&self, number: &str) -> String {
        if number.is_empty() { return String::new() }
        self.contacts().into_iter().find(|c| same_number(&c.number, number)).map(|c| c.name).unwrap_or_default()
    }

    pub fn conversations(&self) -> Vec<Conversation> {
        let mut rows = match &self.0.fake {
            Some(f) => f.lock().unwrap().conversations(),
            None => open_read(&self.0.data_dir).and_then(|con| {
                let mut q = con.prepare("
                    SELECT c.id, c.number,
                      coalesce((SELECT m.body FROM messages m WHERE m.conversation_id = c.id ORDER BY m.at DESC, m.id DESC LIMIT 1), ''),
                      c.last_at,
                      (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id AND m.outgoing = 0 AND m.read = 0)
                    FROM conversations c WHERE c.last_at > 0 ORDER BY c.last_at DESC LIMIT 200").ok()?;
                let list = q.query_map([], |r| Ok(Conversation {
                    id: r.get(0)?, name: String::new(), number: r.get(1)?, people: 1, body: r.get(2)?, at: r.get(3)?, unread: r.get(4)?,
                })).ok()?.filter_map(Result::ok).collect();
                Some(list)
            }).unwrap_or_default(),
        };
        for r in &mut rows {
            if r.name.is_empty() { r.name = self.name(&r.number); }
            if r.name.is_empty() { r.name = r.number.clone(); }
        }
        rows
    }
    pub fn thread(&self, conversation: i64) -> Vec<Message> {
        match &self.0.fake {
            Some(f) => f.lock().unwrap().threads.iter().find(|t| t.id == conversation).map(|t| t.messages.clone()).unwrap_or_default(),
            None => open_read(&self.0.data_dir).and_then(|con| {
                let mut q = con.prepare("SELECT * FROM (SELECT id, outgoing, body, at, state FROM messages
                    WHERE conversation_id = ? ORDER BY at DESC, id DESC LIMIT 300) ORDER BY at, id").ok()?;
                let list = q.query_map([conversation], |r| Ok(Message {
                    id: r.get(0)?, outgoing: r.get::<_, i64>(1)? != 0, body: r.get(2)?, at: r.get(3)?, state: r.get(4)?,
                })).ok()?.filter_map(Result::ok).collect();
                Some(list)
            }).unwrap_or_default(),
        }
    }
    pub fn mark_read(&self, conversation: i64) {
        match &self.0.fake {
            Some(f) => {
                f.lock().unwrap().threads.iter_mut().filter(|t| t.id == conversation).for_each(|t| t.unread = 0);
                self.0.emit(Event::Data);
            }
            None => {
                if let Ok(con) = open_write(&self.0.data_dir) {
                    let unread = ids(&con, "SELECT id FROM messages WHERE conversation_id = ? AND outgoing = 0 AND read = 0", &[&conversation]);
                    Notifications::open(MESSAGES).dismiss_all(unread.into_iter().map(text_tag));
                    if con.execute("UPDATE messages SET read = 1 WHERE conversation_id = ? AND outgoing = 0 AND read = 0", [conversation]).unwrap_or(0) > 0 {
                        self.0.emit(Event::Data);
                    }
                }
            }
        }
    }
    /// Says whether the text was handed over. A failure later comes as an event.
    pub fn send_text(&self, number: &str, text: &str) -> bool {
        let n = digits(number);
        if n.is_empty() || text.trim().is_empty() { return false }
        if emergency(number) {
            self.0.emit(Event::Failed(emergency_text()));
            return false;
        }
        match &self.0.fake {
            Some(f) => {
                f.lock().unwrap().send(&n, text);
                self.0.emit(Event::Data);
            }
            None => self.queue_sms(n, text.to_string()),
        }
        true
    }
    pub fn reply(&self, conversation: i64, text: &str) -> bool {
        if text.trim().is_empty() { return false }
        let Some(number) = self.conversations().into_iter().find(|c| c.id == conversation).map(|c| c.number) else { return false };
        if emergency(&number) {
            self.0.emit(Event::Failed(emergency_text()));
            return false;
        }
        match &self.0.fake {
            Some(f) => {
                f.lock().unwrap().reply(conversation, text);
                self.0.emit(Event::Data);
            }
            None => self.queue_sms(digits(&number), text.to_string()),
        }
        true
    }

    // --------------------------------------------------- azulejo-modemd jobs
    fn ask_call(&self, request: Value, timeout: u64) {
        let inner = self.0.clone();
        // Its own thread: hanging up must not wait for a slow dial.
        thread::spawn(move || {
            if let Err(err) = talk(&inner.modem_dir, &request, timeout) {
                inner.emit(Event::Failed(inner.translate_error(&err, true)));
            }
        });
    }

    fn queue_sms(&self, number: String, text: String) {
        let req_id = request_id();
        let at = now_ms();
        if let Ok(con) = open_write(&self.0.data_dir) {
            let kept = whole(&con, |con| {
                let conv = find_or_create_conversation(con, &number, at)?;
                con.execute(
                    "INSERT INTO messages (conversation_id, request_id, outgoing, body, at, state, read) VALUES (?, ?, 1, ?, ?, 'sending', 1)",
                    rusqlite::params![conv, req_id, text, at],
                )
            });
            if kept.is_some() { self.0.emit(Event::Data) }
        }
        let inner = Arc::downgrade(&self.0);
        let _ = self.0.texts.send(Box::new(move || {
            let Some(i) = inner.upgrade() else { return };
            let res = talk(&i.modem_dir, &json!({ "action": "sms-send", "number": number, "text": text, "request_id": req_id }), 60);
            let (state, failed) = match res {
                Ok(v) => {
                    let st = v["state"].as_str().unwrap_or("unknown").to_string();
                    let err = v["error"].as_str().unwrap_or("");
                    let msg = if st == "sent" { None } else { Some(i.translate_error(err, false)) };
                    (st, msg)
                }
                Err(err) => ("failed".into(), Some(i.translate_error(&err, false))),
            };
            if let Ok(con) = open_write(&i.data_dir) {
                let _ = con.execute("UPDATE messages SET state = ? WHERE request_id = ?", rusqlite::params![state, req_id]);
            }
            i.emit(Event::Data);
            if let Some(why) = failed { i.emit(Event::Failed(why)) }
        }));
    }

    // ------------------------------------------------------ the simulator
    fn fake_state(&self, f: impl FnOnce(&mut Calls)) {
        f(&mut self.0.calls.lock().unwrap());
        self.0.emit(Event::Calls);
    }
    fn fake_call(&self, number: &str, direction: &str, state: &str) {
        let call = Call { id: "sim".into(), number: number.into(), direction: direction.into(), state: state.into(), started_ms: now_ms(), ..Default::default() };
        self.fake_state(|c| c.calls = vec![call]);
    }
    fn fake_dial(&self, number: &str) {
        self.fake_call(number, "outgoing", "ringing-out");
        let me = self.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(1200));
            me.fake_connect();
        });
    }
    /// Simulator only: a call comes in.
    pub fn simulate_ring(&self) { if self.0.fake.is_some() { self.fake_call("+351900000002", "incoming", "ringing-in") } }
    fn fake_connect(&self) {
        self.fake_state(|c| for call in &mut c.calls {
            call.state = "active".into();
            call.answered_ms = now_ms();
        });
    }
    fn fake_end(&self) {
        let ended = std::mem::take(&mut *self.0.calls.lock().unwrap()).calls;
        if let Some(f) = &self.0.fake {
            for c in ended {
                let incoming = c.direction == "incoming";
                let outcome = if c.answered_ms > 0 { "answered" } else if incoming { "rejected" } else { "unanswered" };
                f.lock().unwrap().log.insert(0, Logged { name: String::new(), number: c.number, incoming, outcome: outcome.into(), at: c.started_ms });
            }
        }
        self.0.emit(Event::Calls);
        self.0.emit(Event::Data);
    }
}

impl Inner {
    fn emit(&self, e: Event) {
        let listener = self.listener.lock().unwrap().clone();
        if let Some(f) = listener { f(e) }
    }

    fn translate_error(&self, raw: &str, for_calls: bool) -> String {
        match raw {
            NO_SERVICE => tr("The modem service isn't running."),
            "Emergency calls are not possible with this phone yet" | "Messages to emergency numbers are not possible with this phone yet" => emergency_text(),
            "Enter a phone number" => tr("Invalid number"),
            "Short numbers can't be called yet" => tr("Short numbers can't be called yet"),
            "End the current call before placing another" => tr("End the current call before placing another"),
            "Cellular service is not registered yet" => {
                let n = self.network.lock().unwrap().clone();
                let specific = if for_calls { n.call_problem() } else { n.sms_problem() };
                if !specific.is_empty() { specific } else { tr("Cellular service isn't ready yet") }
            }
            "The carrier rejected the call" => tr("The carrier rejected the call"),
            "Call setup is uncertain; checking the modem" => tr("The call didn't go through; try again"),
            "This call is no longer available" => tr("The call has already ended"),
            "Call is not ringing" => tr("The call is no longer ringing"),
            "Call waiting is not supported yet" => tr("Call waiting isn't supported yet"),
            "Touch tones require an active call" => tr("Touch tones only work during a call"),
            "Invalid touch tones" => tr("Invalid touch tones"),
            "Calls have no sound yet" => tr("Calls have no sound yet"),
            "Enter a message of 1 to 1600 characters" => tr("The message is too long"),
            "The carrier rejected this message" => tr("The carrier rejected this message"),
            "Some message parts were sent; check with the recipient before sending again" => tr("Part of the message was sent; check before trying again"),
            "Delivery uncertain; check with the recipient before sending again" => tr("It's not clear if the message was sent"),
            "" => tr("It wasn't possible"),
            other => tr("It wasn't possible ({})").replace("{}", other),
        }
    }

    fn apply_status(&self, status: &Value, whole: bool) {
        let net = parse_network(status);
        let net_changed = {
            let mut cur = self.network.lock().unwrap();
            let diff = *cur != net;
            *cur = net;
            diff
        };
        if net_changed { self.emit(Event::Network) }
        if !whole { return }

        // Calls and audio state (only present with IDs and numbers on the socket).
        let mut live = Vec::new();
        let mut ended_to_save = Vec::new();
        if let Some(arr) = status["calls"].as_array() {
            let mut seen = self.seen_calls.lock().unwrap();
            for c in arr {
                let Some(id) = c["id"].as_str().filter(|s| !s.is_empty()) else { continue };
                let number = c["number"].as_str().unwrap_or("").to_string();
                let direction = c["direction"].as_str().unwrap_or("").to_string();
                let state = c["state"].as_str().unwrap_or("").to_string();
                let since_ms = c["since"].as_i64().map(|s| s * 1000).filter(|t| *t > 0).unwrap_or_else(now_ms);
                let entry = seen.entry(id.to_string()).or_insert(SeenCall { started_ms: since_ms, answered_ms: 0, declined: false });
                if state == "active" && entry.answered_ms == 0 { entry.answered_ms = since_ms }
                if state == "terminated" {
                    let incoming = direction == "incoming";
                    let outcome = if entry.answered_ms > 0 { "answered" } else if incoming && entry.declined { "rejected" } else if incoming { "missed" } else { "unanswered" };
                    ended_to_save.push((id.to_string(), number, incoming, outcome.to_string(), entry.started_ms));
                } else {
                    live.push(Call {
                        id: id.to_string(), number, name: String::new(), direction, state,
                        started_ms: entry.started_ms, answered_ms: entry.answered_ms,
                    });
                }
            }
        }
        let muted = status["audio"]["mute"] == true;
        let speaker = status["audio"]["speaker"] == true;
        let calls_changed = {
            let mut cur = self.calls.lock().unwrap();
            let diff = cur.calls != live || cur.muted != muted || cur.speaker != speaker;
            cur.calls = live;
            cur.muted = muted;
            cur.speaker = speaker;
            diff
        };
        if calls_changed { self.emit(Event::Calls) }

        // Persist ended calls and ask azulejo-modemd to drop them.
        if !ended_to_save.is_empty() {
            let mut added = false;
            let mut to_delete = Vec::new();
            for (id, number, incoming, outcome, started_at) in ended_to_save {
                let fresh = self.deleted_calls.lock().unwrap().insert(id.clone());
                if !fresh { continue }
                if let Ok(con) = open_write(&self.data_dir) {
                    if con.execute(
                        "INSERT OR IGNORE INTO calls (modem_id, number, incoming, outcome, started_at) VALUES (?, ?, ?, ?, ?)",
                        rusqlite::params![id, number, incoming as i64, outcome, started_at],
                    ).unwrap_or(0) > 0 {
                        added = true;
                        if outcome == "missed" { self.tell(PHONE, missed_tag(con.last_insert_rowid()), &number, tr("Missed call"), Kind::Call) }
                    }
                    to_delete.push(id);
                }
            }
            if added { self.emit(Event::Data) }
            if !to_delete.is_empty() {
                let dir = self.modem_dir.clone();
                thread::spawn(move || for id in to_delete {
                    let _ = talk(&dir, &json!({ "action": "delete-call", "id": id }), 5);
                });
            }
        }

        // Ingest newly received SMS from azulejo-modemd.
        let need_sms = status["sms"]["received"].as_array().is_some_and(|ids| {
            let done = self.ingested_sms.lock().unwrap();
            ids.iter().filter_map(Value::as_str).any(|id| !done.contains(id))
        });
        if need_sms { self.ingest_sms() }
    }

    /// A notification from somebody, by name when they are a contact.
    fn tell(&self, app: &str, tag: String, number: &str, text: String, kind: Kind) {
        let known = self.contacts.lock().unwrap().get_or_insert_with(|| read_contacts(&self.data_dir.join("contacts")))
            .iter().find(|c| !number.is_empty() && same_number(&c.number, number)).map(|c| c.name.clone());
        let title = known.unwrap_or_else(|| if number.is_empty() { tr("Private number") } else { number.into() });
        Notifications::open(app).post(Notification { tag, title, text, kind, ..Default::default() });
    }

    fn ingest_sms(&self) {
        let Ok(list) = talk(&self.modem_dir, &json!({ "action": "sms-list" }), 10) else { return };
        let Some(items) = list.as_array() else { return };
        let mut added = false;
        let mut to_delete = Vec::new();
        for item in items {
            let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) else { continue };
            let number = item["number"].as_str().unwrap_or("");
            let text = item["text"].as_str().unwrap_or("");
            let at = item["timestamp"].as_str().map(parse_time_ms).unwrap_or_else(now_ms);
            if let Ok(con) = open_write(&self.data_dir) {
                // Only the program that kept it tells the owner, so it's told once.
                let new = whole(&con, |con| {
                    let conv = find_or_create_conversation(con, number, at)?;
                    let n = con.execute(
                        "INSERT OR IGNORE INTO messages (conversation_id, modem_id, outgoing, body, at, state, read) VALUES (?, ?, 0, ?, ?, 'received', 0)",
                        rusqlite::params![conv, id, text, at],
                    )?;
                    Ok((n > 0).then(|| con.last_insert_rowid()))
                });
                if let Some(new) = new {
                    if let Some(row) = new {
                        added = true;
                        self.tell(MESSAGES, text_tag(row), number, text.to_string(), Kind::Message);
                    }
                    self.ingested_sms.lock().unwrap().insert(id.to_string());
                    to_delete.push(id.to_string());
                }
            }
        }
        if added { self.emit(Event::Data) }
        for id in to_delete {
            let _ = talk(&self.modem_dir, &json!({ "action": "sms-delete", "id": id }), 5);
        }
    }

    fn set_offline(&self) {
        let net_changed = {
            let mut cur = self.network.lock().unwrap();
            let off = Network::default();
            let diff = *cur != off;
            *cur = off;
            diff
        };
        let calls_changed = {
            let mut cur = self.calls.lock().unwrap();
            let diff = !cur.calls.is_empty();
            cur.calls.clear();
            diff
        };
        if net_changed { self.emit(Event::Network) }
        if calls_changed { self.emit(Event::Calls) }
    }
}

/// Follows azulejo-modemd over its Unix socket (`subscribe`), falling back to
/// `state.json` when the socket isn't available.
fn watch_modem(inner: &Arc<Inner>) {
    let weak = Arc::downgrade(inner);
    thread::spawn(move || {
        while let Some(i) = weak.upgrade() {
            #[cfg(unix)]
            if subscribe_loop(&i) {
                drop(i);
                if weak.strong_count() == 0 { return }
                thread::sleep(Duration::from_millis(250));
                continue;
            }
            // Socket unavailable: read state.json if present, or mark service off.
            match read_state_file(&i.modem_dir) {
                Some(v) => i.apply_status(&v, false),
                None => i.set_offline(),
            }
            drop(i);
            for _ in 0..4 {
                if weak.strong_count() == 0 { return }
                thread::sleep(Duration::from_millis(250));
            }
        }
    });
}

#[cfg(unix)]
fn subscribe_loop(inner: &Arc<Inner>) -> bool {
    use std::{io::{self, BufRead, BufReader, Write}, os::unix::net::UnixStream};
    let Ok(mut stream) = UnixStream::connect(inner.modem_dir.join("socket")) else { return false };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    if stream.write_all(b"{\"action\":\"subscribe\"}\n").is_err() { return false }
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 { return false }
    let Ok(ack) = serde_json::from_str::<Value>(&line) else { return false };
    if ack["ok"] != true { return false }
    // Short read timeout so the thread exits promptly once all Phone handles drop.
    let _ = reader.get_ref().set_read_timeout(Some(Duration::from_millis(250)));
    line.clear();
    loop {
        if Arc::strong_count(inner) <= 1 { return true }
        match reader.read_line(&mut line) {
            Ok(0) => return true,
            Ok(_) => {
                if !line.ends_with('\n') { continue }
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if v["event"] == "status" { inner.apply_status(&v["status"], true) }
                }
                line.clear();
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => continue,
            Err(_) => return true,
        }
    }
}

/// Watches the local database so another app's changes appear too.
fn watch_store(inner: &Arc<Inner>) {
    let weak = Arc::downgrade(inner);
    let data = inner.data_dir.clone();
    let stamp = move || (fs::metadata(data.join("contacts/azulejo")).and_then(|m| m.modified()).ok(),
        ["phone.db", "phone.db-wal"]
        .map(|f| fs::metadata(data.join("azulejo").join(f)).ok().map(|m| (m.modified().ok(), m.len()))));
    thread::spawn(move || {
        let mut last = stamp();
        loop {
            for _ in 0..8 {
                if weak.strong_count() == 0 { return }
                thread::sleep(Duration::from_millis(250));
            }
            let Some(i) = weak.upgrade() else { return };
            let now = stamp();
            if now != last {
                last = now;
                *i.contacts.lock().unwrap() = None;
                i.emit(Event::Data);
            }
        }
    });
}

struct Thread { id: i64, number: String, unread: i64, messages: Vec<Message> }
struct Fake { people: Vec<Contact>, log: Vec<Logged>, threads: Vec<Thread>, next: i64 }

impl Fake {
    fn new() -> Self {
        let now = now_ms();
        let person = |name: String, n: u8| Contact { name, number: format!("+351 900 000 00{n}") };
        let text = |id, outgoing, body: String, ago| Message { id, outgoing, body, at: now - ago, state: if outgoing { "sent" } else { "received" }.into() };
        let call = |n: u8, incoming, outcome: &str, ago| Logged { name: String::new(), number: format!("+35190000000{n}"), incoming, outcome: outcome.into(), at: now - ago };
        Fake {
            people: vec![person(tr("Ana (example)"), 1), person(tr("Mum (example)"), 2), person(tr("Rui (example)"), 3)],
            log: vec![call(2, true, "missed", 600_000), call(1, false, "answered", 7_200_000)],
            threads: vec![
                Thread { id: 1, number: "+351900000001".into(), unread: 1, messages: vec![
                    text(1, true, tr("I've tried AzulejoOS"), 500_000), text(2, false, tr("Does it have live tiles?"), 400_000)] },
                Thread { id: 2, number: "+351900000003".into(), unread: 0, messages: vec![text(3, false, tr("See you tomorrow!"), 90_000_000)] },
            ],
            next: 4,
        }
    }
    fn conversations(&self) -> Vec<Conversation> {
        let mut rows: Vec<_> = self.threads.iter().filter_map(|t| t.messages.last().map(|m| Conversation {
            id: t.id, name: String::new(), number: t.number.clone(), people: 1, body: m.body.clone(), at: m.at, unread: t.unread,
        })).collect();
        rows.sort_by_key(|r| -r.at);
        rows
    }
    fn send(&mut self, number: &str, text: &str) {
        let id = self.threads.iter().find(|t| same_number(&t.number, number)).map(|t| t.id).unwrap_or_else(|| {
            let id = self.threads.len() as i64 + 1;
            self.threads.push(Thread { id, number: number.into(), unread: 0, messages: vec![] });
            id
        });
        self.reply(id, text);
    }
    fn reply(&mut self, conversation: i64, text: &str) {
        let id = self.next;
        self.next += 1;
        if let Some(t) = self.threads.iter_mut().find(|t| t.id == conversation) {
            t.messages.push(Message { id, outgoing: true, body: text.into(), at: now_ms(), state: "sent".into() });
        }
    }
}
