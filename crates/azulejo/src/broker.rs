// SPDX-License-Identifier: MIT
//! Speaks to the permission service (docs/SERVICES.md). An installed app gets
//! the phone's things through it, and only those the owner allows. All but
//! [`owner`] wait for an answer: never call them on the window's thread.

use std::io;

use serde_json::{json, Value};

use crate::permissions::Permission;

/// Whether this program runs closed in, as an installed app does.
pub fn sandboxed() -> bool { std::env::var_os("AZULEJO_SANDBOX").is_some() }

/// Asks the owner, if that wasn't settled before. What is part of the sandbox
/// (`Permission::at_start`) was asked before the app started.
pub fn ask(p: Permission) -> io::Result<bool> { Ok(app(&json!({ "action": "ask", "permission": p.key() }))?["allowed"] == true) }

/// Names and numbers. Needs "contacts".
pub fn contacts() -> io::Result<Vec<crate::phone::Contact>> {
    let all = app(&json!({ "action": "contacts" }))?;
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    Ok(all.as_array().into_iter().flatten().map(|c| crate::phone::Contact { name: text(&c["name"]), number: text(&c["number"]) }).collect())
}

/// The calendar's events, as the calendar keeps them. Needs "calendar".
pub fn calendar() -> io::Result<Value> { app(&json!({ "action": "calendar" })) }

/// Shows a notification with the app's own name. Needs "notifications".
pub fn notify(title: &str, body: &str) -> io::Result<()> { app(&json!({ "action": "notify", "title": title, "body": body })).map(drop) }

/// One request of an installed app, on the socket that is only its own.
pub(crate) fn app(request: &Value) -> io::Result<Value> { talk(&std::path::Path::new("/run/azulejo-system").join("socket"), request) }

/// As `app`, beside the window; what goes wrong is only noted.
pub(crate) fn app_later(request: Value) {
    std::thread::spawn(move || if let Err(e) = app(&request) { eprintln!("azulejo: {e}") });
}

fn dir() -> io::Result<std::path::PathBuf> {
    std::env::var_os("AZULEJO_SYSTEM_DIR").map(Into::into)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::PathBuf::from(d).join("azulejo-system")))
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// One request of the owner's own programs. No installed app reaches this.
pub fn owner(request: &Value) -> io::Result<Value> { talk(&dir()?.join("owner"), request) }

/// Ends an installed app that is open, if there is anything that could run it.
pub(crate) fn stop(id: &str) -> io::Result<()> {
    match owner(&json!({ "action": "stop", "app": id })) {
        // Without the service no installed app runs.
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::Unsupported) => Ok(()),
        r => r.map(drop),
    }
}

#[cfg(not(unix))]
fn talk(_: &std::path::Path, _: &Value) -> io::Result<Value> { Err(io::ErrorKind::Unsupported.into()) }

#[cfg(unix)]
fn talk(socket: &std::path::Path, request: &Value) -> io::Result<Value> {
    use std::{io::{BufRead, BufReader, Read, Write}, os::unix::net::UnixStream, time::Duration};
    let mut s = UnixStream::connect(socket)?;
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    s.set_read_timeout(Some(Duration::from_secs(90)))?; // the owner may be thinking
    s.write_all(format!("{request}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(s.take(16 << 20)).read_line(&mut line)?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    if reply["ok"] == true { Ok(reply["result"].clone()) } else { Err(io::Error::other(reply["error"].as_str().unwrap_or("refused").to_string())) }
}

/// What the owner is being asked, for the start screen: a number, the app and
/// what it wants. Heard now and at each change, on a thread of its own, until
/// `heard` says false. Without the service there are no questions.
#[cfg(unix)]
pub fn questions(mut heard: impl FnMut(Vec<(u32, String, Permission)>) -> bool + Send + 'static) {
    use std::{io::{BufRead, BufReader, Write}, os::unix::net::UnixStream, time::Duration};
    std::thread::spawn(move || loop {
        if let Ok(mut s) = dir().and_then(|d| UnixStream::connect(d.join("owner"))) {
            if s.write_all(b"{\"action\":\"questions\"}\n").is_ok() {
                for line in BufReader::new(s).lines().map_while(Result::ok) {
                    let all: Value = serde_json::from_str(&line).unwrap_or_default();
                    let all = all["questions"].as_array().into_iter().flatten()
                        .filter_map(|q| Some((q["id"].as_u64()? as u32, q["app"].as_str()?.to_string(), Permission::from_key(q["permission"].as_str()?)?))).collect();
                    if !heard(all) { return }
                }
            }
            if !heard(vec![]) { return }
        }
        std::thread::sleep(Duration::from_secs(1));
    });
}
