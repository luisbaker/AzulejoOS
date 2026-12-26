// SPDX-License-Identifier: MIT
//! Read-only discovery. A shared Linux user cannot identify an app.

use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read};

const MAX_LINE: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    #[serde(default = "version")]
    v: u32,
}

fn version() -> u32 {
    1
}

fn error(reason: &str) -> Value {
    json!({"ok": false, "error": reason})
}

fn reply(reader: impl BufRead, same_user: bool) -> io::Result<Value> {
    if !same_user {
        return Ok(error("Access denied"));
    }
    let mut line = Vec::new();
    reader.take(MAX_LINE + 1).read_until(b'\n', &mut line)?;
    if line.len() as u64 > MAX_LINE || line.last() != Some(&b'\n') {
        return Ok(error("Invalid request frame"));
    }
    // Never echo payloads, parser errors or caller-supplied identity.
    Ok(match serde_json::from_slice::<Request>(&line) {
        Ok(req) if req.v != version() => error("Unsupported version"),
        Ok(req) if req.action == "capabilities" => {
            json!({"ok": true, "result": {"version": version(), "services": []}})
        }
        Ok(_) => error("Unsupported action"),
        Err(_) => error("Invalid request"),
    })
}

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> io::Result<()> {
    linux::run()
}

#[cfg(not(target_os = "linux"))]
fn main() -> io::Result<()> {
    Err(io::Error::other("The broker needs Linux"))
}

#[cfg(test)]
mod tests {
    use super::*;
    const QUERY: &[u8] = b"{\"action\":\"capabilities\"}\n";

    #[test]
    fn only_discovery_is_available() {
        let expected = json!({"ok":true,"result":{"version":1,"services":[]}});
        assert_eq!(reply(QUERY, true).unwrap(), expected);
        assert_eq!(
            reply(&b"{\"action\":\"capabilities\",\"v\":1}\n"[..], true).unwrap(),
            expected
        );
        assert_eq!(reply(QUERY, false).unwrap(), error("Access denied"));
    }

    #[test]
    fn shared_uid_cannot_authorize_privileged_actions() {
        for action in [
            "call",
            "send-sms",
            "contacts.read",
            "grant",
            "subscribe",
            "new-action",
        ] {
            let frame = format!("{}\n", json!({"action":action}));
            assert_eq!(
                reply(frame.as_bytes(), true).unwrap(),
                error("Unsupported action")
            );
        }
    }

    #[test]
    fn rejects_forged_identity_without_echoing_it() {
        for key in ["app", "uid", "permissions", "trusted"] {
            let frame = format!("{}\n", json!({"action":"capabilities",(key):"forged"}));
            assert_eq!(
                reply(frame.as_bytes(), true).unwrap(),
                error("Invalid request")
            );
        }
    }

    #[test]
    fn rejects_invalid_and_ambiguous_requests() {
        for frame in [
            "{}\n",
            "bad\n",
            "{\"action\":\"call\",\"action\":\"capabilities\"}\n",
            "{\"action\":\"capabilities\",\"v\":2}\n",
        ] {
            assert_eq!(reply(frame.as_bytes(), true).unwrap()["ok"], false);
        }
    }

    #[test]
    fn requires_a_complete_bounded_line() {
        assert_eq!(reply(&QUERY[..QUERY.len() - 1], true).unwrap()["ok"], false);
        let mut frame = vec![b' '; MAX_LINE as usize - QUERY.len()];
        frame.extend(QUERY);
        assert_eq!(reply(frame.as_slice(), true).unwrap()["ok"], true);
        frame.insert(0, b' ');
        assert_eq!(reply(frame.as_slice(), true).unwrap()["ok"], false);
    }
}
