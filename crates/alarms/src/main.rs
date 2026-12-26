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
        path::PathBuf,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
    };

    use azulejo_alarms::{
        ipc::{run_server, ServerConfig, DEFAULT_RUN_DIR, DEFAULT_STORE_PATH},
        rtc::DEFAULT_RTC_WAKEALARM,
    };

    static STOP_FLAG: AtomicBool = AtomicBool::new(false);
    extern "C" fn on_signal(_: i32) {
        STOP_FLAG.store(true, Ordering::Relaxed);
    }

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
    let stop_watcher = stop.clone();
    std::thread::spawn(move || {
        while !STOP_FLAG.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        stop_watcher.store(true, Ordering::Relaxed);
    });

    if let Err(e) = run_server(config, stop) {
        eprintln!("azulejo-alarmd: {e}");
        std::process::exit(1);
    }
}
