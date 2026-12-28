// SPDX-License-Identifier: MIT
//! The phone's side: the power button and the panel, through the kernel and
//! the windows' program.

use crate::{
    alarm, calls, fade_ramp, has_bit, inhibitor, is_button,
    thermal::{classify_zones, cpu_pct, gpu_pct, parse_freqs, pick_freq, state_json, Temps, Thermal, THERMAL_POLL},
    timeout, ButtonAction, ButtonHold, Do, Event, Facts, Key, Policy, FADE_STEP, FADE_STEPS, LOOK,
};
use std::{
    env, error::Error, fs::{self, File, OpenOptions}, io::Read, os::{fd::{AsRawFd, RawFd}, unix::{fs::OpenOptionsExt, net::UnixDatagram}},
    path::{Path, PathBuf}, process::{Command, Stdio}, thread, time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop, globals::{registry_queue_init, GlobalList, GlobalListContents},
    protocol::{wl_output::WlOutput, wl_registry::WlRegistry, wl_seat::WlSeat}, Connection, Dispatch, EventQueue, Proxy, QueueHandle,
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as idle, ExtIdleNotificationV1 as Idle}, ext_idle_notifier_v1::ExtIdleNotifierV1 as Notifier,
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1 as Manager, zwlr_output_power_v1::{self as power, Mode, ZwlrOutputPowerV1 as Power},
};

type Done<T = ()> = Result<T, Box<dyn Error>>;

const KEY_POWER: usize = 116;
/// A finger's place on a touchscreen.
const ABS_MT_POSITION_X: usize = 53;
/// The lock must be drawn before the display goes: its last picture is the
/// first one it shows when it comes back.
const DRAW: Duration = Duration::from_millis(300);
/// How long a sleep may take to begin.
const FALL: Duration = Duration::from_secs(30);
/// For tests: with this file there, the cable to a computer doesn't count.
const ANYWAY: &str = "/run/azulejo-sleep-anyway";
/// Pacman's lock while installing or updating packages.
const PACMAN_LOCK: &str = "/var/lib/pacman/db.lck";
/// Systemd-logind's active inhibitor records (plus `.ref` FIFOs, which we skip).
const INHIBIT_DIR: &str = "/run/systemd/inhibit";
/// How often to look again if no power button was ready at start.
const RETRY_BUTTON: Duration = Duration::from_secs(5);

fn read(path: impl AsRef<Path>) -> Option<String> { fs::read_to_string(path).ok() }
fn list(dir: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> { fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) }
fn socket() -> Done<PathBuf> { Ok(PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or("no XDG_RUNTIME_DIR")?).join("azulejo-power")) }
fn state_file() -> Option<PathBuf> { Some(PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?).join("azulejo-power-state.json")) }

pub fn tell(word: &str) -> Done {
    UnixDatagram::unbound()?.send_to(word.as_bytes(), socket()?).map_err(|e| format!("the service isn't there: {e}"))?;
    Ok(())
}

// ---------------------------------------------------------------- the display

#[derive(Default)]
struct State { idle: bool, on: Option<bool> }

struct Display { globals: GlobalList, queue: EventQueue<State>, state: State, connection: Connection, power: Power }

impl Display {
    fn open() -> Done<Display> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        let output: WlOutput = globals.bind(&qh, 1..=1, ())?;
        let manager: Manager = globals.bind(&qh, 1..=1, ())?;
        let power = manager.get_output_power(&output, &qh, ());
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        Ok(Display { globals, queue, state, connection, power })
    }
    fn set(&mut self, on: bool) -> Done {
        self.power.set_mode(if on { Mode::On } else { Mode::Off });
        self.queue.roundtrip(&mut self.state)?;
        Ok(())
    }
}

