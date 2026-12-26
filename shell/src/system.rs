// SPDX-License-Identifier: MIT
//! Brightness, networks, Bluetooth, the clock and the storage, through what
//! the system has: the kernel's files and the tools in `tools`. What isn't
//! there says `None`, and the screens leave it out or say so.

pub mod modem;
mod tools;
pub mod wifi;

use std::{env, fs, path::{Path, PathBuf}, sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc}, thread, time::Duration};

use azulejo::paths;
use serde_json::{json, Value};

use crate::bluetooth;
use modem::Cell;
use tools::{busctl, fields, nmcli, run, timedatectl};
use wifi::{Network, Way};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub wifi: Option<bool>,
    pub networks: Vec<Network>,
    /// The mobile network, when the phone has a working modem.
    pub cell: Option<Cell>,
    pub data: Option<bool>,
    /// From azulejo-btd: `bluetooth.rs` fills it in.
    pub bluetooth: Option<bool>,
    pub plane: bool,
    /// 0 to 1.
    pub light: Option<f32>,
    /// The time zone, and whether the time comes from the network.
    pub clock: Option<(String, bool)>,
    /// Bytes in all, and free.
    pub storage: Option<(u64, u64)>,
}
impl State {
    /// The Wi-Fi network it is on.
    pub fn network(&self) -> Option<&Network> { self.networks.first().filter(|n| n.on && self.wifi == Some(true)) }
    /// Whether there is a radio that aeroplane mode can turn off.
    pub fn radios(&self) -> bool { self.wifi.is_some() || self.data.is_some() || self.bluetooth.is_some() || self.cell.is_some() }
}

/// No `Debug`: a password can be in here.
pub enum Job {
    Read,
    Wifi(bool),
    Data(bool),
    Sim(modem::Choice),
    Bluetooth(bool),
    Plane(bool),
    /// Looks for Wi-Fi networks again.
    Scan,
    Join(Way),
    Forget(String),
    Zones,
    Zone(String),
    AutoTime(bool),
}

pub enum Event {
    State(State),
    /// A job wasn't accepted.
    Refused,
    Joined,
    NotJoined,
    Zones(Vec<String>),
}

fn on_off(on: bool) -> &'static str { if on { "on" } else { "off" } }
fn yes_no(on: bool) -> &'static str { if on { "yes" } else { "no" } }

/// Wi-Fi and mobile data, from `nmcli -t -f TYPE device` and
/// `nmcli -t -f WIFI,WWAN radio`.
fn radios(devices: &str, radio: &str) -> (Option<bool>, Option<bool>) {
    let radio = fields(radio.trim());
    let is = |kind: &str, i: usize| devices.lines().any(|d| d == kind).then(|| radio.get(i).is_some_and(|r| r == "enabled"));
    (is("wifi", 0), is("gsm", 1))
}

fn backlight() -> Option<PathBuf> {
    let base = env::var_os("AZULEJO_BACKLIGHT").map_or_else(|| "/sys/class/backlight".into(), PathBuf::from);
    fs::read_dir(base).ok()?.flatten().map(|d| d.path()).find(|d| number(d, "max_brightness").is_some_and(|m| m > 0))
}
fn number(dir: &Path, file: &str) -> Option<u32> { fs::read_to_string(dir.join(file)).ok()?.trim().parse().ok() }

/// From `timedatectl show`.
fn clock(said: &str) -> Option<(String, bool)> {
    let get = |key: &str| said.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
    Some((get("Timezone").filter(|z| !z.is_empty())?.into(), get("NTP") == Some("yes")))
}

/// From `df -B1 --output=size,avail`: a line of titles, then the numbers.
fn storage(said: &str) -> Option<(u64, u64)> {
    let mut n = said.lines().nth(1)?.split_whitespace().map(str::parse);
    Some((n.next()?.ok().filter(|n| *n > 0)?, n.next()?.ok()?))
}

// ---------------------------------------------------------- aeroplane mode
/// There while it is on, with what it turned off.
fn plane_file() -> PathBuf { paths::start_settings().with_file_name("aeroplane") }
fn plane() -> Option<Value> { fs::read_to_string(plane_file()).ok().map(|t| serde_json::from_str(&t).unwrap_or_default()) }

