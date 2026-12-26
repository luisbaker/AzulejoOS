// SPDX-License-Identifier: MIT
//! `azulejo-chrome` hosts the persistent top status bar and bottom navigation bar.

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = azulejo_chrome::wayland::run() {
        eprintln!("azulejo-chrome: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("azulejo-chrome runs on Linux with a Wayland layer-shell compositor");
}