/// What the display itself says: from the running service's state snapshot
/// (which holds the exclusive wlr-output-power handle), or directly from the
/// compositor when the service isn't running.
pub fn status() -> Done<bool> {
    if socket().is_ok_and(|s| s.exists()) {
        if let Some(on) = state_file()
            .and_then(read)
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| match v["screen"].as_str() { Some("on") => Some(true), Some("off") => Some(false), _ => None })
        {
            return Ok(on);
        }
    }
    Display::open()?.state.on.ok_or_else(|| "the display doesn't say".into())
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<Power, ()> for State {
    fn event(s: &mut Self, _: &Power, e: power::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let power::Event::Mode { mode } = e { s.on = mode.into_result().ok().map(|m| m == Mode::On) }
    }
}
impl Dispatch<Idle, ()> for State {
    fn event(s: &mut Self, _: &Idle, e: idle::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e { idle::Event::Idled => s.idle = true, idle::Event::Resumed => s.idle = false, _ => {} }
    }
}
delegate_noop!(State: Notifier);
delegate_noop!(State: Manager);
delegate_noop!(State: ignore WlOutput);
delegate_noop!(State: ignore WlSeat);

/// 0 lit, 4 dark: the panel's own switch, at once.
fn panel(to: &str) {
    for b in list("/sys/class/backlight") {
        if let Err(e) = fs::write(b.join("bl_power"), to) { eprintln!("azulejo-power: {}: {e}", b.display()) }
    }
}

struct BacklightLevel { path: PathBuf, raw: u32, max: u32 }

fn read_backlights() -> Vec<BacklightLevel> {
    list("/sys/class/backlight").filter_map(|b| {
        let max = read(b.join("max_brightness"))?.trim().parse::<u32>().ok().filter(|&m| m > 0)?;
        let raw = read(b.join("brightness"))?.trim().parse::<u32>().ok()?;
        Some(BacklightLevel { path: b.join("brightness"), raw, max })
    }).collect()
}

/// Smoothly ramps sysfs backlight brightness down before blanking or up after waking.
fn fade_backlights(levels: &[BacklightLevel], fade_in: bool) {
    let less_motion = serde_json::from_str::<serde_json::Value>(&screen_settings())
        .is_ok_and(|settings| settings["reducedMotion"] == true);
    let steps = if less_motion { 4 } else { FADE_STEPS };
    let ramps: Vec<(&Path, Vec<u32>)> = levels.iter().filter_map(|b| {
        if b.raw == 0 || b.max == 0 { return None }
        let (from, to) = if fade_in { (0, b.raw) } else { (b.raw, 0) };
        Some((b.path.as_path(), fade_ramp(from, to, b.max, steps)))
    }).collect();
    if ramps.is_empty() { return }
    let steps = ramps.iter().map(|(_, r)| r.len()).max().unwrap_or(0);
    let mut last: Vec<Option<u32>> = vec![None; ramps.len()];
    for step in 0..steps {
        let mut any_ok = false;
        for (idx, (path, ramp)) in ramps.iter().enumerate() {
            let val = ramp[step.min(ramp.len() - 1)];
            if last[idx] == Some(val) {
                any_ok = true;
                continue;
            }
            if fs::write(path, val.to_string()).is_ok() {
                last[idx] = Some(val);
                any_ok = true;
            }
        }
        if !any_ok { break }
        if step + 1 < steps { thread::sleep(FADE_STEP) }
    }
}

/// A deaf touchscreen says nothing to any program, and lets go of the
/// fingers that were on it.
fn touch(deaf: bool) {
    for i in list("/sys/class/input").filter(|i| read(i.join("capabilities/abs")).is_some_and(|c| has_bit(&c, ABS_MT_POSITION_X))) {
        if let Err(e) = fs::write(i.join("inhibited"), if deaf { "1" } else { "0" }) { eprintln!("azulejo-power: the touchscreen: {e}") }
    }
}

// ----------------------------------------------------------------- the button

struct Button { input: File, hold: ButtonHold }

/// Every device with a power button.
fn buttons(warn: bool) -> Vec<Button> {
    list("/sys/class/input").filter_map(|e| {
        let name = e.file_name()?.to_str()?.to_owned();
        if !name.starts_with("event") || !has_bit(&read(e.join("device/capabilities/key"))?, KEY_POWER) { return None }
        OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(Path::new("/dev/input").join(name))
            .inspect_err(|e| if warn { eprintln!("azulejo-power: the power button: {e}") }).ok()
            .map(|input| Button { input, hold: ButtonHold::default() })
    }).collect()
}

