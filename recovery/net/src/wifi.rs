// SPDX-License-Identifier: MIT
//! Finds and joins Wi-Fi networks through `wpa_supplicant`.
//!
//! Names and passwords come from outside: a name goes as hexadecimal, and a
//! password as hexadecimal or checked and in quotes, so neither can add a
//! command. Errors never carry a password.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Security {
    Open,
    Wpa2,
    Wpa3,
    /// WPA3 alone, where this phone's Wi-Fi driver can't do it.
    Wpa3Missing,
    /// Takes both kinds of phones.
    Mixed,
    /// Company networks, WEP, and other kinds the recovery can't join.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network { /** Up to 32 bytes, of any kind. */ pub ssid: Vec<u8>, /** In dBm; nearer to 0 is stronger. */ pub signal: i32, pub security: Security }

impl Network {
    /// Safe to show.
    pub fn name(&self) -> String { String::from_utf8_lossy(&self.ssid).chars().map(|c| if c.is_control() || matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') { '\u{FFFD}' } else { c }).collect() }
    pub fn password(&self) -> bool { !matches!(self.security, Security::Open) }
    pub fn usable(&self) -> bool { !matches!(self.security, Security::Unsupported | Security::Wpa3Missing) }
    /// 0 to 4, for a picture or words.
    pub fn bars(&self) -> u8 { match self.signal { -55.. => 4, -67.. => 3, -75.. => 2, -85.. => 1, _ => 0 } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joined { Connected, WrongPassword, NotFound, Timeout }

/// Undoes wpa_supplicant's way of writing a name.
fn unescape(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut b) = (Vec::new(), s.bytes());
    while let Some(c) = b.next() {
        out.push(if c != b'\\' { c } else {
            match b.next()? {
                c @ (b'"' | b'\\') => c,
                b'n' => b'\n', b'r' => b'\r', b't' => b'\t', b'e' => 27,
                b'x' => { let mut digit = || (b.next()? as char).to_digit(16); (digit()? * 16 + digit()?) as u8 }
                _ => return None,
            }
        });
        if out.len() > 32 { return None }
    }
    Some(out)
}

/// From flags such as `[WPA2-PSK+SAE-CCMP][ESS]`.
fn security(flags: &str) -> Security {
    let (mut psk, mut sae, mut other) = (false, false, false);
    for f in flags.split(['[', ']']) {
        let modern = f.strip_prefix("WPA2-").or_else(|| f.strip_prefix("WPA3-")).or_else(|| f.strip_prefix("RSN-"));
        for way in modern.into_iter().flat_map(|m| m.split('+')) {
            // `SAE-EXT-KEY` alone isn't asked for in `settings`.
            if way.starts_with("PSK") { psk = true } else if way.starts_with("SAE") && !way.starts_with("SAE-EXT") { sae = true } else { other = true }
        }
        other |= f.starts_with("WPA-") || f.starts_with("WEP") || f.starts_with("OSEN");
    }
    match (psk, sae, other) { (true, true, _) => Security::Mixed, (true, ..) => Security::Wpa2, (_, true, _) => Security::Wpa3, (.., true) => Security::Unsupported, _ => Security::Open }
}

/// One access point of the list, and its number in it.
fn point(text: &str) -> Option<(u32, Option<Network>)> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='));
    let id = get("id")?.parse().ok()?;
    let read = || Some(Network { ssid: unescape(get("ssid")?)?, signal: get("level")?.parse().ok()?, security: security(get("flags")?) });
    Some((id, read().filter(|n| n.ssid.iter().any(|c| *c != 0)))) // hidden ones have no name
}

/// One entry for each name, the strongest first. Where the same name comes
/// open and closed, the open one may be a trap: it doesn't count.
fn merge(all: Vec<Network>) -> Vec<Network> {
    use Security::*;
    let mut out: Vec<Network> = Vec::new();
    for n in all {
        let Some(o) = out.iter_mut().find(|o| o.ssid == n.ssid) else { out.push(n); continue };
        o.signal = o.signal.max(n.signal);
        o.security = match (o.security, n.security) {
            (a, b) if a == b => a,
            (Wpa2 | Wpa3 | Mixed, Wpa2 | Wpa3 | Mixed) => Mixed,
            (Open | Unsupported, b @ (Wpa2 | Wpa3 | Mixed)) => b,
            (a @ (Wpa2 | Wpa3 | Mixed), _) => a,
            _ => Unsupported,
        };
    }
    out.sort_by_key(|n| (std::cmp::Reverse(n.signal), n.ssid.clone()));
    out
}

/// For a phone whose driver has no WPA3: networks that take both are joined
/// the older way.
fn without_wpa3(all: &mut [Network]) {
    for n in all { n.security = match n.security { Security::Wpa3 => Security::Wpa3Missing, Security::Mixed => Security::Wpa2, s => s } }
}

/// What to set for a network, or why its password can't be right.
fn settings(ssid: &[u8], security: Security, password: &str) -> Result<Vec<(&'static str, String)>, &'static str> {
    if ssid.is_empty() || ssid.len() > 32 { return Err("The network's name isn't valid") }
    if password.chars().any(char::is_control) { return Err("The password has a character that isn't allowed") }
    let mut out = vec![("ssid", crate::hex(ssid)), ("scan_ssid", "1".into())];
    let mut add = |k, v: &str| out.push((k, v.to_string()));
    match security {
        Security::Open => { add("key_mgmt", "NONE"); return Ok(out) }
        Security::Unsupported | Security::Wpa3Missing => return Err("This phone can't join that kind of network from here"),
        Security::Wpa3 => {
            if password.is_empty() || password.len() > 128 { return Err("The password has the wrong length") }
            add("proto", "RSN");
            add("key_mgmt", "SAE");
            add("ieee80211w", "2");
            add("sae_password", &crate::hex(password.as_bytes()));
        }
        Security::Wpa2 | Security::Mixed => {
            let key = password.len() == 64 && password.bytes().all(|c| c.is_ascii_hexdigit());
            if !key && !(8..=63).contains(&password.len()) { return Err("The password needs 8 to 63 characters") }
            if !password.bytes().all(|c| (32..127).contains(&c)) { return Err("The password has a character that isn't allowed") }
            add("proto", "RSN");
            // A ready-made key only works the older way.
            add("key_mgmt", if security == Security::Mixed && !key { "WPA-PSK WPA-PSK-SHA256 SAE" } else { "WPA-PSK WPA-PSK-SHA256" });
            add("ieee80211w", "1");
            // It reads up to the last quote, so quotes inside are only text.
            add("psk", &if key { password.to_string() } else { format!("\"{password}\"") });
        }
    }
    Ok(out)
}

/// What an event says about joining network `id`. It can hold the network's
/// name, so only its ends count.
fn verdict(event: &str, id: u32) -> Option<Joined> {
    let word = |k: &str| event.split(' ').find_map(|w| w.strip_prefix(k)?.strip_prefix('='));
    if event.starts_with("CTRL-EVENT-CONNECTED ") { return event.contains(&format!("[id={id} ")).then_some(Joined::Connected) }
    if event.starts_with(&format!("CTRL-EVENT-SSID-TEMP-DISABLED id={id} ")) { return event.ends_with(" reason=WRONG_KEY").then_some(Joined::WrongPassword) }
    // WPA3: the network refuses our proof that we know the password.
    if event.starts_with("CTRL-EVENT-AUTH-REJECT ") && word("auth_type") == Some("3") && word("auth_transaction") == Some("2") && matches!(word("status_code"), Some("1" | "15")) { return Some(Joined::WrongPassword) }
    if event.starts_with("CTRL-EVENT-ASSOC-REJECT ") && word("status_code") == Some("15") { return Some(Joined::WrongPassword) }
    event.starts_with("CTRL-EVENT-NETWORK-NOT-FOUND").then_some(Joined::NotFound)
}

#[cfg(target_os = "linux")]
pub use linux::{interface, Wifi};
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::wrong;
    use std::{
        fs::{self, OpenOptions},
        io::{self, Write},
        os::{linux::net::SocketAddrExt, unix::{fs::OpenOptionsExt, net::{SocketAddr, UnixDatagram}}},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };

    const ANSWER: Duration = Duration::from_secs(5);
    const SCAN: Duration = Duration::from_secs(20);
    /// Times it may look in vain before a network counts as gone.
    const LOOKS: u32 = 2;

    /// The first Wi-Fi interface.
    pub fn interface() -> Option<String> {
        let mut all: Vec<_> = fs::read_dir("/sys/class/net").ok()?.flatten().filter(|e| e.path().join("phy80211").exists()).filter_map(|e| e.file_name().into_string().ok()).filter(|n| crate::good_interface(n)).collect();
        all.sort();
        all.into_iter().next()
    }

    struct Socket(UnixDatagram);
    impl Socket {
        fn open(at: &Path) -> io::Result<Socket> {
            // An abstract name: no file to leave behind.
            let s = UnixDatagram::bind_addr(&SocketAddr::from_abstract_name(format!("azulejo-{}", crate::hex(&crate::random::<8>()?)))?)?;
            s.connect(at)?;
            s.set_write_timeout(Some(ANSWER))?;
            Ok(Socket(s))
        }
        fn next(&self, until: Instant) -> io::Result<Option<String>> {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { return Ok(None) }
            self.0.set_read_timeout(Some(left))?;
            let mut b = [0; 8192];
            match self.0.recv(&mut b) {
                Ok(n) => Ok(Some(String::from_utf8_lossy(&b[..n]).into_owned())),
                Err(e) if crate::is_timeout(&e) => Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(Some(String::new())),
                Err(e) => Err(e),
            }
        }
        /// Forgets what came before now.
        fn drain(&self) -> io::Result<()> {
            self.0.set_nonblocking(true)?;
            let mut b = [0; 16];
            for _ in 0..10_000 { if self.0.recv(&mut b).is_err() { break } }
            self.0.set_nonblocking(false)
        }
        fn ask(&self, command: &str) -> io::Result<String> {
            self.drain()?;
            self.0.send(command.as_bytes()).map_err(|e| io::Error::new(e.kind(), format!("Wi-Fi stopped working: {e}")))?;
            let until = Instant::now() + ANSWER;
            while let Some(a) = self.next(until)? { if !a.is_empty() && !a.starts_with('<') { return Ok(a) } }
            Err(io::Error::new(io::ErrorKind::TimedOut, "Wi-Fi doesn't answer"))
        }
        fn order(&self, command: &str, what: &str) -> io::Result<()> { if self.ask(command)?.trim() == "OK" { Ok(()) } else { Err(wrong(format!("Wi-Fi refused: {what}"))) } }
        /// The next event, without its level (`<3>`).
        fn event(&self, until: Instant) -> io::Result<Option<String>> {
            Ok(self.next(until)?.map(|e| match e.split_once('>') { Some((l, rest)) if l.starts_with('<') => rest.trim_end().to_string(), _ => String::new() }))
        }
    }

    /// A `wpa_supplicant` and our two lines to it. One that we started ends
    /// with this.
    pub struct Wifi { commands: Socket, events: Socket, child: Option<Running> }

    struct Running { child: Child, config: PathBuf }
    impl Drop for Running {
        fn drop(&mut self) {
            for _ in 0..30 {
                if matches!(self.child.try_wait(), Ok(Some(_))) { break }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = self.child.kill(); // does nothing if it has ended
            let _ = self.child.wait();
            let _ = fs::remove_file(&self.config);
        }
    }
    impl Drop for Wifi {
        fn drop(&mut self) { if self.child.is_some() { let _ = self.commands.ask("TERMINATE"); } }
    }

    impl Wifi {
        /// Starts `program` (a path or a name) on an interface.
        pub fn start(program: &str, interface: &str) -> io::Result<Wifi> {
            if !crate::good_interface(interface) { return Err(wrong("not an interface name")) }
            let (config, folder) = (PathBuf::from(format!("/run/azulejo-wpa-{interface}.conf")), "/run/azulejo-wpa");
            let _ = fs::remove_file(&config);
            let _ = fs::remove_file(Path::new(folder).join(interface)); // from one that crashed
            OpenOptions::new().write(true).create_new(true).mode(0o600).open(&config)?.write_all(include_bytes!("wpa.conf"))?;
            let child = Command::new(program).arg("-Dnl80211").arg(format!("-i{interface}")).arg("-c").arg(&config).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            let child = match child { Ok(c) => c, Err(e) => { let _ = fs::remove_file(&config); return Err(io::Error::new(e.kind(), format!("Wi-Fi couldn't be started: {e}"))) } };
            let (mut running, end) = (Running { child, config }, Instant::now() + Duration::from_secs(10));
            loop {
                if let Some(s) = running.child.try_wait()? { return Err(io::Error::other(format!("Wi-Fi couldn't be started ({s})"))) }
                match Wifi::attach(folder, interface) {
                    Ok(mut w) => { w.child = Some(running); return Ok(w) }
                    Err(e) if Instant::now() > end => { let _ = running.child.kill(); return Err(e) }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }

        /// Uses one that already runs, with its `ctrl_interface` in `folder`.
        pub fn attach(folder: impl AsRef<Path>, interface: &str) -> io::Result<Wifi> {
            if !crate::good_interface(interface) { return Err(wrong("not an interface name")) }
            let at = folder.as_ref().join(interface);
            let w = Wifi { commands: Socket::open(&at)?, events: Socket::open(&at)?, child: None };
            w.events.order("ATTACH", "events")?;
            Ok(w)
        }

        /// Looks around: about five seconds.
        pub fn scan(&mut self) -> io::Result<Vec<Network>> {
            let end = Instant::now() + SCAN;
            self.events.drain()?;
            'again: loop {
                // FAIL-BUSY: it is looking already, so its result will do.
                match self.commands.ask("SCAN")?.trim() { "OK" | "FAIL-BUSY" => {} _ => return Err(wrong("Wi-Fi couldn't look for networks")) }
                loop {
                    let Some(e) = self.events.event(end)? else { return Err(io::Error::new(io::ErrorKind::TimedOut, "Wi-Fi took too long to look for networks")) };
                    if e.starts_with("CTRL-EVENT-SCAN-RESULTS") { break 'again }
                    if e.starts_with("CTRL-EVENT-SCAN-FAILED") { std::thread::sleep(Duration::from_secs(1)); continue 'again }
                    if e.starts_with("CTRL-EVENT-TERMINATING") { return Err(wrong("Wi-Fi stopped working")) }
                }
            }
            let mut all = self.list()?;
            if !self.commands.ask("GET_CAPABILITY auth_alg")?.split_whitespace().any(|a| a == "SAE") { without_wpa3(&mut all) }
            Ok(all)
        }

        /// What it saw last. A page holds only part, so ask from where it ended.
        fn list(&self) -> io::Result<Vec<Network>> {
            let (mut all, mut from) = (Vec::new(), 0u32);
            for _ in 0..64 {
                // id, level, flags, ssid, and a line between entries
                let page = self.commands.ask(&format!("BSS RANGE={from}- MASK=21881")).or_else(|e| if e.kind() == io::ErrorKind::TimedOut { Ok(String::new()) } else { Err(e) })?;
                let mut last = None;
                for (id, n) in page.split("\n====\n").flat_map(|p| p.split("\n####\n")).filter_map(point) {
                    if id < from { continue }
                    last = last.max(Some(id));
                    all.extend(n);
                }
                match last.and_then(|l| l.checked_add(1)) { Some(n) if !page.ends_with("####\n") && all.len() < 1000 => from = n, _ => break }
            }
            Ok(merge(all))
        }

        /// Joins a network and forgets any other. `Err` is for a password
        /// that can't be right at all (`InvalidInput`) or broken Wi-Fi.
        pub fn connect(&mut self, ssid: &[u8], security: Security, password: &str, timeout: Duration) -> io::Result<Joined> {
            let set = settings(ssid, security, password).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
            self.disconnect()?;
            let id: u32 = self.commands.ask("ADD_NETWORK")?.trim().parse().map_err(|_| wrong("Wi-Fi refused: a network"))?;
            let r = self.join(id, &set, Instant::now() + timeout);
            if !matches!(r, Ok(Joined::Connected)) { let _ = self.disconnect(); }
            r
        }

        fn join(&self, id: u32, set: &[(&str, String)], until: Instant) -> io::Result<Joined> {
            for (k, v) in set { self.commands.order(&format!("SET_NETWORK {id} {k} {v}"), k)? }
            self.events.drain()?;
            self.commands.order(&format!("SELECT_NETWORK {id}"), "to connect")?;
            let mut missed = 0;
            while let Some(e) = self.events.event(until)? {
                if e.starts_with("CTRL-EVENT-TERMINATING") { return Err(wrong("Wi-Fi stopped working")) }
                match verdict(&e, id) {
                    Some(Joined::NotFound) => { missed += 1; if missed >= LOOKS { return Ok(Joined::NotFound) } }
                    Some(v) => return Ok(v),
                    None => {}
                }
            }
            Ok(Joined::Timeout)
        }

        /// Leaves the network and forgets it.
        pub fn disconnect(&mut self) -> io::Result<()> { self.commands.order("REMOVE_NETWORK all", "to disconnect") }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Plays wpa_supplicant: `play` gives, for a command, the answer and
        /// the events that follow. Gives back what it was asked.
        fn fake(play: impl Fn(&str) -> (String, Vec<String>) + Send + 'static) -> (Wifi, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
            let dir = std::env::temp_dir().join(format!("azulejo-{}", crate::hex(&crate::random::<8>().unwrap())));
            fs::create_dir(&dir).unwrap();
            let s = UnixDatagram::bind(dir.join("wlan0")).unwrap();
            let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let seen = asked.clone();
            std::thread::spawn(move || {
                let (mut b, mut follower) = ([0; 4096], None);
                loop {
                    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                    let Ok((n, who)) = s.recv_from(&mut b) else { return };
                    let q = String::from_utf8(b[..n].to_vec()).unwrap();
                    let (a, events) = if q == "ATTACH" { follower = Some(who.clone()); ("OK\n".into(), vec![]) } else { play(&q) };
                    seen.lock().unwrap().push(q);
                    let _ = s.send_to_addr(a.as_bytes(), &who);
                    for e in events { let _ = s.send_to_addr(e.as_bytes(), follower.as_ref().unwrap()); }
                }
            });
            let w = Wifi::attach(&dir, "wlan0").unwrap();
            fs::remove_dir_all(dir).unwrap();
            (w, asked)
        }
        fn ok() -> (String, Vec<String>) { ("OK\n".into(), vec![]) }

        #[test]
        fn scans_in_pages() {
            let (mut w, asked) = fake(|q| match q {
                "SCAN" => ("OK\n".into(), vec!["<3>CTRL-EVENT-SCAN-STARTED ".into(), "<3>CTRL-EVENT-SCAN-RESULTS ".into()]),
                "BSS RANGE=0- MASK=21881" => ("id=3\nlevel=-70\nflags=[WPA2-PSK-CCMP][ESS]\nssid=home\n====\nid=5\nlevel=-40\nflags=[ESS]\nssid=====\n====\n".into(), vec![]),
                "BSS RANGE=6- MASK=21881" => ("id=9\nlevel=-50\nflags=[WPA2-SAE-CCMP][ESS]\nssid=home\n####\n".into(), vec![]),
                "GET_CAPABILITY auth_alg" => ("OPEN SHARED SAE".into(), vec![]),
                q => panic!("{q}"),
            });
            let got = w.scan().unwrap();
            assert_eq!(got.iter().map(|n| (n.name(), n.signal, n.security)).collect::<Vec<_>>(), [("====".into(), -40, Security::Open), ("home".into(), -50, Security::Mixed)]);
            assert_eq!(asked.lock().unwrap().len(), 5);
        }

        fn joining(events: &'static [&'static str], timeout: u64) -> (io::Result<Joined>, Vec<String>) {
            let (mut w, asked) = fake(move |q| match q {
                "ADD_NETWORK" => ("0\n".into(), vec![]),
                "SELECT_NETWORK 0" => ("OK\n".into(), events.iter().map(|e| format!("<3>{e}")).collect()),
                _ => ok(),
            });
            let r = w.connect(b"a\nb", Security::Mixed, "pass \"word\"", Duration::from_millis(timeout));
            let asked = asked.lock().unwrap().clone();
            (r, asked)
        }

        #[test]
        fn joins() {
            let (r, asked) = joining(&["Trying to associate", "CTRL-EVENT-CONNECTED - Connection to 02:00:00:00:00:00 completed [id=0 id_str=]"], 5000);
            assert_eq!(r.unwrap(), Joined::Connected);
            assert_eq!(asked[1..], ["REMOVE_NETWORK all", "ADD_NETWORK", "SET_NETWORK 0 ssid 610a62", "SET_NETWORK 0 scan_ssid 1", "SET_NETWORK 0 proto RSN", "SET_NETWORK 0 key_mgmt WPA-PSK WPA-PSK-SHA256 SAE", "SET_NETWORK 0 ieee80211w 1", "SET_NETWORK 0 psk \"pass \"word\"\"", "SELECT_NETWORK 0"]);
            let (r, asked) = joining(&["CTRL-EVENT-SSID-TEMP-DISABLED id=0 ssid=\"x\" auth_failures=1 duration=10 reason=WRONG_KEY"], 5000);
            assert_eq!((r.unwrap(), asked.last().unwrap().as_str()), (Joined::WrongPassword, "REMOVE_NETWORK all"));
            assert_eq!(joining(&["CTRL-EVENT-NETWORK-NOT-FOUND ", "CTRL-EVENT-NETWORK-NOT-FOUND "], 5000).0.unwrap(), Joined::NotFound);
            assert_eq!(joining(&["CTRL-EVENT-NETWORK-NOT-FOUND "], 300).0.unwrap(), Joined::Timeout);
            assert!(joining(&["CTRL-EVENT-TERMINATING "], 5000).0.is_err());
        }

        #[test]
        fn errors_hide_the_password() {
            let (mut w, asked) = fake(|q| match q { "ADD_NETWORK" => ("0\n".into(), vec![]), q if q.contains(" psk ") => ("FAIL\n".into(), vec![]), _ => ok() });
            let e = w.connect(b"a", Security::Wpa2, "secret-secret", ANSWER).unwrap_err().to_string();
            assert!(e.contains("psk") && !e.contains("secret"), "{e}");
            let n = asked.lock().unwrap().len();
            assert_eq!(w.connect(b"a", Security::Wpa2, "bad\npassword", ANSWER).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert_eq!(asked.lock().unwrap().len(), n); // nothing was sent
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(unescape("caf\\xc3\\xa9 \\\"a\\\\b\\\" \\n\\r\\t\\e").unwrap(), "café \"a\\b\" \n\r\t\x1b".as_bytes());
        for bad in ["\\", "\\x", "\\x1", "\\xzz", "\\q", &"a".repeat(33)] { assert_eq!(unescape(bad), None, "{bad}") }
        let n = |s: &[u8]| Network { ssid: s.into(), signal: -60, security: Security::Open }.name();
        assert_eq!((n("café".as_bytes()), n(b"a\nb\xff"), n("a\u{202E}b".as_bytes())), ("café".into(), "a\u{FFFD}b\u{FFFD}".into(), "a\u{FFFD}b".into()));
    }

    #[test]
    fn kinds() {
        use Security::*;
        for (f, s) in [
            ("[ESS]", Open), ("", Open), ("[OWE-TRANS][ESS]", Open), ("[WPA2-PSK-CCMP][ESS]", Wpa2), ("[WPA-PSK-CCMP+TKIP][WPA2-PSK-CCMP+TKIP][WPS][ESS]", Wpa2), ("[WPA2-PSK+FT/PSK-CCMP]", Wpa2), ("[WPA2-PSK-SHA256-CCMP]", Wpa2),
            ("[WPA2-SAE-CCMP][SAE-H2E][ESS]", Wpa3), ("[WPA2-SAE+SAE-EXT-KEY-GCMP-256]", Wpa3), ("[WPA2-PSK+SAE-CCMP][ESS]", Mixed), ("[WPA2-PSK+SAE+FT/SAE-CCMP]", Mixed),
            ("[WPA2-EAP-CCMP][ESS]", Unsupported), ("[WPA2-EAP+FT/EAP-CCMP]", Unsupported), ("[WPA2-OWE-CCMP]", Unsupported), ("[WEP][ESS]", Unsupported), ("[WPA-PSK-TKIP][ESS]", Unsupported), ("[WPA2-?]", Unsupported), ("[WPA2-FT/PSK-CCMP]", Unsupported),
        ] { assert_eq!(security(f), s, "{f}") }
    }

    #[test]
    fn list() {
        assert_eq!(point("id=4\nlevel=-61\nflags=[ESS]\nssid=a=b\n"), Some((4, Some(Network { ssid: b"a=b".into(), signal: -61, security: Security::Open }))));
        for hidden in ["ssid=", "ssid=\\x00\\x00", "ssid=\\q", ""] { assert_eq!(point(&format!("id=4\nlevel=-61\nflags=[ESS]\n{hidden}\n")), Some((4, None))) }
        for bad in ["", "FAIL\n", "id=-1\n", "id=99999999999\n"] { assert_eq!(point(bad), None) }
        use Security::*;
        let n = |s: &str, signal, security| Network { ssid: s.into(), signal, security };
        assert_eq!(merge(vec![n("a", -80, Wpa2), n("b", -50, Open), n("a", -40, Open), n("b", -70, Unsupported), n("c", -60, Wpa3), n("c", -61, Wpa2)]), [n("a", -40, Wpa2), n("b", -50, Unsupported), n("c", -60, Mixed)]);
    }

    #[test]
    fn older_drivers() {
        use Security::*;
        let mut all = [Wpa3, Mixed, Wpa2, Open].map(|security| Network { ssid: b"a".into(), signal: -40, security });
        without_wpa3(&mut all);
        assert_eq!(all.each_ref().map(|n| (n.security, n.usable())), [(Wpa3Missing, false), (Wpa2, true), (Wpa2, true), (Open, true)]);
        assert!(settings(b"a", Wpa3Missing, "password").is_err());
    }

    #[test]
    fn passwords() {
        use Security::*;
        let last = |s, p: &str| settings(b"net", s, p).map(|v| v.last().unwrap().clone());
        assert_eq!(last(Wpa2, "a\" b\\c \"").unwrap(), ("psk", "\"a\" b\\c \"\"".into()));
        assert_eq!(last(Wpa2, &"aB".repeat(32)).unwrap(), ("psk", "aB".repeat(32)));
        assert_eq!(last(Wpa3, "pá").unwrap(), ("sae_password", "70c3a1".into()));
        assert_eq!(last(Open, "").unwrap(), ("key_mgmt", "NONE".into()));
        let has = |s, k: &str, v: &str| settings(b"net", s, "password").unwrap().contains(&(match k { "w" => "ieee80211w", _ => "key_mgmt" }, v.to_string()));
        assert!(has(Wpa3, "w", "2") && has(Mixed, "w", "1") && has(Wpa3, "k", "SAE") && !settings(b"n", Mixed, &"0".repeat(64)).unwrap().iter().any(|s| s.1.contains("SAE")));
        for (s, p) in [(Wpa2, "1234567"), (Wpa2, &*"x".repeat(64)), (Mixed, ""), (Wpa3, ""), (Wpa3, &*"x".repeat(129)), (Wpa2, "passwörd"), (Wpa2, "password\nSET x"), (Wpa3, "a\0b"), (Mixed, "password\u{7f}"), (Unsupported, "password")] { assert!(last(s, p).is_err(), "{p:?}") }
        assert!(settings(b"", Open, "").is_err() && settings(&[b'a'; 33], Open, "").is_err());
        // Whatever the name is, only hexadecimal is sent.
        for s in [&b"a\nREMOVE_NETWORK all"[..], b"\"", &[0, 255]] { assert!(settings(s, Open, "").unwrap()[0].1.bytes().all(|c| c.is_ascii_hexdigit())) }
    }

    #[test]
    fn events() {
        let v = |e: &str| verdict(e, 1);
        assert_eq!(v("CTRL-EVENT-CONNECTED - Connection to 02:00:00:00:00:00 completed [id=1 id_str=]"), Some(Joined::Connected));
        assert_eq!(v("CTRL-EVENT-CONNECTED - Connection to 02:00:00:00:00:00 completed [id=10 id_str=]"), None);
        assert_eq!(v("CTRL-EVENT-SSID-TEMP-DISABLED id=1 ssid=\"a\" auth_failures=1 duration=10 reason=WRONG_KEY"), Some(Joined::WrongPassword));
        // A network called that isn't a verdict.
        assert_eq!(v("CTRL-EVENT-SSID-TEMP-DISABLED id=1 ssid=\" reason=WRONG_KEY\" auth_failures=1 duration=10 reason=CONN_FAILED"), None);
        assert_eq!(v("CTRL-EVENT-AUTH-REJECT 02:00:00:00:00:00 auth_type=3 auth_transaction=2 status_code=15"), Some(Joined::WrongPassword));
        assert_eq!(v("CTRL-EVENT-AUTH-REJECT 02:00:00:00:00:00 auth_type=3 auth_transaction=1 status_code=17"), None);
        assert_eq!(v("CTRL-EVENT-NETWORK-NOT-FOUND "), Some(Joined::NotFound));
        for e in ["", "x", "CTRL-EVENT-BSS-ADDED 1 02:00:00:00:00:00"] { assert_eq!(v(e), None) }
    }
}
