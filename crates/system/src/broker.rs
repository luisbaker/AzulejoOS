// SPDX-License-Identifier: MIT
//! What runs, what is asked of the owner, and what each app gets. The owner's
//! answers are read again for every request, so taking one back counts at once.

use std::{collections::{BTreeMap, HashSet}, fs, io::{self, BufRead, BufReader, Write}, os::{fd::OwnedFd, unix::{fs::DirBuilderExt, net::{UnixListener, UnixStream}}}, path::PathBuf, sync::{Condvar, Mutex, MutexGuard}, time::{Duration, Instant}};

use azulejo::{packages, paths, permissions::{Answers, Permission, State}, phone, Tile};
use rustix::{event::{poll, PollFd, PollFlags}, process::{pidfd_send_signal, Signal}};
use serde_json::{json, Value};

use crate::request::{error, ok, short, App, Owner, VERSION};

type Reply = Result<Value, String>;
fn no<T>(why: &str) -> Result<T, String> { Err(why.into()) }

/// An app that is open.
struct Run {
    app: String,
    /// The process that holds the sandbox. When it ends, all in it ends.
    process: OwnedFd,
    /// The owner looked away from these. They aren't asked again in this run.
    unanswered: HashSet<Permission>,
}

#[derive(Clone)]
struct Question { id: u32, app: String, permission: Permission }

#[derive(Default)]
struct Now { runs: BTreeMap<u32, Run>, questions: Vec<Question>, last: u32, screens: usize }

pub struct Broker {
    dir: PathBuf,
    /// How long the owner has for an answer.
    patience: Duration,
    now: Mutex<Now>,
    changed: Condvar,
}

/// A new run: its number, its socket, and what the sandbox is told.
pub struct Started { pub number: u32, pub listener: UnixListener, pub process: OwnedFd, pub reply: Value }

pub fn ended(process: &OwnedFd, wait_ms: i64) -> bool {
    let limit = rustix::event::Timespec { tv_sec: wait_ms / 1000, tv_nsec: wait_ms % 1000 * 1_000_000 };
    poll(&mut [PollFd::new(process, PollFlags::IN)], Some(&limit)).is_ok_and(|n| n > 0)
}

fn state(app: &str, p: Permission) -> Result<State, String> {
    let Some((m, _)) = packages::sandboxed(app) else { return no("The app isn't installed") };
    // Answers that can't be read allow nothing.
    let answers = Answers::load().map_err(|_| "The owner's answers can't be read".to_string())?;
    Ok(answers.state(app, &m.permissions(), p))
}

impl Broker {
    pub fn new(dir: PathBuf, patience: Duration) -> Broker { Broker { dir, patience, now: Default::default(), changed: Condvar::new() } }
    fn now(&self) -> MutexGuard<'_, Now> { self.now.lock().unwrap_or_else(|e| e.into_inner()) }
    pub fn folder(&self, number: u32) -> PathBuf { self.dir.join("run").join(number.to_string()) }