/// Button edges since the last look. Kernel repeats don't count as presses.
fn edges(button: &mut File) -> std::io::Result<Vec<Key>> {
    const SIZE: usize = size_of::<libc::input_event>();
    const AT: usize = std::mem::offset_of!(libc::input_event, type_);
    let mut keys = Vec::new();
    let mut b = [0; SIZE * 16];
    loop {
        match button.read(&mut b) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(got) => for e in b[..got].chunks_exact(SIZE) {
                if e[AT..AT + 2] != 1u16.to_ne_bytes() || e[AT + 2..AT + 4] != (KEY_POWER as u16).to_ne_bytes() { continue }
                match i32::from_ne_bytes(e[AT + 4..AT + 8].try_into().unwrap()) {
                    0 => keys.push(Key::Up),
                    1 => keys.push(Key::Down),
                    _ => {}
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(keys),
            Err(e) => return Err(e),
        }
    }
}

// ------------------------------------------------------------------ the facts

/// Whether a sound plays or is recorded: /proc/asound/card0/pcm0p/sub0/status.
fn sound() -> bool {
    let inside = |dir: PathBuf, start: &'static str| list(dir).filter(move |p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start)));
    inside("/proc/asound".into(), "card").flat_map(|c| inside(c, "pcm")).flat_map(|p| inside(p, "sub"))
        .any(|s| read(s.join("status")).is_some_and(|t| t.contains("RUNNING")))
}

/// Whether another service holds a blocking systemd sleep inhibitor.
fn inhibited() -> Option<String> {
    list(INHIBIT_DIR).filter(|p| {
        p.extension().is_none() && fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
    }).find_map(|p| read(p).and_then(|t| inhibitor(&t)))
}

fn alarm_rings() -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    alarm(&read("/run/azulejo-alarms/state.json").unwrap_or_default(), now)
}

fn facts() -> Facts {
    let (call, ringing) = calls(&read("/run/azulejo-modem/state.json").unwrap_or_default());
    Facts {
        call, ringing,
        alarm: alarm_rings(),
        sound: sound(),
        update: Path::new(PACMAN_LOCK).exists(),
        inhibited: inhibited(),
        computer: list("/sys/class/udc").any(|u| read(u.join("state")).is_some_and(|s| s.trim() == "configured")) && !Path::new(ANYWAY).exists(),
        busy: list("/sys/class/wakeup").find(|w| read(w.join("active_time_ms")).is_some_and(|t| t.trim() != "0"))
            .map(|w| read(w.join("name")).unwrap_or_default().trim().to_owned()),
    }
}

/// The last word before any sleep, whoever asked for it. The system asks this
/// at the start of systemd-suspend.service, and an error calls the sleep off.
pub fn may_sleep() -> Done {
    if list("/sys/class/backlight").any(|b| read(b.join("bl_power")).is_some_and(|p| p.trim() == "0")) { return Err("no sleep: the screen is on".into()) }
    // A busy driver passes in a moment, and the kernel asks it itself.
    match (Facts { busy: None, ..facts() }).awake_for() { Some(why) => Err(format!("no sleep: {why}").into()), None => Ok(()) }
}

/// One of the kernel's notes on the sleeps so far.
fn note(name: &str) -> String { read(Path::new("/sys/power/suspend_stats").join(name)).unwrap_or_default().trim().replace('\n', " ") }
fn slept() -> Option<(u64, u64)> { Some((note("success").parse().ok()?, note("fail").parse().ok()?)) }

/// Asks for sleep and says how it went, when the phone is back. The button and
/// a call still count until it sleeps: `may_sleep` then calls it off.
fn sleep(buttons: &mut [Button]) -> Event {
    let Some(before) = slept() else { return Event::Refused };
    println!("azulejo-power: to sleep");
    // Through logind: it asks who else must stay awake, and tells the services.
    let asked = Command::new("systemctl").args(["suspend", "--no-ask-password"]).stdin(Stdio::null()).status();
    if !asked.is_ok_and(|s| s.success()) { return Event::Refused }
    let began = Instant::now(); // this clock stops during the sleep
    while began.elapsed() < FALL {
        let now = slept().unwrap_or(before);
        if now.1 > before.1 {
            println!("azulejo-power: the sleep failed: {} {}", note("last_failed_step"), note("last_failed_dev"));
            return Event::Refused;
        }
        if now.0 > before.0 {
            let by_button = read("/sys/power/pm_wakeup_irq").is_some_and(|irq| is_button(&read("/proc/interrupts").unwrap_or_default(), &irq));
            println!("azulejo-power: awake{}", if by_button { ", by the power button" } else { "" });
            return Event::Woke { by_button };
        }
        if buttons.iter_mut().any(|b| edges(&mut b.input).is_ok_and(|keys| keys.contains(&Key::Down))) { return Event::Button }
        let f = facts();
        if f.ringing || f.alarm { return Event::On }
        thread::sleep(Duration::from_millis(50));
    }
    println!("azulejo-power: the sleep never began");
    Event::Refused
}