fn set_plane(on: bool, s: &State) -> bool {
    if on == s.plane { return true }
    if !on {
        // It ends even if a radio doesn't come back: the state then says so.
        let was = plane().unwrap_or_default();
        let _ = fs::remove_file(plane_file());
        return back_from_plane(&was, s);
    }
    let bluetooth = bluetooth::is_on();
    let was = json!({ "wifi": s.wifi, "data": s.data, "bluetooth": bluetooth });
    let off = (s.cell.is_none() || modem::radio(false))
        && (s.wifi.is_none() && s.data.is_none() || nmcli(&["radio", "all", "off"]).is_some())
        && (bluetooth != Some(true) || bluetooth::set(false));
    if off && paths::write_atomic(&plane_file(), &was.to_string()).is_ok() { return true }
    back_from_plane(&was, s);
    false
}
fn back_from_plane(was: &Value, s: &State) -> bool {
    let mut ok = true;
    if s.cell.is_some() { ok &= modem::radio(true) }
    if was["data"] == true && s.cell.is_none() { ok &= nmcli(&["radio", "wwan", "on"]).is_some() }
    if was["wifi"] == true { ok &= nmcli(&["radio", "wifi", "on"]).is_some() }
    if was["bluetooth"] == true { ok &= bluetooth::set(true) }
    ok
}

// ------------------------------------------------------------------- work
fn set_data(on: bool, s: &State) -> bool {
    if s.cell.is_some() { modem::data(on) }
    else { nmcli(&["radio", "wwan", on_off(on)]).is_some() }
}

const LIGHT_GAMMA: f32 = 2.2;
const LIGHT_STEP_MS: u64 = 16;
const LIGHT_RAMP_STEPS: usize = 5;
const LIGHT_RAMP_THRESHOLD: f32 = 0.03;

/// Lowest usable raw brightness so the screen never goes completely black.
pub(crate) fn light_min_raw(max: u32) -> u32 { (max / 200).max(1) }

/// Maps perceptual brightness (0..=1) to raw sysfs value.
pub(crate) fn light_to_raw(u: f32, max: u32) -> u32 {
    if max == 0 { return 0 }
    let min_raw = light_min_raw(max).min(max);
    let span = (max - min_raw) as f32;
    let raw = min_raw as f32 + span * u.clamp(0.0, 1.0).powf(LIGHT_GAMMA);
    (raw.round() as u32).clamp(min_raw, max)
}

/// Maps raw sysfs brightness to perceptual brightness (0..=1).
pub(crate) fn raw_to_light(raw: u32, max: u32) -> f32 {
    if max == 0 { return 0.0 }
    let min_raw = light_min_raw(max).min(max);
    let span = (max - min_raw).max(1) as f32;
    (((raw.saturating_sub(min_raw)) as f32) / span).clamp(0.0, 1.0).powf(1.0 / LIGHT_GAMMA)
}

fn write_light_sysfs(dir: &Path, raw: u32) -> bool {
    fs::write(dir.join("brightness"), raw.to_string()).is_ok()
}

fn write_light_bus(dir: &Path, raw: u32) -> bool {
    let value = raw.to_string();
    busctl(&[
        "call", "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session",
        "SetBrightness", "ssu", "backlight", &dir.file_name().unwrap_or_default().to_string_lossy(), &value,
    ]).is_some()
}

