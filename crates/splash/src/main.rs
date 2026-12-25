// SPDX-License-Identifier: MIT
//! azulejo-splash           the service: the picture on the bare display
//! azulejo-splash release   frees the display for the session
//! azulejo-splash window    carries on over the windows until the start screen shows

#[cfg(target_os = "linux")]
fn main() {
    use azulejo_splash::{kms, window};
    let done = match std::env::args().nth(1).as_deref() {
        None => kms::run().map_err(Into::into),
        Some("release") => { kms::release(); Ok(()) }
        Some("window") => window::run(),
        Some(other) => Err(format!("{other}? Nothing, \"release\" or \"window\"").into()),
    };
    if let Err(e) = done {
        eprintln!("azulejo-splash: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() { eprintln!("azulejo-splash runs on the phone; `cargo run --example frames` draws it here") }