// ------------------------------------------------------ thermal & frequencies

struct FreqDev {
    max_path: PathBuf,
    cur_path: Option<PathBuf>,
    available: Vec<u64>,
    min: u64,
    max: u64,
    is_little: bool,
    last: Option<u64>,
    warned: bool,
}

impl FreqDev {
    fn apply(&mut self, pct: u32) {
        let target = pick_freq(&self.available, self.min, self.max, pct);
        if self.last == Some(target) { return }
        match fs::write(&self.max_path, format!("{target}\n")) {
            Ok(()) => self.last = Some(target),
            Err(e) if !self.warned => {
                eprintln!("azulejo-power: {}: {e}", self.max_path.display());
                self.warned = true;
            }
            Err(_) => {}
        }
    }
    fn current_hz(&self) -> Option<u64> {
        self.cur_path.as_ref().and_then(|p| read(p)?.trim().parse::<u64>().ok()).or(self.last).or(Some(self.max))
    }
}

struct Governor {
    thermal: Thermal,
    temps: Temps,
    gpus: Vec<FreqDev>,
    cpus: Vec<FreqDev>,
}

impl Governor {
    fn open() -> Governor {
        // GPU devfreq: NEVER touch power/control (must stay "on" on cheetah).
        let gpus: Vec<FreqDev> = list("/sys/class/devfreq").filter_map(|d| {
            let max_path = d.join("max_freq");
            if !max_path.exists() { return None }
            let available = parse_freqs(&read(d.join("available_frequencies")).unwrap_or_default());
            let min = available.first().copied().or_else(|| read(d.join("min_freq"))?.trim().parse().ok())?;
            let max = available.last().copied().or_else(|| read(&max_path)?.trim().parse().ok())?;
            Some(FreqDev { max_path, cur_path: Some(d.join("cur_freq")), available, min, max, is_little: false, last: None, warned: false })
        }).collect();

        let mut cpus: Vec<FreqDev> = list("/sys/devices/system/cpu/cpufreq").filter_map(|p| {
            let name = p.file_name()?.to_str()?;
            if !name.starts_with("policy") { return None }
            let max_path = p.join("scaling_max_freq");
            if !max_path.exists() { return None }
            let available = parse_freqs(&read(p.join("scaling_available_frequencies")).unwrap_or_default());
            let min = read(p.join("cpuinfo_min_freq")).and_then(|s| s.trim().parse().ok()).or_else(|| available.first().copied())?;
            let max = read(p.join("cpuinfo_max_freq")).and_then(|s| s.trim().parse().ok()).or_else(|| available.last().copied())?;
            Some(FreqDev { max_path, cur_path: None, available, min, max, is_little: false, last: None, warned: false })
        }).collect();
        let min_cluster = cpus.iter().map(|c| c.max).min();
        let max_cluster = cpus.iter().map(|c| c.max).max();
        if let (Some(lo), Some(hi)) = (min_cluster, max_cluster) {
            if lo < hi {
                for c in &mut cpus { c.is_little = c.max == lo }
            }
        }
        Governor { thermal: Thermal::default(), temps: Temps::default(), gpus, cpus }
    }

    fn sample(&mut self, dark: bool) {
        let zones: Vec<(String, i32)> = list("/sys/class/thermal").filter_map(|z| {
            let name = z.file_name()?.to_str()?;
            if !name.starts_with("thermal_zone") { return None }
            let kind = read(z.join("type"))?.trim().to_owned();
            let mc = read(z.join("temp"))?.trim().parse::<i32>().ok()?;
            Some((kind, mc))
        }).collect();
        self.temps = classify_zones(zones.iter().map(|(k, v)| (k.as_str(), *v)));
        if self.thermal.update(self.temps) {
            let fmt = |c: Option<i32>| c.map_or_else(|| "-".into(), |v| format!("{v} C"));
            println!("azulejo-power: thermal {} (soc {}, battery {})", self.thermal.level().name(), fmt(self.temps.soc_c()), fmt(self.temps.battery_c()));
        }
        self.apply(dark);
    }

