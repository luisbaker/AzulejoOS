// SPDX-License-Identifier: MIT
//! The AzulejoOS app SDK. An app draws itself with the components in
//! `ui/azulejo.slint` and uses this for calls, texts, its live tile and
//! what it stores. See docs/SDK.md.

pub mod lang;
pub mod packages;
pub mod paths;
pub mod phone;
#[cfg(feature = "testing")]
pub mod testing;
pub mod tile;

pub use lang::tr;
pub use phone::{Event, Phone};
pub use tile::{Storage, Tile};

use chrono::{Local, TimeZone};

/// Whether to pretend to have a modem: always on a PC, and with `--sim`.
pub fn simulated() -> bool { !cfg!(target_os = "linux") || std::env::args().any(|a| a == "--sim") }

/// Before the window is made: gives it the app's id, as its desktop entry has.
pub fn set_app_id(id: &str) {
    // Slint keeps the name only once its way of drawing is chosen.
    if let Err(e) = slint::BackendSelector::new().select().and_then(|()| slint::set_xdg_app_id(id)) {
        eprintln!("azulejo: {e}");
    }
}

/// The accent colour chosen on the start screen.
pub fn accent() -> slint::Color {
    let chosen = || {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(paths::start_settings()).ok()?).ok()?;
        u32::from_str_radix(v["accent"].as_str()?.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()
    };
    slint::Color::from_argb_encoded(0xff00_0000 | chosen().unwrap_or(0x0078D7))
}

pub fn font() -> &'static str { if cfg!(windows) { "Segoe UI" } else { "Open Sans" } }

/// The start screen: the Start button, and Back on an app's first page.
pub fn go_home() {
    if let Ok(mut child) = std::process::Command::new("azulejo-shell").arg("home").spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// "14:05" today, "24 Dec" before.
pub fn when(ms: i64) -> String {
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    if t.date_naive() == Local::now().date_naive() {
        t.format("%H:%M").to_string()
    } else {
        format!("{} {}", t.format("%-d"), tr(&t.format("%b").to_string()))
    }
}

/// Gives a window the system's language, colour and font, and sends Back on the first
/// page home. The window's Slint file must export `App` and `Theme` from "@azulejo".
#[macro_export]
macro_rules! prepare {
    ($ui:expr) => {{
        $crate::lang::start(include!(concat!(env!("OUT_DIR"), "/azulejo-lang.rs")));
        let theme = $ui.global::<Theme>();
        theme.set_accent($crate::accent().into());
        theme.set_font($crate::font().into());
        $ui.global::<App>().on_go_home($crate::go_home);
    }};
}

/// A list for a Slint property.
pub fn list<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> slint::ModelRc<T> {
    slint::ModelRc::new(slint::VecModel::from_iter(items))
}