    /// Whether the app may, asking the owner when that wasn't settled.
    fn may(&self, app: &str, p: Permission, run: Option<u32>) -> Result<bool, String> {
        match state(app, p)? {
            State::NotDeclared => return Err(format!("\"{}\" isn't in the app's azulejo.json", p.key())),
            State::Allowed => return Ok(true),
            State::Denied => return Ok(false),
            State::Ask => {}
        }
        let mut now = self.now();
        // Nobody to draw the question, or it was left alone: no, but only for now.
        if now.screens == 0 || run.is_some_and(|r| now.runs.get(&r).is_none_or(|r| r.unanswered.contains(&p))) { return Ok(false) }
        let id = match now.questions.iter().find(|q| q.app == app && q.permission == p) {
            Some(q) => q.id,
            None => {
                now.last += 1;
                let id = now.last;
                now.questions.push(Question { id, app: app.into(), permission: p });
                self.changed.notify_all();
                id
            }
        };
        let until = Instant::now() + self.patience;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let there = now.questions.iter().any(|q| q.id == id);
            if !there || left.is_zero() || now.screens == 0 {
                if there {
                    now.questions.retain(|q| q.id != id);
                    self.changed.notify_all();
                }
                break
            }
            now = self.changed.wait_timeout(now, left.min(Duration::from_secs(1))).unwrap_or_else(|e| e.into_inner()).0;
        }
        let answer = state(app, p)?;
        if let (State::Ask, Some(r)) = (answer, run.and_then(|r| now.runs.get_mut(&r))) { r.unanswered.insert(p); }
        Ok(answer == State::Allowed)
    }

    /// Lets a sandboxed app start: what its sandbox may have, and its socket.
    pub fn start(&self, app: &str, process: OwnedFd) -> Result<Started, String> {
        let Some((m, _)) = packages::sandboxed(app) else { return no("The app isn't installed") };
        for p in m.permissions().into_iter().filter(|p| p.sensitive() && p.at_start()) { self.may(app, p, None)?; }
        let failed = |e: io::Error| format!("The app can't be given a place: {e}");
        // Held until the run is known, so that nothing is taken back in between.
        let mut now = self.now();
        let Some((m, folder)) = packages::sandboxed(app) else { return no("The app isn't installed") };
        let answers = Answers::load().map_err(|_| "The owner's answers can't be read".to_string())?;
        let allowed: serde_json::Map<_, _> = Permission::ALL.into_iter().filter(|p| p.at_start())
            .map(|p| (p.key().to_string(), (answers.state(app, &m.permissions(), p) == State::Allowed).into())).collect();
        now.last += 1;
        let number = now.last;
        let run = self.folder(number);
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&run).map_err(failed)?;
        let listener = UnixListener::bind(run.join("socket")).map_err(failed)?;
        now.runs.insert(number, Run { app: app.into(), process: process.try_clone().map_err(failed)?, unanswered: HashSet::new() });
        let reply = json!({
            "id": app, "folder": folder, "exec": m.exec, "data": paths::app_data().join(app), "home": paths::home(), "run": run, "allowed": allowed,
        });
        Ok(Started { number, listener, process, reply })
    }
    pub fn gone(&self, number: u32) {
        self.now().runs.remove(&number);
        let _ = fs::remove_dir_all(self.folder(number));
    }

    /// Ends every run of an app, and waits until it is so.
    fn stop(&self, now: &Now, app: &str) -> Result<(), String> {
        let runs: Vec<_> = now.runs.values().filter(|r| r.app == app).collect();
        for r in &runs { let _ = pidfd_send_signal(&r.process, Signal::KILL); }
        if runs.iter().all(|r| ended(&r.process, 3000)) { Ok(()) } else { no("The app didn't stop") }
    }

    fn set(&self, now: &mut Now, app: &str, p: Permission, allow: bool) -> Result<(), String> {
        let mut answers = Answers::load().map_err(|_| "The owner's answers can't be read".to_string())?;
        answers.set(app, p, allow);
        answers.save().map_err(|e| format!("The answer couldn't be kept: {e}"))?;
        now.questions.retain(|q| q.app != app || q.permission != p);
        self.changed.notify_all();
        // What was built into its sandbox only goes with it.
        if !allow && p.at_start() { self.stop(now, app)? }
        Ok(())
    }

    /// What the owner's own programs ask. `start` and `questions` keep the
    /// connection, and are handled where that is.
    pub fn owner(&self, r: &Owner) -> Value {
        let known = |app: &Option<String>| app.as_deref().filter(|a| packages::sandboxed(a).is_some()).map(String::from).ok_or("The app isn't installed".to_string());
        let done = match (r.action.as_str(), r) {
            ("set", Owner { app, permission: Some(p), allow: Some(allow), id: None, .. }) => known(app).and_then(|app| match Permission::from_key(p) {
                Some(p) => self.set(&mut self.now(), &app, p, *allow),
                None => no("No such permission"),
            }),
            ("answer", Owner { id: Some(id), allow: Some(allow), app: None, permission: None, .. }) => {
                let mut now = self.now();
                match now.questions.iter().find(|q| q.id == *id).cloned() {
                    Some(q) => self.set(&mut now, &q.app, q.permission, *allow),
                    None => no("That isn't asked any more"),
                }
            }
            ("stop", Owner { app: Some(app), permission: None, allow: None, id: None, .. }) => self.stop(&self.now(), app),
            _ => no("Unsupported action"),
        };
        done.map_or_else(|e| error(&e), |()| ok(Value::Null))
    }

    /// Tells the start screen what to ask, now and at each change, until it goes.
    pub fn questions(&self, mut to: UnixStream) {
        let mut said = None;
        let mut now = self.now();
        now.screens += 1;
        loop {
            let all: Vec<Value> = now.questions.iter().map(|q| json!({ "id": q.id, "app": q.app, "permission": q.permission.key() })).collect();
            if said.as_ref() != Some(&all) {
                drop(now);
                let there = to.write_all(format!("{}\n", json!({ "questions": all })).as_bytes()).is_ok();
                said = Some(all);
                now = self.now();
                if !there { break }
                continue
            }
            now = self.changed.wait_timeout(now, Duration::from_millis(500)).unwrap_or_else(|e| e.into_inner()).0;
            if hung_up(&to) { break }
        }
        now.screens -= 1;
        self.changed.notify_all();
    }

    /// What an app asks. `app` and `run` come from the socket it asked on.
    pub fn app(&self, app: &str, run: u32, r: &App) -> Value {
        if r.v != VERSION { return error("Unsupported version") }
        self.answer(app, run, r).map_or_else(|e| error(&e), ok)
    }

    fn answer(&self, app: &str, run: u32, r: &App) -> Reply {
        let needs = |p: Permission| if self.may(app, p, Some(run))? { Ok(()) } else { no("The owner didn't allow it") };
        match (r.action.as_str(), r) {
            ("capabilities", App { permission: None, count: None, title: None, body: None, .. }) => {
                let services: Vec<_> = Permission::ALL.into_iter().filter(|&p| p.served() && !p.at_start() && matches!(state(app, p), Ok(State::Allowed | State::Ask))).map(Permission::key).collect();
                Ok(json!({ "version": VERSION, "services": services }))
            }
            ("ask", App { permission: Some(p), count: None, title: None, body: None, .. }) => {
                let p = Permission::from_key(p).ok_or("No such permission")?;
                if !p.served() { return no("Installed apps can't use that yet") }
                Ok(json!({ "allowed": self.may(app, p, Some(run))? }))
            }
            ("tile", App { permission: None, count, title: Some(title), body: Some(body), .. }) => {
                let tile = Tile::new(app);
                if count.unwrap_or(0) == 0 && title.is_empty() && body.is_empty() { tile.clear() }
                else { tile.update(count.unwrap_or(0).min(999), &short(title, 200), &short(body, 500)) }
                Ok(Value::Null)
            }
            ("home" | "search", App { permission: None, count: None, title: None, body: None, .. }) => {
                let told = std::process::Command::new("azulejo-shell").arg(&r.action).stdin(std::process::Stdio::null()).status();
                if told.is_ok_and(|s| s.success()) { Ok(Value::Null) } else { no("The start screen isn't there") }
            }
            ("contacts", App { permission: None, count: None, title: None, body: None, .. }) => {
                needs(Permission::Contacts)?;
                let all: Vec<_> = phone::read_contacts(&paths::data().join("contacts")).into_iter().map(|c| json!({ "name": c.name, "number": c.number })).collect();
                Ok(all.into())
            }
            ("calendar", App { permission: None, count: None, title: None, body: None, .. }) => {
                needs(Permission::Calendar)?;
                match fs::read(paths::app_data().join("azulejo.calendar/events.json")) {
                    Ok(text) => serde_json::from_slice(&text).map_err(|_| "The calendar can't be read".into()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(json!([])),
                    Err(_) => no("The calendar can't be read"),
                }
            }
            ("notify", App { permission: None, count: None, title: Some(title), body, .. }) => {
                needs(Permission::Notifications)?;
                notify(app, &short(title, 200), &short(body.as_deref().unwrap_or(""), 1000))
            }
            _ => no("Unsupported action"),
        }
    }
}

/// To azulejo-notifyd, with the name of the app that really asked.
fn notify(app: &str, title: &str, body: &str) -> Reply {
    let dir = std::env::var_os("AZULEJO_NOTIFICATIONS_DIR").map_or_else(|| PathBuf::from("/run/azulejo-notifications"), PathBuf::from);
    let ask = || -> io::Result<Value> {
        let mut s = UnixStream::connect(dir.join("socket"))?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        s.set_write_timeout(Some(Duration::from_secs(5)))?;
        s.write_all(format!("{}\n", json!({ "action": "post", "app_id": app, "title": title, "body": body })).as_bytes())?;
        let mut line = String::new();
        BufReader::new(io::Read::take(s, 1 << 20)).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    match ask() {
        Ok(v) if v["ok"] == true => Ok(Value::Null),
        Ok(_) => no("The notification wasn't taken"),
        Err(_) => no("The notification service isn't there"),
    }
}

fn hung_up(s: &UnixStream) -> bool {
    let now = rustix::event::Timespec { tv_sec: 0, tv_nsec: 0 };
    let mut fds = [PollFd::new(s, PollFlags::RDHUP)];
    poll(&mut fds, Some(&now)).is_ok_and(|n| n > 0)
}