    fn apply_freqs(&mut self, dark: bool) {
        let level = self.thermal.level();
        let gp = gpu_pct(level, dark);
        for g in &mut self.gpus { g.apply(gp) }
        for c in &mut self.cpus { c.apply(cpu_pct(level, c.is_little)) }
    }

    fn apply(&mut self, dark: bool) {
        self.apply_freqs(dark);
        self.write_state(dark);
    }

    fn write_state(&self, dark: bool) {
        let Some(path) = state_file() else { return };
        let gpu_hz = self.gpus.first().and_then(FreqDev::current_hz);
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, state_json(dark, self.thermal.level(), self.temps, gpu_hz)).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

// ---------------------------------------------------------------- the service

fn screen_settings() -> String {
    let home = || env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    let dir = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(home);
    dir.and_then(|d| read(d.join("azulejo/start.json"))).unwrap_or_default()
}

struct Service { display: Display, policy: Policy, notifier: Notifier, seat: WlSeat, idle: Option<Idle>, buttons: Vec<Button>, governor: Governor, saved_brightness: Vec<BacklightLevel>, start: Instant }

impl Service {
    fn now(&self) -> Duration { self.start.elapsed() }

    /// Counts the time from now, for a lit screen.
    fn count(&mut self) {
        if let Some(i) = self.idle.take() { i.destroy() }
        self.display.state.idle = false;
        if self.policy.dark() { return }
        self.idle = Some(self.notifier.get_idle_notification(timeout(&screen_settings()).as_millis() as u32, &self.seat, &self.display.queue.handle(), ()));
    }
    fn light(&mut self) -> Done {
        self.governor.apply_freqs(false);
        let saved = std::mem::take(&mut self.saved_brightness);
        for b in &saved {
            if b.raw > 0 { let _ = fs::write(&b.path, "0"); }
        }
        self.display.set(true)?;
        panel("0");
        fade_backlights(&saved, true);
        touch(false);
        self.count();
        self.governor.write_state(false);
        Ok(())
    }
    fn darken(&mut self) -> Done {
        self.policy.ringing(calls(&read("/run/azulejo-modem/state.json").unwrap_or_default()).1 || alarm_rings());
        for button in &mut self.buttons { button.hold.cancel(); }
        touch(true);
        let lock_at = Instant::now();
        let locked = Command::new("azulejo-shell").arg("lock").stdin(Stdio::null()).status();
        if !locked.is_ok_and(|s| s.success()) { eprintln!("azulejo-power: the start screen didn't lock") }
        let levels = read_backlights();
        fade_backlights(&levels, false);
        self.saved_brightness = levels;
        panel("4");
        self.count();
        thread::sleep(DRAW.saturating_sub(lock_at.elapsed()));
        let done = self.display.set(false);
        if done.is_ok() { self.governor.apply(true) }
        done
    }
    fn hear(&mut self, event: Event) -> Done {
        let what = self.policy.hear(event, self.now());
        self.act(what)
    }