/// Dedicated worker for backlight writes so slider drags never block on
/// network/clock/storage polling and jumps ramp smoothly over ~80 ms.
pub fn start_light(say: impl Fn(Event) + Send + Sync + 'static) -> mpsc::Sender<f32> {
    let (send, rx) = mpsc::channel::<f32>();
    thread::Builder::new().name("azulejo-light".into()).spawn(move || {
        let mut current: Option<f32> = None;
        let mut last_raw: Option<u32> = None;
        while let Ok(mut target) = rx.recv() {
            while let Ok(newer) = rx.try_recv() { target = newer }
            target = target.clamp(0.0, 1.0);
            let Some((dir, max)) = backlight().and_then(|d| Some((d.clone(), number(&d, "max_brightness")?))) else {
                say(Event::Refused);
                continue;
            };
            let mut start = current.unwrap_or_else(|| number(&dir, "brightness").map_or(target, |r| raw_to_light(r, max)));
            let mut step = 0usize;
            let mut steps = if (target - start).abs() < LIGHT_RAMP_THRESHOLD { 1 } else { LIGHT_RAMP_STEPS };
            loop {
                step += 1;
                let u = if step >= steps { target } else { start + (target - start) * (step as f32 / steps as f32) };
                let raw = light_to_raw(u, max);
                if last_raw != Some(raw) {
                    if write_light_sysfs(&dir, raw) {
                        last_raw = Some(raw);
                    } else {
                        // Fall back to logind in a single call for the final target.
                        let end_raw = light_to_raw(target, max);
                        if write_light_bus(&dir, end_raw) {
                            last_raw = Some(end_raw);
                            current = Some(target);
                        } else {
                            say(Event::Refused);
                        }
                        break;
                    }
                }
                current = Some(u);
                if step >= steps { break }
                match rx.recv_timeout(Duration::from_millis(LIGHT_STEP_MS)) {
                    Ok(mut newer) => {
                        while let Ok(n) = rx.try_recv() { newer = n }
                        start = u;
                        target = newer.clamp(0.0, 1.0);
                        step = 0;
                        steps = if (target - start).abs() < LIGHT_RAMP_THRESHOLD { 1 } else { LIGHT_RAMP_STEPS };
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }).expect("spawn backlight thread");
    send
}

fn read(saved: &[wifi::Saved]) -> State {
    let mut s = State { plane: plane().is_some(), cell: modem::read(), ..Default::default() };
    // It starts with its radio on, and a restart doesn't end aeroplane mode.
    if s.plane && s.cell.as_ref().is_some_and(|c| c.radio == Some(true)) && modem::radio(false) { s.cell = modem::read() }
    if let (Some(devices), Some(radio)) = (nmcli(&["-t", "-f", "TYPE", "device"]), nmcli(&["-t", "-f", "WIFI,WWAN", "radio"])) { (s.wifi, s.data) = radios(&devices, &radio) }
    if s.wifi == Some(true) { s.networks = wifi::list(saved) }
    if let Some(cell) = &s.cell { s.data = cell.data }
    s.light = backlight().and_then(|d| Some(raw_to_light(number(&d, "brightness")?, number(&d, "max_brightness")?)));
    s.clock = timedatectl(&["show", "-p", "Timezone", "-p", "NTP"]).and_then(|t| clock(&t));
    s.storage = run(("AZULEJO_DF", "df"), &["-B1", "--output=size,avail", &paths::data().to_string_lossy()]).and_then(|t| storage(&t));
    s
}

/// Beside the other jobs, as it can take most of a minute. `renew` says that
/// the ways in that are kept have changed.
fn join(way: Way, say: Arc<impl Fn(Event) + Send + Sync + 'static>, renew: Arc<AtomicBool>) {
    thread::spawn(move || {
        let joined = wifi::join(&way);
        renew.store(true, Ordering::Relaxed);
        say(if joined { Event::Joined } else { Event::NotJoined });
    });
}

/// Works beside the window: `say` gets the state now and then and after each
/// job, and what came of the job.
pub fn start(say: impl Fn(Event) + Send + Sync + 'static) -> mpsc::Sender<Job> {
    let (send, jobs) = mpsc::channel::<Job>();
    let say = Arc::new(say);
    thread::spawn(move || {
        let renew = Arc::new(AtomicBool::new(true));
        let mut saved = Vec::new();
        let mut refused = false;
        loop {
            if renew.swap(false, Ordering::Relaxed) { saved = wifi::saved() }
            let state = read(&saved);
            say(Event::State(state.clone()));
            // After the state, so that the switch is back by then.
            if std::mem::take(&mut refused) { say(Event::Refused) }
            let mut job = match jobs.recv_timeout(Duration::from_secs(5)) {
                Ok(job) => job,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return,
            };
            // A finger on the slider asks faster than this answers.
            let mut rest = jobs.try_iter().collect::<Vec<_>>().into_iter();
            loop {
                let next = rest.next();
                let done = match job {
                    Job::Read => true,
                    Job::Wifi(on) => nmcli(&["radio", "wifi", on_off(on)]).is_some(),
                    Job::Data(on) => set_data(on, &state),
                    Job::Sim(what) => modem::choose(what),
                    Job::Bluetooth(on) => bluetooth::set(on),
                    Job::Plane(on) => set_plane(on, &state),
                    Job::Scan => { wifi::scan(); renew.store(true, Ordering::Relaxed); true }
                    Job::Forget(name) => { renew.store(true, Ordering::Relaxed); wifi::forget(&name) }
                    Job::Join(way) => { join(way, say.clone(), renew.clone()); true }
                    Job::Zones => {
                        let zones = timedatectl(&["list-timezones"]).unwrap_or_default();
                        say(Event::Zones(zones.lines().map(String::from).collect()));
                        true
                    }
                    Job::Zone(zone) => timedatectl(&["set-timezone", &zone]).is_some(),
                    Job::AutoTime(on) => timedatectl(&["set-ntp", yes_no(on)]).is_some(),
                };
                refused |= !done;
                match next { Some(n) => job = n, None => break }
            }
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_tools_say() {
        assert_eq!(radios("wifi\nloopback\ngsm\n", "enabled:disabled\n"), (Some(true), Some(false)));
        assert_eq!(radios("loopback\nwifi-p2p\n", "enabled:enabled\n"), (None, None));
        assert_eq!(radios("wifi\n", ""), (Some(false), None));
        assert_eq!(clock("Timezone=Europe/Lisbon\nNTP=yes\n"), Some(("Europe/Lisbon".into(), true)));
        assert_eq!(clock("NTP=no\n"), None);
        assert_eq!(storage("     1B-blocks         Avail\n 115000000000   98000000000\n"), Some((115_000_000_000, 98_000_000_000)));
        assert_eq!(storage("df: no such file\n"), None);
    }

    #[test]
    fn perceptual_gamma_bounds_and_monotonicity() {
        for max in [1u32, 100, 1000, 4095] {
            let min = light_min_raw(max).min(max);
            assert_eq!(light_to_raw(0.0, max), min);
            assert_eq!(light_to_raw(-0.5, max), min);
            assert_eq!(light_to_raw(1.0, max), max);
            assert_eq!(light_to_raw(1.5, max), max);
            assert!((raw_to_light(min, max) - 0.0).abs() < 1e-6);
            if max > 1 {
                assert!((raw_to_light(max, max) - 1.0).abs() < 1e-6);
            }
            assert_eq!(raw_to_light(0, max), 0.0);
            assert!((raw_to_light(max + 50, max) - 1.0).abs() < 1e-6 || max == 1);
            let mut prev = 0;
            for i in 0..=100 {
                let u = i as f32 / 100.0;
                let raw = light_to_raw(u, max);
                assert!(raw >= prev && raw <= max, "monotonic for max={max} at u={u}");
                prev = raw;
            }
        }
        assert_eq!(light_to_raw(0.0, 0), 0);
        assert_eq!(raw_to_light(0, 0), 0.0);
    }

    #[test]
    fn perceptual_gamma_round_trip_and_low_end_resolution() {
        let max = 4095u32;
        assert_eq!(light_min_raw(max), 20);
        // Half slider gives much less than half raw luminance (gamma 2.2).
        let mid_raw = light_to_raw(0.5, max);
        assert!(mid_raw > 800 && mid_raw < 1000, "mid_raw={mid_raw}");
        // Low end has fine steps: 10% slider is well below 10% raw.
        let low_raw = light_to_raw(0.1, max);
        assert!(low_raw > light_min_raw(max) && low_raw < 100, "low_raw={low_raw}");
        // Round-trip accuracy across the range.
        for i in 0..=100 {
            let u = i as f32 / 100.0;
            let raw = light_to_raw(u, max);
            let back = raw_to_light(raw, max);
            assert!((back - u).abs() < 0.015, "round-trip u={u} -> raw={raw} -> back={back}");
        }
        // 1000-unit panel used in shell tests.
        assert_eq!(light_to_raw(0.0, 1000), 5);
        assert_eq!(light_to_raw(0.5, 1000), 222);
        assert_eq!(light_to_raw(1.0, 1000), 1000);
    }
}
