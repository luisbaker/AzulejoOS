// SPDX-License-Identifier: MIT
//! Finds IPv4 addresses by name. The recovery has no `/etc/resolv.conf`, so
//! the C library can't.

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

use crate::{random, wrong};

const WAIT: Duration = Duration::from_secs(3);
const A: u16 = 1;
const CNAME: u16 = 5;

/// Asks each server in turn, twice.
pub fn resolve(host: &str, servers: &[Ipv4Addr]) -> io::Result<Vec<Ipv4Addr>> {
    if let Ok(a) = host.parse() { return Ok(vec![a]) }
    let servers: Vec<_> = servers.iter().take(4).map(|s| SocketAddr::from((*s, 53))).collect();
    resolve_at(host, &servers, WAIT)
}

fn resolve_at(host: &str, servers: &[SocketAddr], wait: Duration) -> io::Result<Vec<Ipv4Addr>> {
    let mut last = io::Error::other("this network gave no name server");
    for s in servers.iter().chain(servers) {
        match ask(host, *s, wait) { Ok(a) => return Ok(a), Err(e) => last = e }
    }
    Err(io::Error::new(last.kind(), format!("{host} wasn't found: {last}")))
}

fn ask(host: &str, server: SocketAddr, wait: Duration) -> io::Result<Vec<Ipv4Addr>> {
    let id = u16::from_be_bytes(random()?);
    let q = question(id, host).ok_or_else(|| wrong("not a host name"))?;
    // A new port each time, and connected: only that server can answer.
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.connect(server)?;
    s.send(&q)?;
    let (end, mut b) = (Instant::now() + wait, [0; 4096]);
    for _ in 0..64 {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() { break }
        s.set_read_timeout(Some(left))?;
        let n = match s.recv(&mut b) { Ok(n) => n, Err(e) if crate::is_timeout(&e) => break, Err(e) => return Err(e) };
        if let Some(r) = answer(&b[..n], id, host) { return r.map_err(wrong) }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "no answer"))
}

fn question(id: u16, host: &str) -> Option<Vec<u8>> {
    let mut q = [&id.to_be_bytes()[..], &[1, 0, 0, 1, 0, 0, 0, 0, 0, 0]].concat();
    if host.len() > 253 { return None }
    for l in host.split('.') {
        if l.is_empty() || l.len() > 63 || !l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_') { return None }
        q.push(l.len() as u8);
        q.extend(l.bytes());
    }
    q.extend([0, 0, 1, 0, 1]);
    Some(q)
}

fn word(b: &[u8], at: usize) -> Option<u16> { Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?)) }

/// The name at `at`, in lower case, and where the text after it starts.
fn name(b: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut out, mut after) = (String::new(), None);
    loop {
        let n = *b.get(at)? as usize;
        match n {
            0 => return Some((out, after.unwrap_or(at + 1))),
            1..=63 => {
                if !out.is_empty() { out.push('.') }
                out.extend(b.get(at + 1..at + 1 + n)?.iter().map(|c| c.to_ascii_lowercase() as char));
                if out.len() > 600 { return None }
                at += 1 + n;
            }
            0xC0.. => {
                let to = (n & 0x3F) << 8 | *b.get(at + 1)? as usize;
                after.get_or_insert(at + 2);
                if to >= at { return None } // only backwards, so it always ends
                at = to;
            }
            _ => return None,
        }
    }
}

/// None if this isn't the answer to our question.
fn answer(b: &[u8], id: u16, host: &str) -> Option<Result<Vec<Ipv4Addr>, &'static str>> {
    let flags = word(b, 2)?;
    if word(b, 0)? != id || flags & 0xF800 != 0x8000 || word(b, 4)? != 1 { return None }
    let mut want = host.to_ascii_lowercase();
    let (asked, mut at) = name(b, 12)?;
    if asked != want || word(b, at)? != A || word(b, at + 2)? != 1 { return None }
    at += 4;
    match flags & 15 { 0 => {} 3 => return Some(Err("there is no such name")), _ => return Some(Err("the name server failed")) }
    let mut records = Vec::new();
    for _ in 0..word(b, 6)?.min(64) {
        // A cut or damaged end: what came before it still counts.
        let Some((owner, kind, data, next)) = record(b, at) else { break };
        records.push((owner, kind, data));
        at = next;
    }
    for _ in 0..8 {
        let found: Vec<_> = records.iter().filter(|r| r.0 == want && r.1 == A).filter_map(|r| <[u8; 4]>::try_from(b.get(r.2.clone())?).ok()).map(Ipv4Addr::from)
            .filter(|a| !a.is_unspecified() && !a.is_broadcast() && !a.is_multicast() && !a.is_loopback()).take(8).collect();
        if !found.is_empty() { return Some(Ok(found)) }
        match records.iter().find(|r| r.0 == want && r.1 == CNAME).and_then(|r| name(b, r.2.start)) { Some((n, _)) => want = n, None => break }
    }
    Some(Err("it has no address"))
}

