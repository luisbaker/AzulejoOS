// SPDX-License-Identifier: MIT
//! `azulejo-audiod`: AzulejoOS multi-device audio policy and routing daemon.

use std::error::Error;
#[cfg(unix)]
use azulejo_audio::{
    profile::AudioProfile,
    service::{AudioService, ServicePaths},
};
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
static SHUTDOWN: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn handle_signal(_sig: libc::c_int) {
    SHUTDOWN.store(true, Ordering::Relaxed);
}

#[cfg(unix)]
fn install_signal_handlers() {
    // SAFETY: `handle_signal` only stores to an `AtomicBool` (async-signal-safe).
    unsafe {
        libc::signal(libc::SIGINT, handle_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, handle_signal as *const () as libc::sighandler_t);
    }
}

#[cfg(target_os = "linux")]
fn run() -> Result<(), Box<dyn Error>> {
    use azulejo_audio::{linux::LinuxBackend, service::UnixServer};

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
        server.step(azulejo_audio::service::MODEM_POLL_INTERVAL); // a key or a request ends the wait
    }
    let _ = std::fs::remove_file(server.service().paths().socket_path());
    Ok(())
}

#[cfg(all(unix, not(target_os = "linux")))]
fn run() -> Result<(), Box<dyn Error>> {
    use azulejo_audio::service::{NullBackend, UnixServer};

    let profile = AudioProfile::load_from_env()?;
    let paths = ServicePaths::from_env();
    let service = AudioService::new(profile, NullBackend::default(), paths)?;
    let mut server = UnixServer::bind(service)?;

    install_signal_handlers();
    while !SHUTDOWN.load(Ordering::Relaxed) {
        server.step(azulejo_audio::service::MODEM_POLL_INTERVAL); // a key or a request ends the wait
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
