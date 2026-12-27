// SPDX-License-Identifier: MIT
//! The USB page. The phone enables an install session and confirms the write.
//! Logs and radio backups use their own diagnostics code.

use std::{fs::File, io::{self, Read}, sync::{atomic::{AtomicU32, Ordering}, Arc}, time::Duration};

use tiny_http::{Header, Method, Request, Response, Server};

use crate::{system::{Incoming, Phone}, Shared, Stage};

const MAX_WRONG: u32 = 10;

struct Page { phone: Phone, shared: Arc<Shared>, host: String, wrong: AtomicU32, ask: Duration }

/// Answers until the server closes. `host` is the address the browser must use.
pub fn serve(server: Server, phone: Phone, shared: Arc<Shared>, host: &str, ask: Duration) {
    let (server, page) = (Arc::new(server), Arc::new(Page { phone, shared, host: host.into(), wrong: AtomicU32::new(0), ask }));
    // Three: the page's other buttons work while a system comes in.
    let threads: Vec<_> = (0..3).map(|_| {
        let (server, page) = (server.clone(), page.clone());
        std::thread::spawn(move || while let Ok(r) = server.recv() { page.handle(r) })
    }).collect();
    for t in threads { let _ = t.join(); }
}

fn header(name: &str, value: &str) -> Header { Header::from_bytes(name, value).unwrap() }
fn text(r: Request, status: u16, words: &str) { let _ = r.respond(Response::from_string(words).with_status_code(status).with_header(header("Content-Type", "text/plain; charset=utf-8"))); }
fn value<'a>(r: &'a Request, name: &'static str) -> &'a str { r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str()).unwrap_or("") }

impl Page {
    fn handle(&self, mut r: Request) {
        // Another site can't reach us through a name of its own.
        if value(&r, "Host") != self.host { return text(r, 403, "Wrong address") }
        let (method, url) = (r.method().clone(), r.url().to_string());
        if (&method, url.as_str()) == (&Method::Get, "/") {
            let _ = r.respond(Response::from_string(include_str!("page.html")).with_header(header("Content-Type", "text/html; charset=utf-8"))
                .with_header(header("Content-Security-Policy", "default-src 'self' blob:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'")));
            return;
        }
        match (&method, url.as_str()) {
            (Method::Post, "/api/install-session") => {
                if value(&r, "X-Azulejo-USB") != "install" {
                    return text(r, 403, "Use the recovery page to start the install");
                }
                let Some(token) = self.shared.usb_token() else {
                    return text(r, 403, "Choose install over USB on the phone first");
                };
                let _ = r.respond(Response::from_string(token).with_header(header("Cache-Control", "no-store")));
                return;
            }
            (Method::Put, "/api/install") => {
                if !self.shared.accept_usb(value(&r, "X-Install-Token")) {
                    return text(r, 403, "Choose install over USB on the phone and try again");
                }
                return match self.install(&mut r) {
                    Ok(()) => text(r, 200, "ok"),
                    Err(e) => text(r, 400, &e.to_string()),
                };
            }
            _ => {}
        }
        if self.wrong.load(Ordering::Relaxed) >= MAX_WRONG { return text(r, 429, "Too many wrong codes. Restart the recovery") }
        // In a header, which other sites aren't allowed to send.
        if value(&r, "X-Code") != self.shared.code {
            self.wrong.fetch_add(1, Ordering::Relaxed);
            return text(r, 401, "That isn't the code on the phone");
        }
        self.wrong.store(0, Ordering::Relaxed);
        match (&method, url.as_str()) {
            (Method::Get, "/api/logs") => text(r, 200, &format!("{}\n\n{}", self.phone.info(), self.phone.logs())),
            (Method::Get, "/api/radio") => {
                let list: Vec<_> = self.phone.radio().iter().map(|(n, d)| serde_json::json!({ "name": n, "bytes": d.bytes })).collect();
                text(r, 200, &serde_json::to_string(&list).unwrap())
            }
            (Method::Get, u) if u.starts_with("/api/radio/") => {
                let all = self.phone.radio();
                match all.iter().find(|(n, _)| Some(*n) == u.strip_prefix("/api/radio/")).map(|(_, d)| (File::open(&d.path), d.bytes)) {
                    Some((Ok(f), n)) => { let _ = r.respond(Response::new(200.into(), vec![], f.take(n), Some(n as usize), None)); }
                    Some((Err(e), _)) => text(r, 500, &e.to_string()),
                    None => text(r, 404, "Not found"),
                }
            }
            _ => text(r, 404, "Not found"),
        }
    }

    fn install(&self, r: &mut Request) -> io::Result<()> {
        let stop = |why: &str| Err(io::Error::other(why.to_string()));
        let sum = value(r, "X-Sha256").to_string();
        if sum.len() != 64 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) { return stop("The SHA-256 is missing") }
        if !self.shared.begin(Stage::Working("Reading the image…".into())) { return stop("An install is already running") }
        let image = Incoming::open(r.as_reader()).inspect_err(|error| {
            self.shared.set(Stage::Failed(error.to_string()));
        })?;
        crate::install(&self.phone, &self.shared, image, &sum, None, self.ask)
    }
}

/// Gives the computer its address on the cable, so nobody has to type one.
/// The answer to a DHCP question, or none.
pub fn dhcp(q: &[u8]) -> Option<Vec<u8>> {
    if q.len() < 240 || q[0] != 1 || q[1..3] != [1, 6] || q[236..240] != [99, 130, 83, 99] { return None }
    let mut kind = 0;
    let mut o = &q[240..];
    while let [code, rest @ ..] = o {
        match (*code, rest) {
            (255, _) => break,
            (0, r) => o = r,
            (c, [n, r @ ..]) if r.len() >= *n as usize => {
                if c == 53 && *n == 1 { kind = r[0] }
                o = &r[*n as usize..];
            }
            _ => return None,
        }
    }
    let reply = match kind { 1 => 2, 3 => 5, _ => return None };
    let mut a = vec![0; 240];
    a[..4].copy_from_slice(&[2, 1, 6, 0]);
    a[4..8].copy_from_slice(&q[4..8]);
    a[10] = 0x80;
    a[16..20].copy_from_slice(&[172, 16, 42, 2]);
    a[20..24].copy_from_slice(&[172, 16, 42, 1]);
    a[28..44].copy_from_slice(&q[28..44]);
    a[236..240].copy_from_slice(&[99, 130, 83, 99]);
    // No router and no DNS: the computer keeps its own internet.
    a.extend([53, 1, reply, 54, 4, 172, 16, 42, 1, 51, 4, 0, 1, 0x51, 0x80, 1, 4, 255, 255, 255, 0, 255]);
    a.resize(300, 0);
    Some(a)
}

