// SPDX-License-Identifier: MIT
//! azulejo-power run            the service, inside the session
//! azulejo-power on|off|toggle  the screen
//! azulejo-power settings       the time in Settings changed
//! azulejo-power status         says "on" or "off", as the display has it
//! azulejo-power may-sleep      fails, and says why, when the phone must stay awake

#[cfg(target_os = "linux")]
fn main() {
    use azulejo_power::phone;
    let word = std::env::args().nth(1).unwrap_or_default();
    let done = match word.as_str() {
        "run" => phone::run(),
        "on" | "off" | "toggle" | "settings" => phone::tell(&word),
        "status" => phone::status().map(|on| println!("{}", if on { "on" } else { "off" })),
        "may-sleep" => phone::may_sleep(),
        _ => Err("run, on, off, toggle, settings, status or may-sleep".into()),
    };
    if let Err(e) = done {
        eprintln!("azulejo-power: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() { eprintln!("azulejo-power runs on the phone") }
