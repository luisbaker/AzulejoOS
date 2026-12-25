// SPDX-License-Identifier: MIT
//! Brightness, Wi-Fi, mobile data and Bluetooth, through what the system has:
//! the kernel's files, `nmcli` and `busctl`. What isn't there says `None`,
//! and the panel leaves it out.

use std::{env, fs, path::{Path, PathBuf}, process::{Command, Stdio}, sync::mpsc, thread, time::Duration};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub wifi: Option<bool>,
    /// The network it is on.
    pub network: Option<String>,
    pub data: Option<bool>,
    pub bluetooth: Option<bool>,
    /// 0 to 1.
    pub light: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job { Read, Wifi(bool), Data(bool), Bluetooth(bool), Light(f32) }

fn run(var: &str, program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(env::var(var).unwrap_or_else(|_| program.into())).args(args)
        .env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
fn nmcli(args: &[&str]) -> Option<String> { run("AZULEJO_NMCLI", "nmcli", &[&["--wait", "5"], args].concat()) }
fn busctl(args: &[&str]) -> Option<String> { run("AZULEJO_BUSCTL", "busctl", &[&["--system", "--timeout=5"], args].concat()) }

/// The fields of a line of `nmcli -t`, where `\:` is a colon.
fn fields(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ':' => all.push(String::new()),
            '\\' => all.last_mut().unwrap().extend(chars.next()),
            c => all.last_mut().unwrap().push(c),
        }
    }
    all
}

/// From `nmcli -t -f TYPE,STATE,CONNECTION device` and `nmcli -t -f WIFI,WWAN radio`.
fn network(devices: &str, radio: &str) -> State {
    let radio = fields(radio.trim());
    let on = |i: usize| radio.get(i).is_some_and(|r| r == "enabled");
    let mut s = State::default();
    for d in devices.lines().map(fields).filter(|d| d.len() == 3) {
        match d[0].as_str() {
            "wifi" => {
                s.wifi = Some(on(0));
                if d[1] == "connected" { s.network = Some(d[2].clone()) }
            }
            "gsm" => s.data = Some(on(1)),
            _ => {}
        }
    }
    s
}

fn backlight() -> Option<PathBuf> {
    let base = env::var_os("AZULEJO_BACKLIGHT").map_or_else(|| "/sys/class/backlight".into(), PathBuf::from);
    fs::read_dir(base).ok()?.flatten().map(|d| d.path()).find(|d| number(d, "max_brightness").is_some_and(|m| m > 0))
}
fn number(dir: &Path, file: &str) -> Option<u32> { fs::read_to_string(dir.join(file)).ok()?.trim().parse().ok() }

fn read() -> State {
    let mut s = match (nmcli(&["-t", "-f", "TYPE,STATE,CONNECTION", "device"]), nmcli(&["-t", "-f", "WIFI,WWAN", "radio"])) {
        (Some(d), Some(r)) => network(&d, &r),
        _ => State::default(),
    };
    s.bluetooth = busctl(&["get-property", "org.bluez", "/org/bluez/hci0", "org.bluez.Adapter1", "Powered"]).map(|p| p.trim() == "b true");
    s.light = backlight().and_then(|d| Some(number(&d, "brightness")? as f32 / number(&d, "max_brightness")? as f32));
    s
}

fn word(on: bool) -> &'static str { if on { "on" } else { "off" } }

/// Whether the system took it.
fn act(job: &Job) -> bool {
    match *job {
        Job::Read => true,
        Job::Wifi(on) => nmcli(&["radio", "wifi", word(on)]).is_some(),
        Job::Data(on) => nmcli(&["radio", "wwan", word(on)]).is_some(),
        Job::Bluetooth(on) => busctl(&["set-property", "org.bluez", "/org/bluez/hci0", "org.bluez.Adapter1", "Powered", "b", if on { "true" } else { "false" }]).is_some(),
        Job::Light(to) => {
            let Some((dir, max)) = backlight().and_then(|d| { let m = number(&d, "max_brightness")?; Some((d, m)) }) else { return false };
            // Never black: the way back must be seen.
            let value = ((to.clamp(0., 1.) * max as f32) as u32).max((max / 50).max(1)).to_string();
            // The file, where the user may write it; or else the session's own way.
            fs::write(dir.join("brightness"), &value).is_ok() || busctl(&[
                "call", "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session",
                "SetBrightness", "ssu", "backlight", &dir.file_name().unwrap_or_default().to_string_lossy(), &value,
            ]).is_some()
        }
    }
}

/// Works beside the window: `say` gets the state now and then and after each
/// job, and whether the job was done.
pub fn start(say: impl Fn(State, bool) + Send + 'static) -> mpsc::Sender<Job> {
    let (send, jobs) = mpsc::channel::<Job>();
    thread::spawn(move || {
        let mut done = true;
        loop {
            say(read(), done);
            let mut job = match jobs.recv_timeout(Duration::from_secs(20)) {
                Ok(job) => job,
                Err(mpsc::RecvTimeoutError::Timeout) => Job::Read,
                Err(_) => return,
            };
            // A finger on the slider asks faster than this answers.
            done = true;
            while let Ok(next) = jobs.try_recv() {
                if !matches!((&job, &next), (Job::Light(_), Job::Light(_))) { done &= act(&job) }
                job = next;
            }
            done &= act(&job);
        }
    });
    send
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_networkmanager_says() {
        let s = network("wifi:connected:Casa\\: 5 GHz\nloopback:unmanaged:\ngsm:disconnected:\n", "enabled:disabled\n");
        assert_eq!((s.wifi, s.network.as_deref(), s.data), (Some(true), Some("Casa: 5 GHz"), Some(false)));
        assert_eq!(network("loopback:unmanaged:\n", "enabled:enabled\n"), State::default());
        assert_eq!(network("wifi:unavailable:\n", "").wifi, Some(false));
    }
}
