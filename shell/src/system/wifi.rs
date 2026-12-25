// SPDX-License-Identifier: MIT
//! Wi-Fi networks, through `nmcli`. A password goes in on nmcli's standard
//! input: on its command line every program could read it.

use super::tools::{feed, fields, nmcli, NMCLI};

/// How a network lets a phone in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    /// Encrypted, with no password.
    Owe,
    /// WPA2, or WPA2 and WPA3 together.
    Psk,
    /// WPA3 alone.
    Sae,
    /// With a user name, or older than WPA. The phone can't join these.
    Other,
}

impl Security {
    fn from(nmcli: &str) -> Security {
        let has = |word: &str| nmcli.split_whitespace().any(|w| w == word);
        if has("802.1X") { Security::Other }
        else if has("WPA2") || has("WPA1") { Security::Psk }
        else if has("WPA3") { Security::Sae }
        else if has("OWE") || has("OWE-TM") { Security::Owe }
        else if nmcli.is_empty() || nmcli == "--" { Security::Open }
        else { Security::Other }
    }
    pub fn password(self) -> bool { matches!(self, Security::Psk | Security::Sae) }
    fn key(self) -> Option<&'static str> {
        match self {
            Security::Psk => Some("wpa-psk"),
            Security::Sae => Some("sae"),
            Security::Owe => Some("owe"),
            Security::Open | Security::Other => None,
        }
    }
    /// Whether this can be a password there. WPA2 has 8 to 63 letters, or 64 digits.
    pub fn accepts(self, password: &str) -> bool {
        match self {
            Security::Psk => (8..=63).contains(&password.len()) || password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit()),
            Security::Sae => !password.is_empty(),
            _ => password.is_empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network { pub name: String, pub signal: u8, pub security: Security, pub on: bool, pub saved: bool }

/// From `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY device wifi list`: each name
/// once, the one in use first, then by strength. Hidden ones have no name.
fn networks(list: &str, saved: &[Saved]) -> Vec<Network> {
    let mut all: Vec<Network> = Vec::new();
    for f in list.lines().map(fields).filter(|f| f.len() == 4 && !f[1].is_empty()) {
        let new = Network {
            on: f[0] == "*", signal: f[2].parse::<u8>().unwrap_or(0).min(100), security: Security::from(&f[3]),
            saved: saved.iter().any(|s| s.name == f[1]), name: f[1].clone(),
        };
        match all.iter_mut().find(|n| n.name == new.name) {
            Some(old) => if (new.on, new.signal) > (old.on, old.signal) { *old = new },
            None => all.push(new),
        }
    }
    all.sort_by(|a, b| (b.on, b.signal).cmp(&(a.on, a.signal)).then_with(|| a.name.cmp(&b.name)));
    all
}

/// A network the phone keeps the way into.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved { uuid: String, name: String }

pub fn saved() -> Vec<Saved> {
    let list = nmcli(&["-t", "-f", "UUID,TYPE", "connection", "show"]).unwrap_or_default();
    list.lines().map(fields).filter(|f| f.len() == 2 && f[1] == "802-11-wireless").filter_map(|mut f| {
        let uuid = f.swap_remove(0);
        let name = nmcli(&["-g", "802-11-wireless.ssid", "connection", "show", "uuid", &uuid])?;
        Some(Saved { name: fields(name.trim_end_matches('\n')).swap_remove(0), uuid })
    }).collect()
}

pub fn list(saved: &[Saved]) -> Vec<Network> {
    networks(&nmcli(&["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "--rescan", "no"]).unwrap_or_default(), saved)
}

/// It may say no: it was asked a moment ago.
pub fn scan() { let _ = nmcli(&["device", "wifi", "rescan"]); }

fn forget_uuid(uuid: &str) -> bool { nmcli(&["connection", "delete", "uuid", uuid]).is_some() }
pub fn forget(name: &str) -> bool {
    let known: Vec<_> = saved().into_iter().filter(|s| s.name == name).collect();
    !known.is_empty() && known.iter().filter(|s| !forget_uuid(&s.uuid)).count() == 0
}

/// The id in "Connection 'name' (id) successfully added.", whatever the name.
fn added(said: &str) -> Option<&str> {
    let id = said.rsplit_once(") successfully added")?.0.rsplit_once('(')?.1;
    (id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then_some(id)
}

fn up(uuid: &str, password: &str) -> bool {
    let secrets = if password.is_empty() { String::new() } else { format!("802-11-wireless-security.psk:{password}\n") };
    feed(NMCLI, &["--wait", "45", "connection", "up", "uuid", uuid, "passwd-file", "/dev/stdin"], &secrets)
}

/// Onto a network, and how. No `Debug`: the password isn't for logs.
pub struct Way { pub name: String, pub security: Security, pub password: String }

/// Joins it. With no password, by the way in that is kept, if there is
/// one. What didn't work isn't kept.
pub fn join(Way { name, security, password }: &Way) -> bool {
    let old: Vec<_> = saved().into_iter().filter(|s| s.name == *name).collect();
    if let (true, Some(s)) = (password.is_empty(), old.first()) { return up(&s.uuid, "") }
    if *security == Security::Other || !security.accepts(password) { return false }
    let mut add = vec!["connection", "add", "type", "wifi", "ifname", "*", "con-name", name, "ssid", name];
    if let Some(key) = security.key() { add.extend(["802-11-wireless-security.key-mgmt", key]) }
    let Some(said) = nmcli(&add) else { return false };
    let Some(uuid) = added(&said) else { return false };
    let on = up(uuid, password);
    if on { for s in old { forget_uuid(&s.uuid); } } else { forget_uuid(uuid); }
    on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_near() {
        let saved = [Saved { uuid: "1".into(), name: "Casa: 5 GHz".into() }];
        let n = networks(" :Café:40:\n :Casa\\: 5 GHz:90:WPA2 WPA3\n*:Casa\\: 5 GHz:55:WPA2\n ::99:WPA2\n :Novo:70:WPA3\n :Uni:60:WPA2 802.1X\n :Old:10:WEP\n :Café:80:\nodd\n", &saved);
        let got: Vec<_> = n.iter().map(|n| (n.name.as_str(), n.signal, n.security, n.on, n.saved)).collect();
        assert_eq!(got, [
            ("Casa: 5 GHz", 55, Security::Psk, true, true), ("Café", 80, Security::Open, false, false), ("Novo", 70, Security::Sae, false, false),
            ("Uni", 60, Security::Other, false, false), ("Old", 10, Security::Other, false, false),
        ]);
    }

    #[test]
    fn passwords_that_can_be() {
        assert!(!Security::Psk.accepts("1234567") && Security::Psk.accepts("12345678") && Security::Sae.accepts("1") && !Security::Sae.accepts(""));
        assert!(Security::Psk.accepts(&"a".repeat(64)) && !Security::Psk.accepts(&"z".repeat(64)) && Security::Open.accepts(""));
    }

    #[test]
    fn the_id_of_a_new_one() {
        let id = "0c1b7a3e-1111-4222-8333-0123456789ab";
        assert_eq!(added(&format!("Connection 'a (b) c' ({id}) successfully added.\n")), Some(id));
        assert_eq!(added("Connection 'x' (--help) successfully added."), None);
        assert_eq!(added("Error"), None);
    }
}
