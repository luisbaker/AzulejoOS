// SPDX-License-Identifier: MIT
//! `azulejo-audiod`: AzulejoOS multi-device audio policy and routing daemon.

use std::error::Error;
#[cfg(unix)]
use azulejo_audio::{
    profile::AudioProfile,
    service::{AudioService, ServicePaths},
};
#[cfg(unix)]
use std::{
    os::fd::RawFd,
    sync::atomic::{AtomicBool, AtomicI32, Ordering},
};

#[cfg(unix)]
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
static WAKE_FD: AtomicI32 = AtomicI32::new(-1);

#[cfg(unix)]
extern "C" fn handle_signal(_sig: libc::c_int) {
    SHUTDOWN.store(true, Ordering::Relaxed);
    let fd = WAKE_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        let b: u8 = 1;
        // SAFETY: `libc::write` to a non-blocking pipe fd is async-signal-safe.
        unsafe {
            let _ = libc::write(fd, (&raw const b).cast(), 1);
        }
    }
}

#[cfg(unix)]
struct WakePipe {
    read_fd: RawFd,
    write_fd: RawFd,
}

#[cfg(unix)]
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

#[cfg(unix)]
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

#[cfg(unix)]
fn install_signal_handlers() {
    // SAFETY: `handle_signal` only uses async-signal-safe operations.
    unsafe {
        libc::signal(libc::SIGINT, handle_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handle_signal as *const () as libc::sighandler_t);
    }
}

#[cfg(target_os = "linux")]
fn run() -> Result<(), Box<dyn Error>> {
    use azulejo_audio::{linux::LinuxBackend, service::UnixServer};

    let wake_pipe = WakePipe::new()?;
    WAKE_FD.store(wake_pipe.write_fd, Ordering::Relaxed);

    let profile = AudioProfile::load_from_env()?;
    let paths = ServicePaths::from_env();
    let backend = LinuxBackend::new();
    let service = AudioService::new(profile, backend, paths)?;
    let mut server = UnixServer::bind(service)?;

    install_signal_handlers();
    let st = server.service().state();
    println!(
        "azulejo-audiod: ready (device={}, card={}, speaker_protection={})",
        st.device,
        st.card,
        st.speaker_protection.as_str()
    );

    while !SHUTDOWN.load(Ordering::Relaxed) {
        let timeout = server.recommended_poll_timeout();
        if server.step_with_wake(timeout, Some(wake_pipe.read_fd)) {
            break;
        }
    }
    let _ = std::fs::remove_file(server.service().paths().socket_path());
    Ok(())
}

#[cfg(all(unix, not(target_os = "linux")))]
fn run() -> Result<(), Box<dyn Error>> {
    use azulejo_audio::service::{NullBackend, UnixServer};

    let wake_pipe = WakePipe::new()?;
    WAKE_FD.store(wake_pipe.write_fd, Ordering::Relaxed);

    let profile = AudioProfile::load_from_env()?;
    let paths = ServicePaths::from_env();
    let service = AudioService::new(profile, NullBackend::default(), paths)?;
    let mut server = UnixServer::bind(service)?;

    install_signal_handlers();
    while !SHUTDOWN.load(Ordering::Relaxed) {
        let timeout = server.recommended_poll_timeout();
        if server.step_with_wake(timeout, Some(wake_pipe.read_fd)) {
            break;
        }
    }
    let _ = std::fs::remove_file(server.service().paths().socket_path());
    Ok(())
}

#[cfg(not(unix))]
fn run() -> Result<(), Box<dyn Error>> {
    Err("azulejo-audiod requires a Unix system".into())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("azulejo-audiod: {e}");
        std::process::exit(1);
    }
}
