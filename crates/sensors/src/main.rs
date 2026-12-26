// SPDX-License-Identifier: MIT
//! `azulejo-sensord`: system daemon for proximity, auto-brightness, orientation,
//! and haptic feedback.

#[cfg(not(unix))]
fn main() {
    eprintln!("azulejo-sensord only runs on Unix systems");
}

#[cfg(unix)]
fn main() {
    use std::{
        env,
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };

    use azulejo_sensors::{
        config::DEFAULT_CONFIG_PATH,
        ipc::{run_server, ServerConfig, DEFAULT_MODEM_STATE, DEFAULT_RUN_DIR},
    };

    static STOP_FLAG: AtomicBool = AtomicBool::new(false);
    extern "C" fn on_signal(_: i32) {
        STOP_FLAG.store(true, Ordering::Relaxed);
    }

    unsafe {
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
    }

    let env_path = |key: &str, default: &str| -> PathBuf {
        env::var_os(key).map_or_else(|| PathBuf::from(default), PathBuf::from)
    };

    let modem_run = env_path("AZULEJO_MODEM_RUN", "/run/azulejo-modem");
    let modem_state_path = if env::var_os("AZULEJO_MODEM_RUN").is_some() {
        modem_run.join("state.json")
    } else {
        PathBuf::from(DEFAULT_MODEM_STATE)
    };

    let config = ServerConfig {
        run_dir: env_path("AZULEJO_SENSORS_DIR", DEFAULT_RUN_DIR),
        sys_root: env_path("AZULEJO_SYS_ROOT", "/sys"),
        dev_input_root: env_path("AZULEJO_DEV_INPUT", "/dev/input"),
        config_path: env_path("AZULEJO_SENSORS_CONFIG", DEFAULT_CONFIG_PATH),
        modem_state_path,
        ..ServerConfig::default()
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_watcher = stop.clone();
    std::thread::spawn(move || {
        while !STOP_FLAG.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        stop_watcher.store(true, Ordering::Relaxed);
    });

    if let Err(e) = run_server(config, stop) {
        eprintln!("azulejo-sensord: {e}");
        std::process::exit(1);
    }
}