fn record(b: &[u8], at: usize) -> Option<(String, u16, std::ops::Range<usize>, usize)> {
    let (owner, at) = name(b, at)?;
    let kind = if word(b, at + 2)? == 1 { word(b, at)? } else { 0 };
    let data = at + 10..at + 10 + word(b, at + 8)? as usize;
    b.get(data.clone())?;
    Some((owner, kind, data.clone(), data.end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer: records are (owner, type, data), names given as bytes.
    fn reply(id: u16, host: &str, records: &[(&[u8], u16, &[u8])]) -> Vec<u8> {
        let mut r = question(id, host).unwrap();
        r[2] = 0x81; r[3] = 0x80; r[7] = records.len() as u8;
        for (owner, kind, data) in records {
            r.extend(*owner);
            r.extend(kind.to_be_bytes());
            r.extend([0, 1, 0, 0, 0, 9]);
            r.extend((data.len() as u16).to_be_bytes());
            r.extend(*data);
        }
        r
    }

    #[test]
    fn answers() {
        let up: &[u8] = &[0xC0, 12];
        assert_eq!(answer(&reply(7, "GitHub.com", &[(up, A, &[1, 2, 3, 4]), (up, A, &[5, 6, 7, 8])]), 7, "github.com"), Some(Ok(vec![[1, 2, 3, 4].into(), [5, 6, 7, 8].into()])));
        let alias = reply(7, "a.b", &[(up, CNAME, b"\x01c\x01d\0"), (b"\x01c\x01d\0", A, &[1, 2, 3, 4])]);
        assert_eq!(answer(&alias, 7, "a.b"), Some(Ok(vec![[1, 2, 3, 4].into()])));
        // Not ours: another id, another question, a question.
        assert_eq!(answer(&alias, 8, "a.b"), None);
        assert_eq!(answer(&alias, 7, "a.c"), None);
        assert_eq!(answer(&question(7, "a.b").unwrap(), 7, "a.b"), None);
        // An address for a name nobody asked for, or that can't be right.
        assert!(answer(&reply(7, "a.b", &[(b"\x01x\0", A, &[1, 2, 3, 4])]), 7, "a.b").unwrap().is_err());
        assert!(answer(&reply(7, "a.b", &[(up, A, &[127, 0, 0, 1]), (up, A, &[1, 2, 3])]), 7, "a.b").unwrap().is_err());
        let mut none = reply(7, "a.b", &[]);
        none[3] |= 3;
        assert_eq!(answer(&none, 7, "a.b"), Some(Err("there is no such name")));
    }

    #[test]
    fn hostile() {
        // Names that point at themselves, forwards, or in a circle of aliases.
        for to in [12, 21, 40, 255] { let _ = answer(&reply(7, "a.b", &[(&[0xC0, to], A, &[1, 2, 3, 4])]), 7, "a.b"); }
        assert!(answer(&reply(7, "a.b", &[(&[0xC0, 12], CNAME, &[0xC0, 12])]), 7, "a.b").unwrap().is_err());
        let good = reply(7, "a.b", &[(&[0xC0, 12], A, &[1, 2, 3, 4])]);
        for n in 0..good.len() { let _ = answer(&good[..n], 7, "a.b"); }
        for i in 0..20_000 {
            let mut b = good.clone();
            for (k, x) in crate::noise(i, 4).chunks(2).map(|c| (c[0] as usize % good.len(), c[1])) { b[k] = x }
            let _ = answer(&b, 7, "a.b");
        }
        for bad in ["", ".", "a..b", "a b", "a.b.", "é.com", &"a".repeat(64), &"a.".repeat(200)] { assert!(question(1, bad).is_none(), "{bad}") }
    }

    #[test]
    fn falls_through_and_ignores_forgeries() {
        let (dead, live) = (UdpSocket::bind("127.0.0.1:0").unwrap(), UdpSocket::bind("127.0.0.1:0").unwrap());
        let servers = [dead.local_addr().unwrap(), live.local_addr().unwrap()];
        let t = std::thread::spawn(move || {
            let mut b = [0; 512];
            let (_, who) = live.recv_from(&mut b).unwrap();
            let id = u16::from_be_bytes([b[0], b[1]]);
            for (id, a) in [(id ^ 1, 66), (id, 1)] { live.send_to(&reply(id, "a.b", &[(&[0xC0, 12], A, &[a, 2, 3, 4])]), who).unwrap(); }
        });
        assert_eq!(resolve_at("a.b", &servers, Duration::from_millis(300)).unwrap(), [Ipv4Addr::new(1, 2, 3, 4)]);
        t.join().unwrap();
        assert!(resolve("a.b", &[]).is_err());
        assert_eq!(resolve("1.2.3.4", &[]).unwrap(), [Ipv4Addr::new(1, 2, 3, 4)]);
    }
}
