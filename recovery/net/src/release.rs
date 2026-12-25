// SPDX-License-Identifier: MIT
//! The newest system on GitHub, and its download.
//!
//! `releases/latest/download/NAME` needs no API and no account. It redirects
//! to the address with the release's tag, which is what gets downloaded: a
//! release published in between can't mix two systems.

use std::{io::{self, Read}, net::Ipv4Addr, sync::Arc, time::Duration};

use crate::{http::{self, Answer}, tls::{Dial, Tls}, wrong};

const REPO: &str = "luisbaker/AzulejoOS";
const IMAGE: &str = "AzulejoOS-cheetah.img.zst";
const MAX_SIZE: u64 = 32 << 30;
/// Failures in a row, with almost nothing received between them.
const TRIES: u32 = 8;
/// A megabyte more is progress, and the count starts again.
const PROGRESS: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// The release's tag, if GitHub told it.
    pub version: Option<String>,
    /// Of the file to download, in bytes.
    pub size: u64,
    /// Of the same file, in lower case. `Phone::install` checks it.
    pub sha256: String,
    url: String,
    etag: Option<String>,
}

#[derive(Clone)]
pub struct Client { net: Arc<dyn Dial>, pause: Duration }

enum Fail { /** Worth another try. */ Again(io::Error), Stop(io::Error) }
impl From<io::Error> for Fail { fn from(e: io::Error) -> Self { Fail::Again(e) } }

impl Client {
    /// `dns`: the name servers from [`crate::dhcp::Lease`].
    pub fn new(dns: Vec<Ipv4Addr>) -> io::Result<Client> { Ok(Client { net: Arc::new(Tls::new(dns)?), pause: Duration::from_secs(1) }) }

    /// The newest release marked "latest". It must have the image and its
    /// `.sha256`.
    pub fn latest(&self) -> io::Result<Release> { self.find(REPO, IMAGE) }

    fn find(&self, repo: &str, name: &str) -> io::Result<Release> {
        let sum = self.retry(|| {
            let a = self.get(&format!("https://github.com/{repo}/releases/latest/download/{name}.sha256"), None)?;
            let version = a.path.iter().find_map(|u| tag(&u.host, &u.path, repo));
            let sha256 = checksum(&a.small(4096)?, name).ok_or_else(|| Fail::Stop(wrong("The release's checksum can't be read")))?;
            Ok((version, sha256))
        })?;
        let (version, sha256) = sum;
        let url = match &version { Some(v) => format!("https://github.com/{repo}/releases/download/{v}/{name}"), None => format!("https://github.com/{repo}/releases/latest/download/{name}") };
        let (size, etag) = self.retry(|| {
            let a = self.get(&url, Some((0, Some(0))))?;
            let size = match a.head.status { 206 => a.head.range()?.filter(|r| r.0 == 0).map(|r| r.2), _ => a.head.length()? };
            Ok((size.ok_or_else(|| wrong("The server didn't tell the size"))?, a.head.get("etag")?.map(String::from)))
        })?;
        if size == 0 || size > MAX_SIZE { return Err(wrong("The system's size can't be right")) }
        Ok(Release { version, size, sha256, url, etag })
    }

    /// The file as it is on GitHub, for `Incoming::open`. After a break in
    /// the network it goes on by itself from where it stopped.
    pub fn open(&self, release: &Release) -> io::Result<Download> {
        let mut d = Download { client: self.clone(), release: release.clone(), at: 0, mark: 0, tries: 0, answer: None, dead: None };
        d.connect()?;
        Ok(d)
    }

    fn get(&self, url: &str, range: Option<(u64, Option<u64>)>) -> Result<Answer, Fail> {
        let a = http::get(&*self.net, url, range)?;
        match a.head.status {
            200 | 206 => Ok(a),
            404 | 410 => Err(Fail::Stop(io::Error::new(io::ErrorKind::NotFound, "There is no system to download yet"))),
            416 => Err(Fail::Stop(changed())),
            s => Err(Fail::Again(io::Error::other(format!("The server answered {s}")))),
        }
    }

