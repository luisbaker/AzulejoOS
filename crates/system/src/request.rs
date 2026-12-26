// SPDX-License-Identifier: MIT
//! One line of JSON, read strictly. What an app sends has no place for who it
//! is: a request that names an app, a user or a permission it has is refused.

use std::io::{self, BufRead, Read};

use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};

pub const VERSION: u32 = 1;
const MAX_LINE: u64 = 1024 * 1024;
fn version() -> u32 { VERSION }

/// From an app, on its own socket.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub action: String,
    #[serde(default = "version")]
    pub v: u32,
    pub permission: Option<String>,
    pub count: Option<u32>,
    pub title: Option<String>,
    pub body: Option<String>,
}

/// From the owner's own programs: the start screen, `azulejo` and the sandbox.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
    pub action: String,
    #[serde(default = "version")]
    pub v: u32,
    pub app: Option<String>,
    pub permission: Option<String>,
    pub allow: Option<bool>,
    pub id: Option<u32>,
}

pub fn ok(result: Value) -> Value { json!({ "ok": true, "result": result }) }
pub fn error(reason: &str) -> Value { json!({ "ok": false, "error": reason }) }

/// The request, or what to answer when it isn't one. Never repeats what was sent.
pub fn read<T: DeserializeOwned>(reader: impl BufRead) -> io::Result<Result<T, Value>> {
    let mut line = Vec::new();
    reader.take(MAX_LINE + 1).read_until(b'\n', &mut line)?;
    if line.len() as u64 > MAX_LINE || line.last() != Some(&b'\n') { return Ok(Err(error("Invalid request frame"))) }
    Ok(serde_json::from_slice(&line).map_err(|_| error("Invalid request")))
}

/// Text from an app: short, and nothing that isn't text.
pub fn short(text: &str, most: usize) -> String {
    text.chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect::<String>().trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    const QUERY: &[u8] = b"{\"action\":\"capabilities\"}\n";

    fn app(line: &[u8]) -> Result<App, Value> { read(line).unwrap() }

    #[test]
    fn forged_identity_is_refused_and_not_repeated() {
        for key in ["app", "app_id", "uid", "pid", "permissions", "trusted", "allow", "id"] {
            let line = format!("{}\n", json!({ "action": "contacts", (key): "forged" }));
            assert_eq!(app(line.as_bytes()).unwrap_err(), error("Invalid request"), "{key}");
        }
    }

    #[test]
    fn invalid_and_ambiguous_requests() {
        for line in ["{}\n", "bad\n", "[]\n", "{\"action\":\"contacts\",\"action\":\"capabilities\"}\n", "{\"action\":\"tile\",\"count\":-1}\n"] {
            assert_eq!(app(line.as_bytes()).unwrap_err(), error("Invalid request"), "{line}");
        }
        assert_eq!(app(b"{\"action\":\"capabilities\",\"v\":2}\n").unwrap().v, 2);
        assert_eq!(app(QUERY).unwrap().v, VERSION);
    }

    #[test]
    fn a_complete_line_with_an_end() {
        assert_eq!(app(&QUERY[..QUERY.len() - 1]).unwrap_err(), error("Invalid request frame"));
        let mut line = vec![b' '; MAX_LINE as usize - QUERY.len()];
        line.extend(QUERY);
        assert!(app(&line).is_ok());
        line.insert(0, b' ');
        assert_eq!(app(&line).unwrap_err(), error("Invalid request frame"));
    }

    #[test]
    fn texts() {
        assert_eq!(short(" a\u{1b}[2J\nb ", 100), "a[2J\nb");
        assert_eq!(short("ááá", 2), "áá");
    }
}
