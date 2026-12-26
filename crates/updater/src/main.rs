// SPDX-License-Identifier: MIT
//! `azulejo-updated`: OTA update and boot-health system daemon.

#[cfg(not(unix))]
fn main() {
    eprintln!("azulejo-updated only runs on Unix systems");
}

#[cfg(unix)]
fn main() {
    if let Err(e) = daemon::run() {
        eprintln!("azulejo-updated: {e}");
        std::process::exit(1);
    }
}

#[cfg(unix)]
mod daemon {
    use std::{
        env, fs,
        io::{self, BufRead, BufReader, Read, Write},
        os::{
            fd::{AsRawFd, RawFd},
            unix::{
                fs::PermissionsExt,
                net::{UnixListener, UnixStream},
            },
        },
        path::{Path, PathBuf},
        sync::atomic::{AtomicBool, AtomicI32, Ordering},
        time::Duration,
    };

    use azulejo_updater::{
        service::{Reply, UpdaterService},
        state::Slot,
    };
    use serde_json::{json, Value};

    const MAX_LINE_BYTES: u64 = 1024 * 1024;
    const MAX_SUBSCRIBERS: usize = 16;
    const IO_TIMEOUT: Duration = Duration::from_secs(5);

    static STOP: AtomicBool = AtomicBool::new(false);
    static WAKE_FD: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn handle_signal(_: i32) {
        STOP.store(true, Ordering::Relaxed);
        let fd = WAKE_FD.load(Ordering::Relaxed);
        if fd >= 0 {
            let b: u8 = 1;
            // SAFETY: `libc::write` to a non-blocking pipe fd is async-signal-safe.
            unsafe {
                let _ = libc::write(fd, (&raw const b).cast(), 1);
            }
        }
    }

    struct WakePipe {
        read_fd: RawFd,
        write_fd: RawFd,
    }

    impl WakePipe {
        fn new() -> io::Result<Self> {
            let mut fds = [-1 as libc::c_int; 2];
            // SAFETY: `fds` is a valid 2-element array for `pipe(2)`.
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            for fd in fds {
                // SAFETY: `fd` is a valid pipe descriptor just created above.
                unsafe {
                    let flags = libc::fcntl(fd, libc::F_GETFL);
                    if flags >= 0 {
                        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
                    }
                    let fd_flags = libc::fcntl(fd, libc::F_GETFD);
                    if fd_flags >= 0 {
                        libc::fcntl(fd, libc::F_SETFD, fd_flags | libc::FD_CLOEXEC);
                    }
                }
            }
            Ok(Self {
                read_fd: fds[0],
                write_fd: fds[1],
            })
        }
    }

    impl Drop for WakePipe {
        fn drop(&mut self) {
            WAKE_FD.store(-1, Ordering::Relaxed);
            // SAFETY: both descriptors are owned exclusively by `WakePipe`.
            unsafe {
                libc::close(self.read_fd);
                libc::close(self.write_fd);
            }
        }
    }

