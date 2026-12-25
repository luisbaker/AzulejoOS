// SPDX-License-Identifier: MIT
//! Calls, texts, contacts and the SIM.
//!
//! On the phone this talks to omatel-agent (org.omamobile.Phone1 and
//! Messages1), which owns the modem's calls and the stores; the stores are
//! only read here. The simulator stands in on a PC: it places no call and
//! sends no text.

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::{mpsc, Arc, Mutex, Weak},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;

use crate::{lang::tr, paths};

const EMERGENCY: [&str; 10] = ["112", "911", "999", "000", "110", "118", "119", "08", "115", "117"];
/// The base can't place these calls, so nobody may be left waiting for one.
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

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Calls { calls: Vec<Call>, muted: bool, route: String }

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Network { pub modem: bool, pub state: String, pub tech: String, pub roaming: bool }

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

struct Inner {
    calls: Mutex<Calls>,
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

/// Whether this is an emergency number, which the base can't call.
/// However it is written: "+112", "112#", with a prefix that hides the
/// caller ("#31#112"), or with tones to send after it ("112,1").
pub fn emergency(number: &str) -> bool {
    let n = digits(number.split([',', ';', 'p', 'P', 'w', 'W']).next().unwrap_or(""));
    let n = n.trim_end_matches(['*', '#']);
    EMERGENCY.contains(&n.rsplit(['*', '#']).next().unwrap_or("").trim_start_matches('+'))
}

/// One row per number, from folders of vCards.
pub fn read_contacts(base: &Path) -> Vec<Contact> {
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
                rows.extend(numbers.drain(..).filter(|n| !n.is_empty()).map(|number| Contact {
                    name: if name.is_empty() { number.clone() } else { name.clone() }, number,
                }));
                name.clear();
            }
        }
    }
    rows.sort_by_key(|c| (c.name.to_lowercase(), c.number.clone()));
    rows
}