    fn retry<T>(&self, f: impl Fn() -> Result<T, Fail>) -> io::Result<T> {
        for n in 0.. {
            match f() {
                Ok(t) => return Ok(t),
                Err(Fail::Stop(e)) => return Err(e),
                Err(Fail::Again(e)) if n == 2 => return Err(e),
                Err(Fail::Again(_)) => std::thread::sleep(self.pause * 2),
            }
        }
        unreachable!()
    }
}

fn changed() -> io::Error { wrong("The file on the server changed during the download. Start again") }

pub struct Download { client: Client, release: Release, at: u64, mark: u64, tries: u32, answer: Option<Answer>, dead: Option<String> }

impl Download {
    /// How much has come so far, of `Release::size`.
    pub fn received(&self) -> u64 { self.at }

    fn connect(&mut self) -> io::Result<()> {
        loop {
            match self.ask() {
                Ok(a) => { self.answer = Some(a); return Ok(()) }
                Err(Fail::Again(e)) => self.failed(e)?,
                Err(Fail::Stop(e)) => { self.dead = Some(e.to_string()); return Err(e) }
            }
        }
    }

    fn ask(&self) -> Result<Answer, Fail> {
        let (r, at) = (&self.release, self.at);
        // From GitHub again each time: the address it redirects to expires.
        let a = self.client.get(&r.url, Some((at, None)))?;
        if a.head.get("etag")? != r.etag.as_deref() { return Err(Fail::Stop(changed())) }
        let (from, to, all) = match a.head.status {
            206 => a.head.range()?.ok_or_else(|| wrong("The server didn't tell which part it sends"))?,
            _ => (0, r.size - 1, a.head.length()?.unwrap_or(r.size)),
        };
        if all != r.size { return Err(Fail::Stop(changed())) }
        if from != at || a.head.length()?.is_some_and(|n| n != to - from + 1) { return Err(Fail::Again(wrong("The server sent another part of the file"))) }
        Ok(a)
    }

    fn failed(&mut self, e: io::Error) -> io::Result<()> {
        self.tries += 1;
        if self.tries > TRIES { self.dead = Some(e.to_string()); return Err(e) }
        self.mark = self.at;
        std::thread::sleep((self.client.pause * (1 << (self.tries - 1))).min(Duration::from_secs(30)));
        Ok(())
    }
}

impl Read for Download {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if let Some(why) = &self.dead { return Err(io::Error::other(why.clone())) }
        let left = self.release.size - self.at;
        if b.is_empty() || left == 0 { return Ok(0) }
        let most = b.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        loop {
            let Some(a) = &mut self.answer else { self.connect()?; continue };
            let e = match a.body.read(&mut b[..most]) {
                Ok(0) => io::Error::new(io::ErrorKind::UnexpectedEof, "The connection was cut"),
                Ok(n) => {
                    self.at += n as u64;
                    if self.at - self.mark >= PROGRESS { self.tries = 0 }
                    return Ok(n);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if crate::is_timeout(&e) => io::Error::new(io::ErrorKind::TimedOut, "The network stopped answering"),
                Err(e) => e,
            };
            self.answer = None;
            self.failed(e)?;
        }
    }
}

/// The tag, from GitHub's own address of a release's file.
fn tag(host: &str, path: &str, repo: &str) -> Option<String> {
    if host != "github.com" { return None }
    let t = path.strip_prefix(&format!("/{repo}/releases/download/"))?.split_once('/')?.0;
    let fine = !t.is_empty() && t.len() <= 100 && !t.starts_with('.') && t.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-+".contains(&c));
    fine.then(|| t.to_string())
}