    fn runtime_dir() -> PathBuf {
        env::var_os("AZULEJO_UPDATER_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/run/azulejo-updater"))
    }

    fn persist_path(run_dir: &Path) -> PathBuf {
        if let Some(p) = env::var_os("AZULEJO_UPDATER_STATE").filter(|v| !v.is_empty()) {
            return PathBuf::from(p);
        }
        if env::var_os("AZULEJO_UPDATER_DIR").is_some() {
            return run_dir.join("persisted.json");
        }
        PathBuf::from("/var/lib/azulejo/updater.json")
    }

    fn current_device() -> String {
        env::var("AZULEJO_DEVICE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "cheetah".into())
    }

    fn current_version() -> String {
        env::var("AZULEJO_VERSION")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())
    }

    fn current_slot() -> Slot {
        env::var("AZULEJO_SLOT")
            .ok()
            .and_then(|s| Slot::parse(&s))
            .unwrap_or(Slot::A)
    }

    #[cfg(target_os = "linux")]
    fn is_privileged_peer(stream: &UnixStream) -> bool {
        use std::os::fd::AsRawFd;
        let mut cred = libc::ucred {
            pid: 0,
            uid: u32::MAX,
            gid: u32::MAX,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        };
        if rc != 0 {
            return false;
        }
        let my_uid = unsafe { libc::geteuid() };
        cred.uid == 0 || cred.uid == my_uid
    }

    #[cfg(not(target_os = "linux"))]
    fn is_privileged_peer(_stream: &UnixStream) -> bool {
        true
    }

    fn event_line(svc: &UpdaterService) -> String {
        json!({ "event": "status", "status": svc.status() }).to_string()
    }

    pub fn run() -> io::Result<()> {
        let wake_pipe = WakePipe::new()?;
        WAKE_FD.store(wake_pipe.write_fd, Ordering::Relaxed);

        unsafe {
            libc::signal(libc::SIGTERM, handle_signal as *const () as libc::sighandler_t);
            libc::signal(libc::SIGINT, handle_signal as *const () as libc::sighandler_t);
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        }

        let run_dir = runtime_dir();
        fs::create_dir_all(&run_dir)?;
        let _ = fs::set_permissions(&run_dir, fs::Permissions::from_mode(0o755));

        let state_file = run_dir.join("state.json");
        let persist_file = persist_path(&run_dir);
        let socket_path = run_dir.join("socket");

        let mut service = UpdaterService::open(
            current_device(),
            current_version(),
            current_slot(),
            state_file,
            persist_file,
        )?;

        if env::var("AZULEJO_UPDATER_BOOT_TICK").ok().as_deref() == Some("1") {
            service.boot_tick()?;
        }

        if socket_path.exists() {
            let _ = fs::remove_file(&socket_path);
        }
        let listener = UnixListener::bind(&socket_path)?;
        let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o660));
        listener.set_nonblocking(true)?;

        let mut subscribers: Vec<UnixStream> = Vec::new();
        let mut last_event = event_line(&service);

        while !STOP.load(Ordering::Relaxed) {
            let mut fds: Vec<libc::pollfd> = Vec::with_capacity(2 + subscribers.len());
            fds.push(libc::pollfd {
                fd: listener.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
            fds.push(libc::pollfd {
                fd: wake_pipe.read_fd,
                events: libc::POLLIN,
                revents: 0,
            });
            for sub in &subscribers {
                fds.push(libc::pollfd {
                    fd: sub.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }

            // Block indefinitely until a client connects, a subscriber closes, or a signal arrives.
            // SAFETY: `fds` is a valid contiguous slice of `pollfd` for the duration of `poll`.
            let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
            if rc < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }

            if fds[1].revents != 0 || STOP.load(Ordering::Relaxed) {
                break;
            }

            if fds[2..].iter().any(|f| f.revents != 0) {
                subscribers.retain(|s| !matches!((&*s).read(&mut [0; 64]), Ok(0)));
            }

            if fds[0].revents != 0 {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = handle_client(
                                stream,
                                &mut service,
                                &mut subscribers,
                                &mut last_event,
                            );
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                }
            }
        }

        let _ = fs::remove_file(&socket_path);
        Ok(())
    }

    fn handle_client(
        client: UnixStream,
        service: &mut UpdaterService,
        subscribers: &mut Vec<UnixStream>,
        last_event: &mut String,
    ) -> io::Result<()> {
        client.set_nonblocking(false)?;
        client.set_read_timeout(Some(IO_TIMEOUT))?;
        client.set_write_timeout(Some(IO_TIMEOUT))?;

        let privileged = is_privileged_peer(&client);
        let mut line = String::new();
        BufReader::new((&client).take(MAX_LINE_BYTES)).read_line(&mut line)?;
        if line.trim().is_empty() {
            return Ok(());
        }
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        let (reply, changed) = service.handle(&request, privileged);

        match reply {
            Reply::Response(val) => {
                writeln!(&client, "{val}")?;
                if changed {
                    let next = event_line(service);
                    if next != *last_event {
                        let wire = format!("{next}\n");
                        subscribers
                            .retain(|s| (&*s).write(wire.as_bytes()).is_ok_and(|n| n == wire.len()));
                        *last_event = next;
                    }
                }
            }
            Reply::Subscribe => {
                if subscribers.len() >= MAX_SUBSCRIBERS {
                    writeln!(
                        &client,
                        "{}",
                        json!({ "ok": false, "error": "Too many subscribers" })
                    )?;
                } else {
                    writeln!(
                        &client,
                        "{}",
                        json!({ "ok": true, "result": { "subscribed": true } })
                    )?;
                    let current = event_line(service);
                    writeln!(&client, "{current}")?;
                    *last_event = current;
                    client.set_nonblocking(true)?;
                    subscribers.push(client);
                }
            }
        }
        Ok(())
    }
}
