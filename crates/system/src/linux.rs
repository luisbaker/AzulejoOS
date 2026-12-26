// SPDX-License-Identifier: MIT
//! The sockets. `owner` is for the owner's programs, and no app sees it.
//! `run/N/socket` is put into the sandbox of run N and nowhere else.

use std::{env, fs::{self, File}, io::{self, BufReader, Read, Write}, os::unix::{fs::{DirBuilderExt, MetadataExt, PermissionsExt}, net::{UnixListener, UnixStream}}, path::{Path, PathBuf}, sync::{atomic::{AtomicUsize, Ordering}, Arc}, thread, time::{Duration, Instant}};

use rustix::{event::{poll, PollFd, PollFlags}, fs::{flock, FlockOperation}, net::sockopt::socket_peercred, process::{geteuid, pidfd_open, pidfd_send_signal, Pid, PidfdFlags, Signal}};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{broker::{ended, Broker, Started}, request::{self, error, ok, App, Owner, VERSION}};

const TIMEOUT: Duration = Duration::from_secs(3);
/// How long the owner has for an answer.
const PATIENCE: Duration = Duration::from_secs(60);
/// Requests of one app at a time.
const MOST: usize = 16;

// Even a client that sends a byte at a time has one deadline.
struct RequestReader<'a>(&'a UnixStream, Instant);
impl Read for RequestReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() { return Err(io::ErrorKind::TimedOut.into()) }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buf)
    }
}

fn request<T: DeserializeOwned>(s: &UnixStream) -> io::Result<Result<T, Value>> {
    s.set_write_timeout(Some(TIMEOUT))?;
    if socket_peercred(s)?.uid != geteuid() { return Ok(Err(error("Access denied"))) }
    request::read(BufReader::new(RequestReader(s, Instant::now() + TIMEOUT)))
}
fn say(mut s: &UnixStream, reply: &Value) -> io::Result<()> { s.write_all(format!("{reply}\n").as_bytes()) }

/// When the process began, so that another one with its number isn't taken for it.
fn began(pid: i32) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.split_whitespace().nth(19).map(String::from)
}

fn owner(b: &Arc<Broker>, s: UnixStream) -> io::Result<()> {
    let r: Owner = match request(&s)? { Ok(r) => r, Err(e) => return say(&s, &e) };
    if r.v != VERSION { return say(&s, &error("Unsupported version")) }
    match (r.action.as_str(), &r) {
        ("questions", Owner { app: None, permission: None, allow: None, id: None, .. }) => b.questions(s),
        ("start", Owner { app: Some(app), permission: None, allow: None, id: None, .. }) => {
            // It waits for the answer, so its number is still its own.
            let pid = socket_peercred(&s)?.pid;
            let started = pidfd_open(pid, PidfdFlags::empty()).map_err(|e| e.to_string()).and_then(|p| b.start(app, p));
            match started {
                Ok(run) => {
                    let raw = pid.as_raw_nonzero().get();
                    fs::write(b.folder(run.number).join("process"), format!("{raw} {}", began(raw).unwrap_or_default()))?;
                    let reply = ok(run.reply.clone());
                    let (b, app) = (b.clone(), app.clone());
                    thread::spawn(move || serve(&b, &app, run));
                    say(&s, &reply)?
                }
                Err(e) => say(&s, &error(&e))?,
            }
        }
        _ => say(&s, &b.owner(&r))?,
    }
    Ok(())
}

/// Answers one run of an app, as long as it runs.
fn serve(b: &Arc<Broker>, app: &str, run: Started) {
    let busy = Arc::new(AtomicUsize::new(0));
    let Started { number, listener, process, .. } = run;
    while !ended(&process, 0) {
        let mut fds = [PollFd::new(&listener, PollFlags::IN), PollFd::new(&process, PollFlags::IN)];
        if poll(&mut fds, None).is_err() || !fds[0].revents().contains(PollFlags::IN) { continue }
        let Ok((s, _)) = listener.accept() else { continue };
        if busy.fetch_add(1, Ordering::Relaxed) >= MOST {
            busy.fetch_sub(1, Ordering::Relaxed);
            continue // closed: too many at once
        }
        let (b, app, busy) = (b.clone(), app.to_string(), busy.clone());
        thread::spawn(move || {
            let _ = request::<App>(&s).and_then(|r| say(&s, &r.map_or_else(|e| e, |r| b.app(&app, number, &r))));
            busy.fetch_sub(1, Ordering::Relaxed);
        });
    }
    b.gone(number);
}

/// Apps whose broker ended. Nothing could be taken back from them, so they end too.
fn end_old(runs: &Path) {
    for run in fs::read_dir(runs).into_iter().flatten().flatten() {
        let text = fs::read_to_string(run.path().join("process")).unwrap_or_default();
        let Some((pid, since)) = text.split_once(' ') else { continue };
        let Some(pid) = pid.parse().ok().and_then(Pid::from_raw) else { continue };
        let Ok(process) = pidfd_open(pid, PidfdFlags::empty()) else { continue };
        if began(pid.as_raw_nonzero().get()).as_deref() == Some(since) { let _ = pidfd_send_signal(&process, Signal::KILL); }
    }
    let _ = fs::remove_dir_all(runs);
}

/// The folder, for one broker at a time: the file must stay open.
fn prepare(dir: &Path) -> io::Result<(File, UnixListener)> {
    if !dir.exists() { fs::DirBuilder::new().mode(0o700).create(dir)? }
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Err(io::Error::other("Expected an owned, private runtime directory"));
    }
    let lock = File::create(dir.join("lock"))?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive).map_err(|_| io::Error::other("Another broker runs here"))?;
    end_old(&dir.join("run"));
    let path = dir.join("owner");
    match fs::remove_file(&path) { Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e), _ => {} }
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok((lock, listener))
}

fn listen(b: Arc<Broker>, owners: UnixListener) -> io::Result<()> {
    for s in owners.incoming() {
        let (s, b) = (s?, b.clone());
        // A disconnected or slow client must not stop the next request.
        thread::spawn(move || { let _ = owner(&b, s); });
    }
    Ok(())
}

pub fn run() -> io::Result<()> {
    if geteuid().is_root() { return Err(io::Error::other("The broker runs as the owner, not as root")) }
    let dir = env::var_os("AZULEJO_SYSTEM_DIR").map(PathBuf::from)
        .or_else(|| env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("azulejo-system")))
        .ok_or_else(|| io::Error::other("no XDG_RUNTIME_DIR"))?;
    let (_lock, owners) = prepare(&dir)?;
    listen(Arc::new(Broker::new(dir, PATIENCE)), owners)
}

#[cfg(test)]
mod tests;

