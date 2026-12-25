// SPDX-License-Identifier: MIT
//! Just enough HTTP/1.1 to download a file: one GET per connection.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    time::{Duration, Instant},
};

use crate::{tls::{Dial, Stream}, wrong};

const MAX_REDIRECTS: usize = 5;
const MAX_HEAD: usize = 64 << 10;
/// The longest that a head, or a small page, may take in all.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Url { pub host: String, pub port: u16, pub path: String }

impl Url {
    /// Only https, and nothing that could break out of the request.
    pub fn parse(s: &str) -> Option<Url> {
        if s.len() > 8192 || !s.bytes().all(|c| c.is_ascii_graphic()) { return None }
        let rest = s.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).map(|_| &s[8..])?;
        let rest = rest.split('#').next()?;
        let (site, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let (host, port) = match site.split_once(':') { Some((h, p)) if p.bytes().all(|c| c.is_ascii_digit()) => (h, p.parse().ok()?), Some(_) => return None, None => (site, 443) };
        if host.is_empty() || host.len() > 253 || port == 0 || !host.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'.') { return None }
        Some(Url { host: host.to_ascii_lowercase(), port, path: if path.starts_with('/') { path.into() } else { format!("/{path}") } })
    }
    /// Where a redirect from here leads.
    fn join(&self, to: &str) -> Option<Url> {
        if to.starts_with('/') && !to.starts_with("//") { Url::parse(&format!("https://{}:{}{to}", self.host, self.port)) } else { Url::parse(to) }
    }
}

pub(crate) struct Head { pub status: u16, headers: Vec<(String, String)> }