/// Rows of a read-only query; none while the store doesn't exist.
fn query<T>(db: &str, sql: &str, args: impl rusqlite::Params, row: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> Vec<T> {
    let file = paths::data().join("omatel").join(db);
    if !file.is_file() {
        return Vec::new();
    }
    let read = || -> rusqlite::Result<Vec<T>> {
        let con = rusqlite::Connection::open_with_flags(&file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        con.busy_timeout(Duration::from_secs(2))?;
        let mut q = con.prepare(sql)?;
        let rows = q.query_map(args, row)?.collect();
        rows
    };
    read().unwrap_or_else(|e| {
        eprintln!("azulejo: {db}: {e}");
        Vec::new()
    })
}

impl Phone {
    /// `simulate`: made-up people and a pretend modem.
    pub fn start(simulate: bool) -> Self {
        let (texts, jobs) = mpsc::channel::<Job>();
        // One at a time, so texts leave in the order they were written.
        thread::spawn(move || jobs.into_iter().for_each(|job| job()));
        let inner = Arc::new(Inner {
            calls: Default::default(), network: Default::default(), contacts: Default::default(), listener: Default::default(),
            fake: simulate.then(|| Mutex::new(Fake::new())), texts,
        });
        if simulate {
            *inner.network.lock().unwrap() = Network { modem: true, state: "registered".into(), tech: "5G".into(), roaming: false };
        } else {
            follow(&inner, &["omamobile-call-watch", "--observe"], |i, line| {
                if let Ok(v) = serde_json::from_str(line) {
                    *i.calls.lock().unwrap() = v;
                    i.emit(Event::Calls);
                }
            });
            follow(&inner, &["omamobile-cell-watch"], |i, line| {
                if let Ok(v) = serde_json::from_str(line) {
                    *i.network.lock().unwrap() = v;
                    i.emit(Event::Network);
                }
            });
            watch_stores(&inner);
        }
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
    pub fn speaker(&self) -> bool { self.0.calls.lock().unwrap().route == "speaker" }
    pub fn network(&self) -> Network { self.0.network.lock().unwrap().clone() }

    /// Says whether the call was tried. Emergency numbers are refused.
    pub fn dial(&self, number: &str) -> bool {
        let n = digits(number);
        if emergency(number) {
            self.0.emit(Event::Failed(emergency_text()));
            return false;
        }
        if n.is_empty() {
            return false;
        }
        if self.0.fake.is_some() { self.fake_dial(&n) } else { self.phone1("Dial", (n,)) }
        true
    }
    pub fn answer(&self, id: &str) { if self.0.fake.is_some() { self.fake_connect() } else { self.phone1("Answer", (id.to_string(),)) } }
    pub fn decline(&self, id: &str) { if self.0.fake.is_some() { self.fake_end() } else { self.phone1("Decline", (id.to_string(),)) } }
    pub fn hangup(&self, id: &str) { if self.0.fake.is_some() { self.fake_end() } else { self.phone1("Hangup", (id.to_string(),)) } }
    pub fn tones(&self, id: &str, keys: &str) { if self.0.fake.is_none() { self.phone1("SendDtmf", (id.to_string(), keys.to_string())) } }
    pub fn set_muted(&self, on: bool) { if self.0.fake.is_some() { self.fake_state(|c| c.muted = on) } else { self.phone1("SetMute", (on,)) } }
    pub fn set_speaker(&self, on: bool) {
        let route = if on { "speaker" } else { "earpiece" };
        if self.0.fake.is_some() { self.fake_state(|c| c.route = route.into()) } else { self.phone1("SetRoute", (route.to_string(),)) }
    }
    pub fn missed_seen(&self) { if self.0.fake.is_none() { self.phone1("MarkMissedSeen", ()) } }

    pub fn log(&self) -> Vec<Logged> {
        let mut rows = match &self.0.fake {
            Some(f) => f.lock().unwrap().log.clone(),
            None => query("calls.db", "SELECT coalesce(raw_number, ''), direction, outcome, started_at FROM calls ORDER BY started_at DESC LIMIT 200", [], |r| {
                Ok(Logged { name: String::new(), number: r.get(0)?, incoming: r.get::<_, String>(1)? == "in", outcome: r.get(2)?, at: r.get(3)? })
            }),
        };
        for r in &mut rows { r.name = self.name(&r.number); }
        rows
    }

    // ---------------------------------------------------- people and texts
    pub fn contacts(&self) -> Vec<Contact> {
        self.0.contacts.lock().unwrap().get_or_insert_with(|| match &self.0.fake {
            Some(f) => f.lock().unwrap().people.clone(),
            None => read_contacts(&paths::data().join("contacts")),
        }).clone()
    }
    /// The contact with this number, or nothing.
    pub fn name(&self, number: &str) -> String {
        if number.is_empty() { return String::new(); }
        self.contacts().into_iter().find(|c| same_number(&c.number, number)).map(|c| c.name).unwrap_or_default()
    }

    pub fn conversations(&self) -> Vec<Conversation> {
        let mut rows = match &self.0.fake {
            Some(f) => f.lock().unwrap().conversations(),
            None => query("messages.db", "
                SELECT c.id, coalesce(c.title, ''),
                  coalesce((SELECT group_concat(p.raw_number, ', ') FROM participants p WHERE p.conversation_id = c.id), c.address, ''),
                  (SELECT count(*) FROM participants p WHERE p.conversation_id = c.id),
                  coalesce((SELECT m.body FROM messages m WHERE m.conversation_id = c.id ORDER BY m.at DESC, m.id DESC LIMIT 1), ''),
                  c.last_at,
                  (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id AND m.direction = 'in' AND m.read = 0)
                FROM conversations c WHERE c.archived = 0 AND c.last_at > 0 ORDER BY c.last_at DESC LIMIT 200", [], |r| {
                Ok(Conversation { id: r.get(0)?, name: r.get(1)?, number: r.get(2)?, people: r.get(3)?, body: r.get(4)?, at: r.get(5)?, unread: r.get(6)? })
            }),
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
            None => query("messages.db", "SELECT * FROM (SELECT id, direction, coalesce(body, ''), at, state FROM messages
                WHERE conversation_id = ? ORDER BY at DESC, id DESC LIMIT 300) ORDER BY at, id", [conversation], |r| {
                Ok(Message { id: r.get(0)?, outgoing: r.get::<_, String>(1)? == "out", body: r.get(2)?, at: r.get(3)?, state: r.get(4)? })
            }),
        }
    }
    pub fn mark_read(&self, conversation: i64) {
        match &self.0.fake {
            Some(f) => {
                f.lock().unwrap().threads.iter_mut().filter(|t| t.id == conversation).for_each(|t| t.unread = 0);
                self.0.emit(Event::Data);
            }
            None => self.messages1("MarkRead", (conversation,)),
        }
    }
    /// Says whether the text was handed over. A failure later comes as an event.
    pub fn send_text(&self, number: &str, text: &str) -> bool {
        let n = digits(number);
        if n.is_empty() || text.trim().is_empty() {
            return false;
        }
        if emergency(number) {
            self.0.emit(Event::Failed(emergency_text()));
            return false;
        }
        match &self.0.fake {
            Some(f) => {
                f.lock().unwrap().send(&n, text);
                self.0.emit(Event::Data);
            }
            None => self.messages1("Send", (n, text.to_string())),
        }
        true
    }
    pub fn reply(&self, conversation: i64, text: &str) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        if self.conversations().iter().any(|c| c.id == conversation && emergency(&c.number)) {
            self.0.emit(Event::Failed(emergency_text()));
            return false;
        }
        match &self.0.fake {
            Some(f) => {
                f.lock().unwrap().reply(conversation, text);
                self.0.emit(Event::Data);
            }
            None => self.messages1("SendToConversation", (conversation, text.to_string())),
        }
        true
    }

    // --------------------------------------------------- the phone's agent
    fn phone1<A: Args>(&self, method: &'static str, args: A) {
        let inner = self.0.clone();
        // Its own thread: hanging up must not wait for a slow dial.
        thread::spawn(move || inner.done(agent("Phone1", method, args)));
    }
    fn messages1<A: Args>(&self, method: &'static str, args: A) {
        let inner = Arc::downgrade(&self.0);
        let _ = self.0.texts.send(Box::new(move || {
            let r = agent("Messages1", method, args);
            if let Some(i) = inner.upgrade() { i.done(r) }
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
    fn done(&self, r: Result<(), String>) {
        self.emit(match r {
            Ok(()) => Event::Data,
            Err(kind) => Event::Failed(match kind.as_str() {
                "EmergencyUnsupported" => emergency_text(),
                "NoModem" => tr("No modem or no SIM"),
                "InvalidNumber" => tr("Invalid number"),
                "NoSuchCall" => tr("The call has already ended"),
                k => tr("It wasn't possible ({})").replace("{}", k),
            }),
        });
    }
}

#[cfg(target_os = "linux")]
trait Args: serde::Serialize + zbus::zvariant::DynamicType + Send + 'static {}
#[cfg(target_os = "linux")]
impl<T: serde::Serialize + zbus::zvariant::DynamicType + Send + 'static> Args for T {}
#[cfg(not(target_os = "linux"))]
trait Args: Send + 'static {}
#[cfg(not(target_os = "linux"))]
impl<T: Send + 'static> Args for T {}

/// Calls omatel-agent. The error is the last word of the D-Bus error's name.
#[cfg(target_os = "linux")]
fn agent<A: Args>(service: &str, method: &str, args: A) -> Result<(), String> {
    let name = format!("org.omamobile.{service}");
    let call = || -> zbus::Result<()> {
        let bus = zbus::blocking::connection::Builder::session()?.method_timeout(Duration::from_secs(30)).build()?;
        bus.call_method(Some(name.as_str()), format!("/{}", name.replace('.', "/")), Some(name.as_str()), method, &args)?;
        Ok(())
    };
    call().map_err(|e| match e {
        zbus::Error::MethodError(name, ..) => name.rsplit('.').next().unwrap_or("").to_string(),
        e => e.to_string(),
    })
}
#[cfg(not(target_os = "linux"))]
fn agent<A: Args>(_: &str, _: &str, _: A) -> Result<(), String> { Err("NoModem".into()) }

/// Runs a watcher, hands over each line, and starts it again when it ends.
fn follow(inner: &Arc<Inner>, argv: &'static [&'static str], handle: fn(&Inner, &str)) {
    let weak = Arc::downgrade(inner);
    thread::spawn(move || while weak.strong_count() > 0 {
        match Command::new(argv[0]).args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn() {
            Ok(mut child) => {
                for line in child.stdout.take().into_iter().flat_map(|out| BufReader::new(out).lines().map_while(Result::ok)) {
                    match weak.upgrade() { Some(i) => handle(&i, &line), None => break }
                }
                let _ = child.kill();
                let _ = child.wait();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return, // not this phone's base
            Err(e) => eprintln!("azulejo: {}: {e}", argv[0]),
        }
        thread::sleep(Duration::from_secs(5));
    });
}

/// The stores change under us: the agent writes them.
fn watch_stores(inner: &Arc<Inner>) {
    let weak: Weak<Inner> = Arc::downgrade(inner);
    let stamp = || ["calls.db", "calls.db-wal", "messages.db", "messages.db-wal"]
        .map(|f| fs::metadata(paths::data().join("omatel").join(f)).ok().map(|m| (m.modified().ok(), m.len())));
    thread::spawn(move || {
        let mut last = stamp();
        loop {
            thread::sleep(Duration::from_secs(2));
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
