// SPDX-License-Identifier: MIT
//! The service itself: the modem's two channels, one for each SIM, and what
//! it says to the rest of the system in its folder under /run.

#[cfg(not(unix))]
fn main() { eprintln!("this service only runs on the phone") }

#[cfg(unix)]
fn main() {
    if let Err(e) = phone::run() {
        eprintln!("azulejo-modemd: {e}");
        std::process::exit(1);
    }
}

#[cfg(unix)]
mod phone {
    use std::{
        env, fs::{self, File}, io::{self, BufRead, BufReader, Read, Write}, mem,
        os::{fd::{AsRawFd, FromRawFd, OwnedFd, RawFd}, unix::{ffi::OsStrExt, fs::{FileTypeExt, OpenOptionsExt, PermissionsExt}, net::{UnixListener, UnixStream}}},
        path::{Path, PathBuf}, time::{Duration, Instant},
    };

    use azulejo_modem::{sit::{self, Message}, stack::{Sim, Stack, Wanted}};
    use serde_json::{json, Value};

    const LIMIT: Duration = Duration::from_secs(10);
    /// A connection takes the network's time.
    const LONG_LIMIT: Duration = Duration::from_secs(45);
    const GET_STATE: u32 = 0x6f27;
    const ONLINE: i32 = 4;

