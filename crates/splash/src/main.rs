// SPDX-License-Identifier: MIT
//! azulejo-splash           the service: the picture on the bare display
//! azulejo-splash release   frees the display for the session
//! azulejo-splash window    carries on over the windows until the start screen shows
//! azulejo-splash shutdown  closes the mark before a confirmed power action

#[cfg(target_os = "linux")]
fn main() {
    use azulejo_splash::{kms, window, Look};
    let mut args = std::env::args().skip(1);
    let done = match args.next().as_deref() {
        None => kms::run().map_err(Into::into),
        Some("release") => { kms::release(); Ok(()) }
        Some("window") => window::run(),
        Some("shutdown") => window::shutdown(args.next().as_deref().and_then(Look::from_line).unwrap_or_default()),
        Some(other) => Err(format!("{other}? Nothing, \"release\", \"window\" or \"shutdown\"").into()),
    };
    if let Err(e) = done {
        eprintln!("azulejo-splash: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() { eprintln!("azulejo-splash runs on the phone; `cargo run --example frames` draws it here") }
