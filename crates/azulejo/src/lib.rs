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

/// How the user wants every screen, from the start screen's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub accent: slint::Color,
    pub light: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    /// 1 to 2.
    pub text_scale: f32,
}

pub fn look() -> Look {
    let v: serde_json::Value = std::fs::read_to_string(paths::start_settings()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let accent = v["accent"].as_str().and_then(|c| c.strip_prefix('#')).filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok());
    let on = |key: &str| v[key].as_bool().unwrap_or(false);
    Look {
        accent: slint::Color::from_argb_encoded(0xff00_0000 | accent.unwrap_or(0x0072CE)),
        light: on("light"),
        high_contrast: on("highContrast"),
        reduced_motion: on("reducedMotion"),
        text_scale: v["textScale"].as_f64().unwrap_or(1.0).clamp(1.0, 2.0) as f32,
    }
}

/// The accent colour chosen on the start screen.
pub fn accent() -> slint::Color { look().accent }

/// The start screen: the Start button, and Back on an app's first page.
pub fn go_home() { shell("home") }
/// The Search button: apps, people, settings and files of the whole phone.
pub fn search() { shell("search") }

fn shell(word: &str) {
    if let Ok(mut child) = std::process::Command::new("azulejo-shell").arg(word).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// "14:05" today, "24 Dec" before.
pub fn when(ms: i64) -> String {
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    if t.date_naive() == Local::now().date_naive() {
        t.format("%H:%M").to_string()
    } else {
        short(&t)
    }
}
/// Today, as "25 Dec".
pub fn day() -> String { short(&Local::now()) }
fn short(t: &chrono::DateTime<Local>) -> String { format!("{} {}", t.format("%-d"), tr(&t.format("%b").to_string())) }

/// Gives a window the system's language, colours and text size, and connects its
/// Start and Search buttons. The window's Slint file must export `App` and `Theme` from "@azulejo".
#[macro_export]
macro_rules! prepare {
    ($ui:expr) => {{
        $crate::lang::start(include!(concat!(env!("OUT_DIR"), "/azulejo-lang.rs")));
        let theme = $ui.global::<Theme>();
        let look = $crate::look();
        theme.set_accent(look.accent);
        theme.set_light(look.light);
        theme.set_high_contrast(look.high_contrast);
        theme.set_reduced_motion(look.reduced_motion);
        theme.set_text_scale(look.text_scale);
        $ui.global::<App>().on_go_home($crate::go_home);
        $ui.global::<App>().on_search($crate::search);
    }};
}

/// A list for a Slint property.
pub fn list<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> slint::ModelRc<T> {
    slint::ModelRc::new(slint::VecModel::from_iter(items))
}