    fn at(name: &str, or: &str) -> PathBuf { env::var_os(name).map_or_else(|| or.into(), PathBuf::from) }
    fn done(result: i32) -> io::Result<i32> { if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) } }

    /// A channel of the modem, or the socket that stands for one in tests.
    fn open(path: &Path) -> io::Result<File> {
        if !fs::metadata(path)?.file_type().is_socket() {
            return fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path);
        }
        unsafe {
            let socket = OwnedFd::from_raw_fd(done(libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0))?);
            let mut to: libc::sockaddr_un = mem::zeroed();
            to.sun_family = libc::AF_UNIX as _;
            let name = path.as_os_str().as_bytes();
            if name.len() >= to.sun_path.len() { return Err(io::ErrorKind::InvalidInput.into()) }
            for (to, from) in to.sun_path.iter_mut().zip(name) { *to = *from as _ }
            done(libc::connect(socket.as_raw_fd(), (&raw const to).cast(), mem::size_of_val(&to) as _))?;
            done(libc::fcntl(socket.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK))?;
            Ok(File::from(socket))
        }
    }

    fn online() -> io::Result<()> {
        let path = at("AZULEJO_MODEM_STATE", "/dev/umts_boot0");
        if path.as_os_str() == "none" { return Ok(()) }
        let start = Instant::now();
        let file = fs::OpenOptions::new().read(true).write(true).open(path)?;
        while unsafe { libc::ioctl(file.as_raw_fd(), GET_STATE as _, 0) } != ONLINE {
            if start.elapsed() > Duration::from_secs(120) { return Err(io::Error::other("the modem didn't start")) }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn clock() -> [u8; 6] {
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut t: libc::tm = mem::zeroed();
            libc::localtime_r(&now, &mut t);
            [(t.tm_year % 100) as u8, t.tm_mon as u8 + 1, t.tm_mday as u8, t.tm_hour as u8, t.tm_min as u8, t.tm_sec as u8]
        }
    }

    struct Line { file: File, socket: bool, trace: bool, stack: Stack, token: u32, since: Instant, limit: Duration }

    impl Line {
        fn send(&mut self) -> io::Result<()> {
            if let Some((id, data)) = self.stack.next() {
                self.token = self.token.wrapping_add(1);
                let raw = sit::request(id, self.token, &data).ok_or_else(|| io::Error::other(format!("{id:04x} may not be sent")))?;
                if self.file.write(&raw)? != raw.len() { return Err(io::Error::other("a message was cut")) }
                self.since = Instant::now();
                self.limit = if id == sit::DATA_START { LONG_LIMIT } else { LIMIT };
            }
            Ok(())
        }
        fn read(&mut self) -> io::Result<()> {
            let mut buffer = [0; 65536];
            loop {
                match self.file.read(&mut buffer) {
                    // A channel of the modem says so when nothing waits.
                    Ok(0) if !self.socket => return Ok(()),
                    Ok(0) => return Err(io::Error::other("the modem is gone")),
                    Ok(n) => match sit::message(&buffer[..n]) {
                        // An answer that came too late is for nobody.
                        Some(Message::Answer { token, .. }) if token != self.token => {}
                        Some(message) => {
                            // Numbers and lengths only, never the content.
                            if self.trace { println!("{message:?}") }
                            self.stack.take(message);
                        }
                        None => eprintln!("a message of {n} bytes can't be read"),
                    },
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
        }
    }

    /// What the owner chose; mobile data abroad is off unless it says so.
    fn wanted(path: &Path) -> Wanted {
        let saved: Value = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let is = |key: &str, or: bool| saved[key].as_bool().unwrap_or(or);
        Wanted { radio: is("radio", true), data: is("data", true), data_abroad: is("data_abroad", false) }
    }

    fn replace(path: &Path, text: &[u8], mode: u32) -> io::Result<()> {
        let new = path.with_extension("new");
        let _ = fs::remove_file(&new);
        fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&new)?.write_all(text)?;
        fs::set_permissions(&new, fs::Permissions::from_mode(mode))?;
        fs::rename(&new, path)
    }

    /// The SIM that counts: one on a network, or else one that's ready.
    fn main_line(lines: &[Line]) -> usize {
        let rank = |s: &Stack| (s.packet.on_network() || s.voice.on_network(), s.sim == Sim::Ready, !matches!(s.sim, Sim::Absent | Sim::Unknown));
        (0..lines.len()).rev().max_by_key(|i| rank(&lines[*i].stack)).unwrap_or(0)
    }

    fn status(lines: &[Line]) -> Value {
        let one = |s: &Stack| {
            let place = if s.packet.on_network() { s.packet } else if s.voice.on_network() { s.voice } else { s.packet };
            json!({
                "present": true, "radio": match s.radio { Some(true) => "on", Some(false) => "off", None => "unknown" },
                "sim": { "state": s.sim.name() }, "registration": place.name(), "tech": place.tech(),
                "state": if place.on_network() { "registered" } else { "searching" },
                "signal": if place.on_network() { s.signal } else { 0 }, "plmn": s.plmn, "operator_name": s.operator,
                "operator": if s.operator.is_empty() { &s.plmn } else { &s.operator },
                "data": s.connection.is_some(), "data_available": s.access().is_some(),
                // Not made yet.
                "voice": false, "sms": false, "ims": "off",
            })
        };
        let main = main_line(lines);
        json!({ "modem": one(&lines[main].stack), "sims": lines.iter().map(|l| one(&l.stack)).collect::<Vec<_>>(), "main": main, "calls": [] })
    }

    fn group(path: &Path) {
        let (Ok(name), Ok(path)) = (std::ffi::CString::new(env::var("AZULEJO_MODEM_GROUP").unwrap_or("wheel".into())), std::ffi::CString::new(path.as_os_str().as_bytes())) else { return };
        unsafe {
            let group = libc::getgrnam(name.as_ptr());
            if !group.is_null() { libc::chown(path.as_ptr(), u32::MAX, (*group).gr_gid); }
        }
    }

    /// One question a connection, as one line of JSON.
    fn serve(client: UnixStream, lines: &mut [Line], wanted: &mut Wanted, saved: &Path) -> io::Result<()> {
        client.set_nonblocking(false)?;
        client.set_read_timeout(Some(Duration::from_millis(500)))?;
        client.set_write_timeout(Some(Duration::from_millis(500)))?;
        let mut line = String::new();
        BufReader::new((&client).take(4096)).read_line(&mut line)?;
        let asked: Value = serde_json::from_str(&line).unwrap_or_default();
        let choice = match asked["action"].as_str() { Some("radio") => Some(&mut wanted.radio), Some("data") => Some(&mut wanted.data), Some("data_abroad") => Some(&mut wanted.data_abroad), _ => None };
        let answer = match (choice, asked["on"].as_bool()) {
            _ if asked["action"] == "status" => json!({ "ok": true, "result": status(lines) }),
            (Some(choice), Some(on)) => {
                *choice = on;
                let text = json!({ "radio": wanted.radio, "data": wanted.data, "data_abroad": wanted.data_abroad }).to_string();
                replace(saved, text.as_bytes(), 0o600)?;
                share(lines, *wanted);
                json!({ "ok": true, "result": {} })
            }
            _ => json!({ "ok": false, "error": "unknown request" }),
        };
        writeln!(&client, "{answer}")
    }

    /// Mobile data goes through one SIM.
    fn share(lines: &mut [Line], wanted: Wanted) {
        let main = main_line(lines);
        for (i, line) in lines.iter_mut().enumerate() { line.stack.want(Wanted { data: wanted.data && i == main, ..wanted }) }
    }

    pub fn run() -> io::Result<()> {
        let folder = at("AZULEJO_MODEM_RUN", "/run/azulejo-modem");
        let saved = at("AZULEJO_MODEM_SAVED", "/var/lib/azulejo/modem.json");
        fs::create_dir_all(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
        if let Some(parent) = saved.parent() { fs::create_dir_all(parent)? }
        let mut wanted = wanted(&saved);

        online()?;
        let start = Instant::now();
        let paths = env::var("AZULEJO_MODEM_LINES").unwrap_or("/dev/umts_ipc0,/dev/umts_ipc1".into());
        let count = paths.split(',').count() as u8;
        let mut lines = paths.split(',').enumerate().map(|(i, path)| Ok(Line {
            file: open(path.as_ref()).map_err(|e| io::Error::other(format!("{path}: {e}")))?,
            trace: env::var_os("AZULEJO_MODEM_TRACE").is_some(),
            socket: fs::metadata(path)?.file_type().is_socket(),
            stack: Stack::new(i == 0, count, clock(), Wanted { data: false, ..wanted }),
            // Not an earlier run's, whose answers may still come.
            token: std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.subsec_nanos()), since: start, limit: LIMIT,
        })).collect::<io::Result<Vec<_>>>()?;

        let socket = folder.join("socket");
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o660))?;
        group(&socket);
        listener.set_nonblocking(true)?;

        let (mut said, mut connection) = (Value::Null, None);
        loop {
            share(&mut lines, wanted);
            for (i, line) in lines.iter_mut().enumerate() {
                line.stack.tick(start.elapsed());
                if line.stack.waiting() && line.since.elapsed() > line.limit { line.stack.silent() }
                line.send()?;
                for text in line.stack.log.drain(..) { println!("{:.1} SIM {}: {text}", start.elapsed().as_secs_f32(), i + 1) }
            }
            let now = status(&lines);
            if now != said {
                replace(&folder.join("state.json"), now.to_string().as_bytes(), 0o644)?;
                said = now;
            }
            let current = lines.iter().find_map(|l| l.stack.connection.clone());
            if current != connection {
                let path = folder.join("connection");
                match &current { Some(data) => replace(&path, data, 0o600)?, None => { let _ = fs::remove_file(path); } }
                connection = current;
            }

            let mut fds: Vec<libc::pollfd> = lines.iter().map(|l| l.file.as_raw_fd()).chain([listener.as_raw_fd()])
                .map(|fd: RawFd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
            if let Err(e) = done(unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, 1000) }) {
                if e.kind() == io::ErrorKind::Interrupted { continue }
                return Err(e);
            }
            for (line, fd) in lines.iter_mut().zip(&fds) {
                if fd.revents & libc::POLLIN != 0 { line.read()? }
                else if fd.revents != 0 { return Err(io::Error::other("the modem stopped")) }
            }
            if let Ok((client, _)) = listener.accept() {
                if let Err(e) = serve(client, &mut lines, &mut wanted, &saved) { eprintln!("a question went wrong: {e}") }
            }
        }
    }
}
