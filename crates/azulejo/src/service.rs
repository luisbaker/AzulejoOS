// SPDX-License-Identifier: MIT
//! How the SDK, the start screen and Settings speak to the phone's services:
//! one line of JSON for each request (docs/INTERNAL-API.md). Apps use the
//! modules made for them, such as [`crate::alarms`] and [`crate::notifications`].

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The answer of a service that isn't there. Never shown as it is.
pub const NO_SERVICE: &str = "__no_service__";

/// `name` as in `/run/azulejo-<name>`; tests have another place for it.
pub fn dir(name: &str) -> PathBuf {
    std::env::var_os(format!("AZULEJO_{}_DIR", name.to_uppercase())).map_or_else(|| PathBuf::from(format!("/run/azulejo-{name}")), PathBuf::from)
}

/// Asks for one thing and waits for the answer: never on the window's thread.
pub fn ask(name: &str, request: &Value, seconds: u64) -> Result<Value, String> { talk(&dir(name), request, seconds) }

/// One JSON line per connection; connects only once the line is ready.
#[cfg(unix)]
pub(crate) fn talk(dir: &Path, request: &Value, seconds: u64) -> Result<Value, String> {
    use std::{io::{BufRead, BufReader, Read, Write}, os::unix::net::UnixStream, time::Duration};
    let line = format!("{request}\n");
    let mut stream = UnixStream::connect(dir.join("socket")).map_err(|_| NO_SERVICE.to_string())?;
    let limit = Some(Duration::from_secs(seconds));
    let _ = stream.set_read_timeout(limit);
    let _ = stream.set_write_timeout(limit);
    stream.write_all(line.as_bytes()).map_err(|_| NO_SERVICE.to_string())?;
    let mut reply = String::new();
    let n = BufReader::new(stream.take(4 << 20)).read_line(&mut reply).map_err(|e| e.to_string())?;
    if n == 0 { return Err(NO_SERVICE.into()) }
    let v: Value = serde_json::from_str(&reply).map_err(|e| e.to_string())?;
    if v["ok"] == true { Ok(v["result"].clone()) }
    else { Err(v["error"].as_str().unwrap_or("").to_string()) }
}

#[cfg(not(unix))]
pub(crate) fn talk(_: &Path, _: &Value, _: u64) -> Result<Value, String> { Err(NO_SERVICE.into()) }

/// Hears what a service is like now and each time that changes, on a thread
/// of its own; `None` when it isn't there. It is looked for again and again,
/// until `heard` says false.
pub fn follow(name: &str, mut heard: impl FnMut(Option<Value>) -> bool + Send + 'static) {
    let dir = dir(name);
    std::thread::spawn(move || {
        let mut there = true;
        loop {
            let was = listen(&dir, &mut heard);
            if was.is_none() { return }
            // Once is enough to say that it's gone.
            if (there || was == Some(true)) && !heard(None) { return }
            there = false;
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    });
}

/// Whether the service was there; none: nobody listens any more.
#[cfg(unix)]
fn listen(dir: &Path, heard: &mut impl FnMut(Option<Value>) -> bool) -> Option<bool> {
    use std::{io::{BufRead, BufReader, Write}, os::unix::net::UnixStream, time::Duration};
    let Ok(mut stream) = UnixStream::connect(dir.join("socket")) else { return Some(false) };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    if stream.write_all(b"{\"action\":\"subscribe\"}\n").is_err() { return Some(false) }
    let mut said = false;
    for line in BufReader::new(stream).lines() {
        let Some(v) = line.ok().and_then(|l| serde_json::from_str::<Value>(&l).ok()) else { break };
        if v["ok"] == false { break }
        if v["ok"] == true { continue }
        said = true;
        let state = if v["event"] == "status" { v["status"].clone() } else { v };
        if !heard(Some(state)) { return None }
    }
    Some(said)
}

#[cfg(not(unix))]
fn listen(_: &Path, _: &mut impl FnMut(Option<Value>) -> bool) -> Option<bool> { Some(false) }
