// SPDX-License-Identifier: MIT
//! The service itself: the modem's channels, and what it says to the rest of
//! the system in its folder under /run.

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
        collections::HashMap, env, fs::{self, File}, io::{self, BufRead, BufReader, Read, Write}, mem, net::{Ipv6Addr, SocketAddr, ToSocketAddrs},
        os::{fd::{AsRawFd, FromRawFd, OwnedFd, RawFd}, unix::{ffi::OsStrExt, fs::{FileTypeExt, OpenOptionsExt, PermissionsExt}, net::{UnixListener, UnixStream}}},
        path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc}, time::{Duration, Instant},
    };

    use azulejo_modem::{modem::{self, Kind, Start}, net::Net, service::{Answer, Service}, store::replace};
    use serde_json::{json, Value};

    const LISTENERS: usize = 8;
    /// For the calls to end before the service does.
    const LAST_WAIT: Duration = Duration::from_secs(5);
    const BLOCK_WAIT: Duration = Duration::from_millis(40);
    static STOP: AtomicBool = AtomicBool::new(false);
    extern "C" fn stop(_: i32) { STOP.store(true, Ordering::Relaxed) }

    fn at(name: &str, or: &str) -> PathBuf { env::var_os(name).map_or_else(|| or.into(), PathBuf::from) }
    fn done(result: i32) -> io::Result<i32> { if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) } }

    /// A channel of the modem, or the socket that stands for one in tests.
    struct Channel { file: File, socket: bool }

    impl Channel {
        fn open(path: &Path) -> io::Result<Channel> {
            if !fs::metadata(path)?.file_type().is_socket() {
                let file = fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path)?;
                return Ok(Channel { file, socket: false });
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
                Ok(Channel { file: File::from(socket), socket: true })
            }
        }

        /// The next message, if one waits.
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
            loop {
                return match self.file.read(buffer) {
                    // A channel of the modem says so when nothing waits.
                    Ok(0) if !self.socket => Ok(None),
                    Ok(0) => Err(io::Error::other("the modem is gone")),
                    Ok(n) => Ok(Some(n)),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => Err(e),
                };
            }
        }
    }

    fn online(kind: &Kind) -> io::Result<()> {
        let (device, question, up) = kind.up;
        let path = at("AZULEJO_MODEM_STATE", device);
        if path.as_os_str() == "none" { return Ok(()) }
        let start = Instant::now();
        let file = fs::OpenOptions::new().read(true).write(true).open(path)?;
        while unsafe { libc::ioctl(file.as_raw_fd(), question as _, 0) } != up {
            if start.elapsed() > Duration::from_secs(120) || STOP.load(Ordering::Relaxed) { return Err(io::Error::other("the modem didn't start")) }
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

    fn group(path: &Path) {
        let (Ok(name), Ok(path)) = (std::ffi::CString::new(env::var("AZULEJO_MODEM_GROUP").unwrap_or("wheel".into())), std::ffi::CString::new(path.as_os_str().as_bytes())) else { return };
        unsafe {
            let group = libc::getgrnam(name.as_ptr());
            if !group.is_null() { libc::chown(path.as_ptr(), u32::MAX, (*group).gr_gid); }
        }
    }

    /// Those who asked something and wait, and those who hear every change.
    #[derive(Default)]
    struct Clients { waiting: HashMap<u64, UnixStream>, listening: Vec<UnixStream>, said: String }

    impl Clients {
        /// One question a connection, as one line of JSON.
        fn serve(&mut self, client: UnixStream, service: &mut Service) -> io::Result<()> {
            client.set_nonblocking(false)?;
            client.set_read_timeout(Some(Duration::from_millis(500)))?;
            client.set_write_timeout(Some(Duration::from_millis(500)))?;
            let mut line = String::new();
            BufReader::new((&client).take(32768)).read_line(&mut line)?;
            match service.ask(&serde_json::from_str::<Value>(&line).unwrap_or_default()) {
                Answer::Now(answer) => writeln!(&client, "{answer}"),
                Answer::Later(ticket) => { self.waiting.insert(ticket, client); Ok(()) }
                Answer::Subscribed if self.listening.len() >= LISTENERS => writeln!(&client, "{}", json!({ "ok": false, "error": "Too many subscribers" })),
                Answer::Subscribed => {
                    writeln!(&client, "{}", json!({ "ok": true, "result": { "subscribed": true } }))?;
                    writeln!(&client, "{}", event(service))?;
                    client.set_nonblocking(true)?;
                    self.listening.push(client);
                    Ok(())
                }
            }
        }

        fn tell(&mut self, service: &mut Service) {
            for (ticket, answer) in service.replies.drain(..) {
                if let Some(client) = self.waiting.remove(&ticket) { let _ = writeln!(&client, "{answer}"); }
            }
            if self.listening.is_empty() { return }
            let line = event(service);
            if line == self.said { return }
            // One that doesn't read is let go; it can ask again.
            let whole = format!("{line}\n");
            self.listening.retain(|c| (&*c).write(whole.as_bytes()).is_ok_and(|n| n == whole.len()));
            self.said = line;
        }

        /// Those who hung up.
        fn reap(&mut self) {
            self.listening.retain(|c| !matches!((&*c).read(&mut [0; 256]), Ok(0)) );
        }
    }
    fn event(service: &Service) -> String { json!({ "event": "status", "status": service.status(true) }).to_string() }

    fn look_up(name: &str) -> Vec<Ipv6Addr> {
        (name, 0).to_socket_addrs().map(|found| found.filter_map(|a| match a { SocketAddr::V6(a) => Some(*a.ip()), _ => None }).collect()).unwrap_or_default()
    }

    /// Says what the modem gets to see, and nothing of which files: their
    /// names tell the SIM's network.
    fn give_files(path: &Path, answer: fn(&[u8]) -> (Vec<Vec<u8>>, bool), given: &AtomicBool, note: &Path) {
        let mut buffer = vec![0; 1 << 18];
        let mut channel = loop {
            match fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_CLOEXEC).open(path) {
                Ok(file) => break file,
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        };
        loop {
            let mut ready = libc::pollfd { fd: channel.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            unsafe { libc::poll(&mut ready, 1, -1) };
            // Without the modem a read says nothing, and would go round and round.
            if ready.revents & libc::POLLIN == 0 { std::thread::sleep(Duration::from_secs(1)); continue }
            let Ok(n @ 1..) = channel.read(&mut buffer) else { std::thread::sleep(Duration::from_millis(100)); continue };
            let (blocks, whole) = answer(&buffer[..n]);
            if blocks.is_empty() { continue }
            // Its queue holds one block.
            let sent = blocks.iter().all(|b| { std::thread::sleep(BLOCK_WAIT); channel.write(b).is_ok_and(|n| n == b.len()) });
            println!("the modem asked for one of its files: {}", if !sent { "cut short" } else if whole { "given" } else { "there is none" });
            if sent && whole {
                given.store(true, Ordering::Relaxed);
                let _ = fs::write(note, "");
            }
        }
    }

    pub fn run() -> io::Result<()> {
        for signal in [libc::SIGTERM, libc::SIGINT] { unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t); } }
        let folder = at("AZULEJO_MODEM_RUN", "/run/azulejo-modem");
        let saved = at("AZULEJO_MODEM_SAVED", "/var/lib/azulejo/modem.json");
        fs::create_dir_all(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
        // An earlier run's, if it was cut short.
        let _ = fs::remove_file(folder.join("state.json"));
        if let Some(parent) = saved.parent() { fs::create_dir_all(parent)? }
        let trace = env::var_os("AZULEJO_MODEM_TRACE").is_some();

        let lines = env::var("AZULEJO_MODEM_LINES").ok();
        let kind = if lines.is_some() { modem::KINDS.first() } else { modem::choose(modem::KINDS, |path| Path::new(path).exists()) }
            .ok_or_else(|| io::Error::other("no modem that this service knows"))?;
        let given = Arc::new(AtomicBool::new(folder.join("files-given").exists()));
        // Before the modem is up: it asks once a start.
        if let Some((path, answer)) = kind.files.filter(|_| lines.is_none()) {
            let (given, note) = (given.clone(), folder.join("files-given"));
            std::thread::spawn(move || give_files(Path::new(path), answer, &given, &note));
        }
        online(kind)?;
        let paths: Vec<&str> = match lines.as_deref() {
            None => kind.channels.to_vec(),
            Some("") => Vec::new(),
            Some(lines) => lines.split(',').collect(),
        };
        println!("modem: {}", if paths.is_empty() { "unavailable" } else { kind.name });
        let mut channels = paths.iter().map(|path| Channel::open(path.as_ref()).map_err(|e| io::Error::other(format!("{path}: {e}")))).collect::<io::Result<Vec<_>>>()?;

        let start = Instant::now();
        let seed = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.subsec_nanos());
        let mut service = Service::new(saved.clone(), saved.with_file_name("texts"), |radio| (kind.start)(Start { channels: channels.len(), clock: clock(), seed, radio, files_given: given }))?;

        let socket = folder.join("socket");
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o660))?;
        group(&socket);
        listener.set_nonblocking(true)?;

        let (mut clients, mut net, mut public) = (Clients::default(), Net::start(), Value::Null);
        let (found, names) = mpsc::channel();
        let (mut looking, mut last, mut buffer) = (0, None, vec![0; 65536]);
        loop {
            while let Ok((sim, addresses)) = names.try_recv() {
                looking -= 1;
                service.resolved(sim, addresses);
            }
            service.step(start.elapsed());
            for (i, channel) in channels.iter_mut().enumerate() {
                while let Some(raw) = service.next(i) {
                    if channel.file.write(&raw)? != raw.len() { return Err(io::Error::other("a message was cut")) }
                }
            }
            for text in service.log.drain(..) { println!("{:.1} {text}", start.elapsed().as_secs_f32()) }
            for (sim, name) in service.names.drain(..) {
                let found = found.clone();
                looking += 1;
                std::thread::spawn(move || found.send((sim, look_up(&name))));
            }
            net.set(service.connection());
            clients.tell(&mut service);
            let now = service.status(false);
            if now != public {
                replace(&folder.join("state.json"), now.to_string().as_bytes(), 0o644)?;
                public = now;
            }
            if STOP.load(Ordering::Relaxed) {
                let until = *last.get_or_insert_with(|| Instant::now() + LAST_WAIT);
                if !service.end_calls() || Instant::now() >= until { break }
            }

            let mut fds: Vec<libc::pollfd> = channels.iter().map(|c| c.file.as_raw_fd()).chain([listener.as_raw_fd()]).chain(clients.listening.iter().map(AsRawFd::as_raw_fd))
                .map(|fd: RawFd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
            let wait = if looking > 0 || last.is_some() { 100 } else { 1000 };
            if let Err(e) = done(unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, wait) }) {
                if e.kind() == io::ErrorKind::Interrupted { continue }
                return Err(e);
            }
            for (i, channel) in channels.iter_mut().enumerate() {
                if fds[i].revents & libc::POLLIN != 0 {
                    while let Some(n) = channel.read(&mut buffer)? {
                        // Numbers and lengths only, never the content.
                        if trace { println!("{}: {}", i + 1, service.describe(&buffer[..n])) }
                        service.take(i, &buffer[..n]);
                    }
                } else if fds[i].revents != 0 { return Err(io::Error::other("the modem stopped")) }
            }
            if fds[channels.len() + 1..].iter().any(|f| f.revents != 0) { clients.reap() }
            if let Ok((client, _)) = listener.accept() {
                if let Err(e) = clients.serve(client, &mut service) { eprintln!("a question went wrong: {}", e.kind()) }
            }
        }
        let _ = fs::remove_file(socket);
        let _ = fs::remove_file(folder.join("state.json"));
        Ok(())
    }
}
