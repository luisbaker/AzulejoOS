// SPDX-License-Identifier: MIT
//! `azulejo-alarmd`: system daemon that manages persistent alarms and programs
//! the kernel RTC wakealarm (`/sys/class/rtc/rtc0/wakealarm`).

#[cfg(not(unix))]
fn main() {
    eprintln!("azulejo-alarmd only runs on Unix systems");
}

#[cfg(unix)]
fn main() {
    use std::{
        env,
        os::fd::RawFd,
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, AtomicI32, Ordering},
            Arc,
        },
    };

    use azulejo_alarms::{
        ipc::{run_server_with_wake, ServerConfig, DEFAULT_RUN_DIR, DEFAULT_STORE_PATH},
        rtc::DEFAULT_RTC_WAKEALARM,
    };

    static WAKE_FD: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn on_signal(_: i32) {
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
        fn new() -> std::io::Result<Self> {
            let mut fds = [-1 as libc::c_int; 2];
            // SAFETY: `fds` is a valid 2-element array for `pipe(2)`.
            if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            for fd in fds {
                // SAFETY: `fd` is a valid pipe descriptor created above.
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

    let wake_pipe = match WakePipe::new() {
        Ok(pipe) => pipe,
        Err(e) => {
            eprintln!("azulejo-alarmd: failed to create wake pipe: {e}");
            std::process::exit(1);
        }
    };
    WAKE_FD.store(wake_pipe.write_fd, Ordering::Relaxed);

    unsafe {
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
    }

    let custom_dir = env::var_os("AZULEJO_ALARMS_DIR").map(PathBuf::from);
    let run_dir = custom_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RUN_DIR));

    let store_path = env::var_os("AZULEJO_ALARMS_STORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if let Some(dir) = custom_dir {
                dir.join("alarms.json")
            } else {
                PathBuf::from(DEFAULT_STORE_PATH)
            }
        });

    let rtc_path = env::var_os("AZULEJO_RTC_WAKEALARM")
        .map_or_else(|| PathBuf::from(DEFAULT_RTC_WAKEALARM), PathBuf::from);

    let config = ServerConfig {
        run_dir,
        store_path,
        rtc_path,
        ..ServerConfig::default()
    };

    let stop = Arc::new(AtomicBool::new(false));
    if let Err(e) = run_server_with_wake(config, stop, Some(wake_pipe.read_fd)) {
        eprintln!("azulejo-alarmd: {e}");
        std::process::exit(1);
    }
}
