// SPDX-License-Identifier: MIT
//! The AzulejoOS app SDK. An app draws itself with the components in
//! `ui/azulejo.slint` and uses this for calls, texts, its live tile and
//! what it stores. See docs/SDK.md.

pub mod alarms;
pub mod broker;
pub mod contacts;
pub mod dates;
pub mod lang;
pub mod notifications;
pub mod packages;
pub mod paths;
pub mod permissions;
pub mod phone;
pub mod position;
#[cfg(feature = "pictures")]
pub mod pictures;
pub mod service;
pub mod signing;
pub mod system;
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
/// Asks the start screen to show the SIM PIN screen.
pub fn open_sim_pin() { shell("sim-pin") }

/// Ends the app, so that the one that opened it is on the screen again.
pub fn quit() { let _ = slint::quit_event_loop(); }

fn shell(word: &str) {
    if broker::sandboxed() { return broker::app_later(serde_json::json!({ "action": word })) }
    spawn(std::process::Command::new("azulejo-shell").arg(word));
}
fn spawn(command: &mut std::process::Command) -> bool {
    let Ok(mut child) = command.stdin(std::process::Stdio::null()).spawn() else { return false };
    std::thread::spawn(move || child.wait());
    true
}

/// Opens another app with something to show: a picture's path in Photos, a
/// number in Phone. The start screen does it, so the app is known there; on a
/// PC, where there is none, the app is started here. Says whether it was asked.
pub fn open_app(id: &str, with: &str) -> bool {
    if broker::sandboxed() { return false } // an installed app can't send others about
    if spawn(std::process::Command::new("azulejo-shell").args(["open", id, with])) { return true }
    packages::installed().remove(packages::canonical_id(id)).is_some_and(|(m, dir)| spawn(packages::command(id, &m, &dir).arg(with)))
}

/// What another app asked this one to show.
pub fn asked() -> Option<String> { std::env::args().skip(1).find(|a| !a.starts_with("--") && !a.is_empty()) }

/// "734 bytes", "12.3 GB", or "12,3 GB".
pub fn bytes(n: u64) -> String {
    let (unit, by) = match n { 0..1_000 => return tr("{} bytes").replace("{}", &n.to_string()), 1_000..1_000_000 => ("kB", 1e3), 1_000_000..1_000_000_000 => ("MB", 1e6), _ => ("GB", 1e9) };
    let text = format!("{:.1} {unit}", n as f64 / by);
    if lang::locale().starts_with("pt") { text.replace('.', ",") } else { text }
}

/// "14:05" today, "24 Dec" before, and "24 Dec 2024" in another year.
pub fn when(ms: i64) -> String {
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    if t.date_naive() == Local::now().date_naive() {
        t.format("%H:%M").to_string()
    } else {
        dates::short(t.date_naive())
    }
}
/// Today, as "25 Dec".
pub fn day() -> String { dates::short(Local::now().date_naive()) }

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
        $ui.global::<App>().on_quit($crate::quit);
    }};
}

/// A list for a Slint property.
pub fn list<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> slint::ModelRc<T> {
    slint::ModelRc::new(slint::VecModel::from_iter(items))
}