    fn button(&mut self, action: Option<ButtonAction>) -> Done {
        match action {
            Some(ButtonAction::Toggle) => self.hear(Event::Button),
            Some(ButtonAction::Menu) if !self.policy.dark() => {
                let opened = Command::new("azulejo-shell").arg("power-menu").stdin(Stdio::null()).status();
                if !opened.is_ok_and(|s| s.success()) {
                    eprintln!("azulejo-power: the shell didn't accept the power menu request");
                }
                self.count();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn read_buttons(&mut self) -> Done {
        let mut i = 0;
        while i < self.buttons.len() {
            let keys = match edges(&mut self.buttons[i].input) {
                Ok(keys) => keys,
                Err(e) => {
                    eprintln!("azulejo-power: the power button: {e}");
                    self.buttons.remove(i);
                    continue;
                }
            };
            for key in keys {
                let now = self.now();
                let hold = &mut self.buttons[i].hold;
                let already_pending = hold.deadline().is_some();
                let action = hold.key(key, now, self.policy.dark(), self.policy.accepts_button(now));
                if !already_pending && hold.deadline().is_some() { self.count(); }
                self.button(action)?;
            }
            let now = self.now();
            let action = self.buttons[i].hold.tick(now);
            self.button(action)?;
            i += 1;
        }
        Ok(())
    }
    fn act(&mut self, what: Option<Do>) -> Done {
        match what {
            None => Ok(()),
            Some(Do::Light) => self.light(),
            Some(Do::Dark) => self.darken(),
            Some(Do::Sleep) => { let how = sleep(&mut self.buttons); self.hear(how) }
        }
    }
}

/// Until one of these has something to say, or the time is over.
fn wait(fds: &[RawFd], time: Option<Duration>) {
    let mut polls: Vec<_> = fds.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    // SAFETY: the pointer and the count are the vector's.
    unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as _, time.map_or(-1, |t| t.as_millis() as libc::c_int)) };
}

pub fn run() -> Done {
    let display = Display::open()?;
    let qh = display.queue.handle();
    let (notifier, seat) = (display.globals.bind(&qh, 1..=1, ())?, display.globals.bind(&qh, 1..=1, ())?);
    let path = socket()?;
    let _ = fs::remove_file(&path);
    let words = UnixDatagram::bind(&path)?;
    words.set_nonblocking(true)?;
    let found = buttons(true);
    let mut missing = found.is_empty();
    if missing { eprintln!("azulejo-power: no power button") }
    let mut last_button_try = Instant::now();
    let mut last_thermal = Instant::now();
    let mut s = Service { display, policy: Policy::default(), notifier, seat, idle: None, buttons: found, governor: Governor::open(), saved_brightness: Vec::new(), start: Instant::now() };
    s.governor.sample(false);
    s.light()?; // whatever an earlier one left
    let mut said = None;
    loop {
        s.display.connection.flush()?;
        if s.display.queue.dispatch_pending(&mut s.display.state)? == 0 {
            if let Some(read) = s.display.queue.prepare_read() {
                let mut fds = vec![read.connection_fd().as_raw_fd(), words.as_raw_fd()];
                fds.extend(s.buttons.iter().map(|b| b.input.as_raw_fd()));
                let usual = if s.policy.dark() { LOOK } else { THERMAL_POLL };
                let deadline = s.buttons.iter().filter_map(|b| b.hold.deadline()).min();
                let wait_for = Some(deadline.map_or(usual, |at| usual.min(at.saturating_sub(s.now()))));
                wait(&fds, wait_for);
                match read.read() {
                    Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    r => { r?; }
                }
            }
            s.display.queue.dispatch_pending(&mut s.display.state)?;
        }
        if last_thermal.elapsed() >= THERMAL_POLL {
            last_thermal = Instant::now();
            s.governor.sample(s.policy.dark());
        }
        if s.buttons.is_empty() && last_button_try.elapsed() >= RETRY_BUTTON {
            last_button_try = Instant::now();
            s.buttons = buttons(false);
            if !s.buttons.is_empty() {
                println!("azulejo-power: power button ready");
                missing = false;
            }
        }
        s.read_buttons()?;
        if s.buttons.is_empty() && !missing {
            eprintln!("azulejo-power: no power button");
            missing = true;
            last_button_try = Instant::now();
        }
        let mut b = [0; 16];
        while let Ok(n) = words.recv(&mut b) {
            match &b[..n] {
                b"on" => s.hear(Event::On)?,
                b"off" => s.hear(Event::Off)?,
                b"toggle" => s.hear(Event::Toggle)?,
                b"settings" => s.count(),
                _ => {}
            }
        }
        if std::mem::take(&mut s.display.state.idle) { s.hear(Event::Idle)? }
        if s.policy.dark() {
            let facts = facts();
            // The modem's link comes and goes all the time: not worth a line.
            let why = Facts { busy: None, ..facts.clone() }.awake_for();
            if why != said {
                if let Some(w) = &why { println!("azulejo-power: dark, but awake for {w}") }
                said = why;
            }
            let what = s.policy.look(&facts, s.now());
            s.act(what)?;
        } else {
            said = None;
        }
    }
}