impl Head {
    fn read(r: &mut impl BufRead, until: Instant) -> io::Result<Head> {
        let mut left = MAX_HEAD;
        let first = line(r, &mut left, until)?;
        let status = first.strip_prefix("HTTP/1.").filter(|l| l.len() >= 5 && matches!(l.as_bytes()[..2], [b'0' | b'1', b' ']) && l.as_bytes().get(5).is_none_or(|c| *c == b' '))
            .and_then(|l| l.get(2..5)).filter(|s| s.bytes().all(|c| c.is_ascii_digit())).and_then(|s| s.parse().ok()).ok_or_else(|| wrong("The server didn't answer in HTTP"))?;
        let mut headers = Vec::new();
        loop {
            let l = line(r, &mut left, until)?;
            if l.is_empty() { return Ok(Head { status, headers }) }
            let (n, v) = l.split_once(':').filter(|(n, _)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_graphic())).ok_or_else(|| wrong("The server's answer is damaged"))?;
            if headers.len() == 100 { return Err(wrong("The server's answer is too long")) }
            headers.push((n.to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    /// A header; an error if it is there twice and says different things.
    pub fn get(&self, name: &str) -> io::Result<Option<&str>> {
        let mut all = self.headers.iter().filter(|h| h.0 == name).map(|h| h.1.as_str());
        let first = all.next();
        if all.any(|v| Some(v) != first) { return Err(wrong(format!("The server sent two answers for {name}"))) }
        Ok(first)
    }
    pub fn length(&self) -> io::Result<Option<u64>> {
        self.get("content-length")?.map(|v| number(v).ok_or_else(|| wrong("The server sent a wrong length"))).transpose()
    }
    /// The first and last byte and the whole size, from Content-Range.
    pub fn range(&self) -> io::Result<Option<(u64, u64, u64)>> {
        let Some(v) = self.get("content-range")? else { return Ok(None) };
        let read = || {
            let (part, all) = v.strip_prefix("bytes ")?.split_once('/')?;
            let (from, to) = part.split_once('-')?;
            Some((number(from)?, number(to)?, number(all)?)).filter(|(f, t, a)| f <= t && t < a)
        };
        read().map(Some).ok_or_else(|| wrong("The server sent a wrong range"))
    }
}

fn number(s: &str) -> Option<u64> { if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) { s.parse().ok() } else { None } }

fn line(r: &mut impl BufRead, left: &mut usize, until: Instant) -> io::Result<String> {
    let mut out = Vec::new();
    loop {
        if Instant::now() > until { return Err(io::Error::new(io::ErrorKind::TimedOut, "The server is too slow")) }
        let b = match r.fill_buf() { Ok(b) => b, Err(e) if e.kind() == io::ErrorKind::Interrupted => continue, Err(e) => return Err(e) };
        if b.is_empty() { return Err(cut()) }
        let (n, end) = match b.iter().position(|c| *c == b'\n') { Some(i) => (i + 1, true), None => (b.len(), false) };
        if n > *left { return Err(wrong("The server's answer is too long")) }
        *left -= n;
        out.extend_from_slice(&b[..n]);
        r.consume(n);
        if end { break }
    }
    out.pop();
    if out.last() == Some(&b'\r') { out.pop(); }
    if out.iter().any(|c| *c < b' ' && *c != b'\t' || *c == 127) { return Err(wrong("The server's answer is damaged")) }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn cut() -> io::Error { io::Error::new(io::ErrorKind::UnexpectedEof, "The connection was cut") }

enum Kind { Length(u64), Chunked { left: u64, first: bool }, Close }

/// What follows the head. An early end is an error, never a short file.
pub(crate) struct Body<R> { from: R, kind: Kind }

impl<R: BufRead> Body<R> {
    fn new(from: R, head: &Head) -> io::Result<Self> {
        let kind = match (head.get("transfer-encoding")?, head.length()?) {
            _ if matches!(head.status, 204 | 304) => Kind::Length(0),
            (None, Some(n)) => Kind::Length(n),
            (None, None) => Kind::Close,
            (Some(t), None) if t.eq_ignore_ascii_case("chunked") => Kind::Chunked { left: 0, first: true },
            _ => return Err(wrong("The server sends in a way that isn't supported")),
        };
        Ok(Body { from, kind })
    }
}

impl<R: BufRead> Read for Body<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() { return Ok(0) }
        if let Kind::Chunked { left: left @ 0, first } = &mut self.kind {
            let (mut room, until) = (4096, Instant::now() + PATIENCE);
            if !*first && !line(&mut self.from, &mut room, until)?.is_empty() { return Err(wrong("A part has the wrong length")) }
            *first = false;
            let l = line(&mut self.from, &mut room, until)?;
            let size = l.split(';').next().unwrap_or("").trim();
            if size.is_empty() || size.len() > 15 || !size.bytes().all(|c| c.is_ascii_hexdigit()) { return Err(wrong("A part has no length")) }
            *left = u64::from_str_radix(size, 16).map_err(|_| wrong("A part has no length"))?;
            if *left == 0 {
                while !line(&mut self.from, &mut room, until)?.is_empty() {}
                self.kind = Kind::Length(0);
            }
        }
        let left = match &mut self.kind { Kind::Close => return self.from.read(b), Kind::Length(n) => n, Kind::Chunked { left, .. } => left };
        if *left == 0 { return Ok(0) }
        let most = b.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
        let n = self.from.read(&mut b[..most])?;
        if n == 0 { return Err(cut()) }
        *left -= n as u64;
        Ok(n)
    }
}

pub(crate) struct Answer { pub head: Head, pub body: Body<BufReader<Box<dyn Stream>>>, /** Every address on the way. */ pub path: Vec<Url> }

/// `range`: the first byte wanted, and the last if not all the rest.
pub(crate) fn get(net: &dyn Dial, url: &str, range: Option<(u64, Option<u64>)>) -> io::Result<Answer> {
    let mut path = vec![Url::parse(url).ok_or_else(|| wrong("not an https address"))?];
    loop {
        let u = &path[path.len() - 1];
        let mut s = net.dial(&u.host, u.port)?;
        let port = if u.port == 443 { String::new() } else { format!(":{}", u.port) };
        let range = range.map(|(a, b)| format!("Range: bytes={a}-{}\r\n", b.map(|b| b.to_string()).unwrap_or_default())).unwrap_or_default();
        s.write_all(format!("GET {} HTTP/1.1\r\nHost: {}{port}\r\nUser-Agent: AzulejoOS\r\nAccept: */*\r\nAccept-Encoding: identity\r\n{range}Connection: close\r\n\r\n", u.path, u.host).as_bytes())?;
        s.flush()?;
        let (mut r, until) = (BufReader::with_capacity(64 << 10, s), Instant::now() + PATIENCE);
        let mut head = Head::read(&mut r, until)?;
        for _ in 0..4 { if (100..200).contains(&head.status) { head = Head::read(&mut r, until)? } }
        if matches!(head.status, 301 | 302 | 303 | 307 | 308) {
            if path.len() > MAX_REDIRECTS { return Err(wrong("The server redirects too many times")) }
            let to = head.get("location")?.and_then(|l| u.join(l)).ok_or_else(|| wrong("The server redirects to an address that isn't safe"))?;
            path.push(to);
            continue;
        }
        return Ok(Answer { body: Body::new(r, &head)?, head, path });
    }
}

impl Answer {
    /// The whole body, if it is small.
    pub fn small(mut self, most: usize) -> io::Result<Vec<u8>> {
        let (mut out, mut b, until) = (Vec::new(), [0; 4096], Instant::now() + PATIENCE);
        loop {
            match self.body.read(&mut b) {
                Ok(0) => return Ok(out),
                Ok(n) if out.len() + n > most => return Err(wrong("The server's answer is too long")),
                Ok(n) => out.extend_from_slice(&b[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
            if Instant::now() > until { return Err(io::Error::new(io::ErrorKind::TimedOut, "The server is too slow")) }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{net::{SocketAddr, TcpListener, TcpStream}, sync::{Arc, Mutex}};

    /// A plain server on this computer that plays every host. `play` gets the
    /// host and the request, and gives the bytes to send before hanging up.
    pub struct Fake { at: SocketAddr, pub asked: Arc<Mutex<Vec<String>>> }
    impl Fake {
        pub fn new(play: impl Fn(usize, &str) -> Vec<u8> + Send + 'static) -> Fake {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let (at, asked) = (l.local_addr().unwrap(), Arc::new(Mutex::new(Vec::new())));
            let seen = asked.clone();
            std::thread::spawn(move || for (i, s) in l.incoming().enumerate() {
                let Ok(mut s) = s else { return };
                let (mut q, mut b) = (Vec::new(), [0; 4096]);
                while !q.ends_with(b"\r\n\r\n") { match s.read(&mut b) { Ok(n) if n > 0 => q.extend_from_slice(&b[..n]), _ => break } }
                let q = String::from_utf8(q).unwrap();
                seen.lock().unwrap().push(q.clone());
                let _ = s.write_all(&play(i, &q));
            });
            Fake { at, asked }
        }
    }
    impl Dial for Fake {
        fn dial(&self, _: &str, _: u16) -> io::Result<Box<dyn Stream>> {
            let s = TcpStream::connect(self.at)?;
            s.set_read_timeout(Some(Duration::from_secs(5)))?;
            Ok(Box::new(s))
        }
    }
    fn fetch(answer: &'static [u8]) -> io::Result<Vec<u8>> { get(&Fake::new(move |_, _| answer.to_vec()), "https://a.b/", None)?.small(100) }

    #[test]
    fn addresses() {
        let u = |s| Url::parse(s).map(|u| (u.host, u.port, u.path));
        assert_eq!(u("https://A.b/c?d=/e#f"), Some(("a.b".into(), 443, "/c?d=/e".into())));
        assert_eq!(u("HTTPS://a.b:8443?x"), Some(("a.b".into(), 8443, "/?x".into())));
        for bad in ["http://a.b/", "https://", "https:///x", "https://a b/", "https://a.b/\r\nX: y", "https://me:pw@a.b/", "https://a.b:0/", "https://a.b:99999/", "https://a.b:+1/", "https://é/", "ftp://a", "https:/", "/x", ""] { assert_eq!(u(bad), None, "{bad}") }
        let at = Url::parse("https://a.b/c").unwrap();
        assert_eq!(at.join("/x").unwrap().host, "a.b");
        assert_eq!(at.join("https://d.e/x").unwrap().host, "d.e");
        for bad in ["//d.e/x", "http://a.b/x", "x", "", "/a b"] { assert!(at.join(bad).is_none(), "{bad}") }
    }

    #[test]
    fn bodies() {
        assert_eq!(fetch(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhelloEXTRA").unwrap(), b"hello");
        assert_eq!(fetch(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200\r\nTransfer-Encoding: Chunked\r\n\r\n3;x=y\r\nhel\r\n02\r\nlo\r\n0\r\nT: x\r\n\r\n").unwrap(), b"hello");
        assert_eq!(fetch(b"HTTP/1.0 200 OK\r\n\r\nhello").unwrap(), b"hello");
        for bad in [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nhello"[..], b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nhello!",
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\nhello",
            b"HTTP/1.1 200 OK\r\nContent-Length: -5\r\n\r\nhello", b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n\r\nhello", b"HTTP/1.1 200 OK\r\nContent-Length: 101\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nhello\r\n0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFFFFFFFFFFFFF\r\nhello",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\nhello", b"HTTP/2 200\r\n\r\n", b"HTTP/1.1 2000 OK\r\n\r\n", b"HTTP/1.1 \xC3\xA9\xC3\xA9\r\n\r\n", b"SSH-2.0\r\n", b"HTTP/1.1 200 OK\r\nno colon\r\n\r\n", b"HTTP/1.1 200 OK\r\nA: \0\r\n\r\n", b"",
        ] { assert!(fetch(bad).is_err(), "{}", String::from_utf8_lossy(bad)) }
        assert!(get(&Fake::new(|_, _| [&b"HTTP/1.1 200 OK\r\n"[..], &b"A: b\r\n".repeat(101), b"\r\n"].concat()), "https://a.b/", None).is_err());
        assert!(get(&Fake::new(|_, _| [&b"HTTP/1.1 200 OK\r\nA: "[..], &vec![b'x'; MAX_HEAD]].concat()), "https://a.b/", None).is_err());
        assert!(get(&Fake::new(|_, _| b"HTTP/1.1 200 OK\r\n\r\ntoo long".to_vec()), "https://a.b/", None).unwrap().small(7).is_err());
    }

    #[test]
    fn never_panics() {
        let good = b"HTTP/1.1 206 X\r\nContent-Range: bytes 0-4/5\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
        for i in 0..20_000 {
            let mut b = good.to_vec();
            for c in crate::noise(i, 6).chunks(2) { b[c[0] as usize % good.len()] = c[1] }
            let mut r = &b[..];
            let Ok(h) = Head::read(&mut r, Instant::now() + PATIENCE) else { continue };
            let _ = h.range();
            if let Ok(b) = Body::new(r, &h) { let _ = b.take(1000).read_to_end(&mut Vec::new()); }
        }
    }

    #[test]
    fn redirects() {
        let to = |l: &str| format!("HTTP/1.1 302 Found\r\nLocation: {l}\r\nContent-Length: 0\r\n\r\n").into_bytes();
        let f = Fake::new(move |i, _| if i == 0 { to("https://c.d/x?y=z") } else { b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec() });
        let a = get(&f, "https://a.b/", Some((3, None))).unwrap();
        assert_eq!(a.path[1], Url::parse("https://c.d/x?y=z").unwrap());
        assert_eq!(a.small(10).unwrap(), b"ok");
        let asked = f.asked.lock().unwrap().clone();
        assert!(asked[1].starts_with("GET /x?y=z HTTP/1.1\r\nHost: c.d\r\nUser-Agent: AzulejoOS\r\n") && asked[1].contains("\r\nRange: bytes=3-\r\n"));

        for bad in ["http://c.d/", "", "file:///etc/passwd", "//c.d/"] { assert!(get(&Fake::new(move |_, _| to(bad)), "https://a.b/", None).is_err(), "{bad}") }
        let f = Fake::new(move |_, _| to("/again"));
        assert!(get(&f, "https://a.b/", None).is_err());
        assert_eq!(f.asked.lock().unwrap().len(), MAX_REDIRECTS + 1);
    }

    #[test]
    fn ranges() {
        let r = |v: &str| Head { status: 206, headers: vec![("content-range".into(), v.into())] }.range();
        assert_eq!(r("bytes 5-9/10").unwrap(), Some((5, 9, 10)));
        for bad in ["bytes 5-10/10", "bytes 9-5/10", "bytes 5-9/*", "bytes */10", "5-9/10", "bytes 5-9", "bytes -1-9/10"] { assert!(r(bad).is_err(), "{bad}") }
    }
}
