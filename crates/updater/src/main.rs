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
        os::unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::atomic::{AtomicBool, Ordering},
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
    extern "C" fn handle_signal(_: i32) {
        STOP.store(true, Ordering::Relaxed);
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
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = handle_client(stream, &mut service, &mut subscribers, &mut last_event);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    subscribers.retain(|s| !matches!((&*s).read(&mut [0; 64]), Ok(0)));
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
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