/// The checksum from a file that `sha256sum` wrote about `name`.
fn checksum(text: &[u8], name: &str) -> Option<String> {
    let mut words = std::str::from_utf8(text).ok()?.lines().next()?.split_whitespace();
    let sum = words.next().filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))?;
    match words.next() { Some(n) if n.trim_start_matches('*').rsplit('/').next() != Some(name) => None, _ => Some(sum.to_ascii_lowercase()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::tests::Fake;

    const N: usize = 3 << 20;
    fn file() -> Vec<u8> { crate::noise(1, N) }
    fn client(play: impl Fn(usize, &str) -> Vec<u8> + Send + 'static) -> (Client, Arc<std::sync::Mutex<Vec<String>>>) {
        let f = Fake::new(play);
        let asked = f.asked.clone();
        (Client { net: Arc::new(f), pause: Duration::from_millis(1) }, asked)
    }
    fn from(q: &str) -> usize { q.split("Range: bytes=").nth(1).unwrap().split('-').next().unwrap().parse().unwrap() }
    fn part(f: &[u8], at: usize, send: usize, etag: &str) -> Vec<u8> {
        let head = format!("HTTP/1.1 206 X\r\nETag: {etag}\r\nContent-Range: bytes {at}-{}/{}\r\nContent-Length: {}\r\n\r\n", f.len() - 1, f.len(), f.len() - at);
        [head.as_bytes(), &f[at..f.len().min(at + send)]].concat()
    }
    fn release() -> Release { Release { version: None, size: N as u64, sha256: "0".repeat(64), url: "https://github.com/x".into(), etag: Some("\"1\"".into()) } }

    #[test]
    fn finds_the_newest() {
        let sum = "AB".repeat(32);
        let body = format!("{sum}  {IMAGE}\n");
        let (c, asked) = client(move |i, q| {
            let to = |l: &str| format!("HTTP/1.1 302 X\r\nLocation: {l}\r\n\r\n").into_bytes();
            match i {
                0 => to(&format!("https://github.com/{REPO}/releases/download/v1.2/{IMAGE}.sha256")),
                1 | 3 => to("https://files.example/signed?key=1"),
                2 => format!("HTTP/1.1 200 X\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes(),
                _ => { assert!(q.contains("Range: bytes=0-0\r\n")); b"HTTP/1.1 206 X\r\nETag: \"1\"\r\nContent-Range: bytes 0-0/777\r\nContent-Length: 1\r\n\r\nx".to_vec() }
            }
        });
        let r = c.latest().unwrap();
        assert_eq!((r.version.as_deref(), r.size, r.sha256, r.etag.as_deref()), (Some("v1.2"), 777, "ab".repeat(32), Some("\"1\"")));
        let asked = asked.lock().unwrap();
        assert!(asked[0].starts_with(&format!("GET /{REPO}/releases/latest/download/{IMAGE}.sha256 HTTP/1.1\r\n")));
        assert!(asked[3].starts_with(&format!("GET /{REPO}/releases/download/v1.2/{IMAGE} HTTP/1.1\r\n")));

        let (c, asked) = client(|_, _| b"HTTP/1.1 404 X\r\nContent-Length: 0\r\n\r\n".to_vec());
        assert_eq!(c.latest().unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(asked.lock().unwrap().len(), 1);
        let (c, asked) = client(|_, _| b"HTTP/1.1 503 X\r\nContent-Length: 0\r\n\r\n".to_vec());
        assert!(c.latest().is_err());
        assert_eq!(asked.lock().unwrap().len(), 3);
    }

    #[test]
    fn goes_on_after_a_cut() {
        // Each connection breaks sooner or later, one refuses, one is wrong.
        let (c, asked) = client(|i, q| match i {
            1 => vec![],
            2 => b"HTTP/1.1 502 X\r\n\r\n".to_vec(),
            3 => part(&file(), 0, N, "\"1\""), // not the part we asked for
            _ => part(&file(), from(q), 1_000_000, "\"1\""),
        });
        let mut got = Vec::new();
        let mut d = c.open(&release()).unwrap();
        d.read_to_end(&mut got).unwrap();
        assert!(got == file());
        assert_eq!((d.received(), d.read(&mut [0; 9]).unwrap()), (N as u64, 0));
        assert_eq!(asked.lock().unwrap().iter().map(|q| from(q)).collect::<Vec<_>>(), [0, 1_000_000, 1_000_000, 1_000_000, 1_000_000, 2_000_000, 3_000_000]);
    }

    #[test]
    fn never_mixes_two_files() {
        let run = |play: fn(usize, &str) -> Vec<u8>| {
            let (c, asked) = client(play);
            let mut got = Vec::new();
            let mut d = c.open(&release()).unwrap();
            let e = d.read_to_end(&mut got).unwrap_err();
            assert!(d.read(&mut [0; 9]).is_err()); // and it stays that way
            let n = asked.lock().unwrap().len();
            assert_eq!(got.len(), 1000);
            (e.to_string(), n)
        };
        let new_tag = run(|i, q| part(&file(), from(q), 1000, if i == 0 { "\"1\"" } else { "\"2\"" }));
        let new_size = run(|i, q| part(&file()[..if i == 0 { N } else { N - 1 }], from(q), 1000, "\"1\""));
        assert_eq!(new_tag, (changed().to_string(), 2));
        assert_eq!(new_size, new_tag);
        // Nothing but failures: it gives up.
        let gone = run(|i, q| if i == 0 { part(&file(), from(q), 1000, "\"1\"") } else { vec![] });
        assert_eq!(gone.1, 1 + TRIES as usize);
    }

    #[test]
    fn wrong_from_the_start() {
        let whole = |n: usize| move |_: usize, _: &str| [format!("HTTP/1.1 200 X\r\nETag: \"1\"\r\nContent-Length: {n}\r\n\r\n").as_bytes(), &file()].concat();
        let mut got = Vec::new();
        client(whole(N)).0.open(&release()).unwrap().read_to_end(&mut got).unwrap(); // no ranges, no trouble
        assert!(got == file());
        assert!(client(whole(N - 1)).0.open(&release()).is_err());
        assert!(client(|_, _| b"HTTP/1.1 206 X\r\nETag: \"1\"\r\n\r\n".to_vec()).0.open(&release()).is_err());
    }

    #[test]
    fn texts() {
        let s = "0123456789abcdef".repeat(4);
        for good in [format!("{s}  a.zst\n"), format!("{s} *out/a.zst"), s.clone(), format!("{}\r\n", s.to_uppercase())] { assert_eq!(checksum(good.as_bytes(), "a.zst"), Some(s.clone()), "{good}") }
        for bad in ["", "\n", "x", &s[1..], &format!("{s}0"), &format!("{s}  b.zst"), "<html>", &"é".repeat(32)] { assert_eq!(checksum(bad.as_bytes(), "a.zst"), None, "{bad}") }
        assert_eq!(checksum(&[255; 70], "a"), None);
        assert_eq!(tag("github.com", "/a/b/releases/download/v1/x", "a/b").as_deref(), Some("v1"));
        for (h, p) in [("evil.com", "/a/b/releases/download/v1/x"), ("github.com", "/a/b/releases/download/../x"), ("github.com", "/a/b/releases/download/v%201/x"), ("github.com", "/a/c/releases/download/v1/x"), ("github.com", "/a/b/releases/download/v1")] { assert_eq!(tag(h, p, "a/b"), None, "{h}{p}") }
    }

    /// Against the real GitHub: `AZULEJO_TRY="owner/repo file" cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_one() {
        let what = std::env::var("AZULEJO_TRY").unwrap();
        let (repo, name) = what.split_once(' ').unwrap();
        let c = Client::new(vec![[1, 1, 1, 1].into(), [8, 8, 8, 8].into()]).unwrap();
        let r = c.find(repo, name).unwrap();
        let (mut d, mut hash, mut b) = (c.open(&r).unwrap(), ring::digest::Context::new(&ring::digest::SHA256), vec![0; 1 << 16]);
        loop {
            let n = d.read(&mut b).unwrap();
            if n == 0 { break }
            hash.update(&b[..n]);
            if d.received() > r.size / 2 && d.mark == 0 { d.answer = None; d.mark = 1 } // drop the connection halfway
        }
        println!("{r:?}");
        assert_eq!(crate::hex(hash.finish().as_ref()), r.sha256);
    }
}
