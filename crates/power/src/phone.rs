// SPDX-License-Identifier: MIT
//! The phone's side: the power button and the panel, through the kernel and
//! the windows' program.

use crate::{calls, has_bit, inhibitor, is_button, timeout, Do, Event, Facts, Policy, LOOK};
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

/// What the display itself says.
pub fn status() -> Done<bool> { Display::open()?.state.on.ok_or_else(|| "the display doesn't say".into()) }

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

/// A deaf touchscreen says nothing to any program, and lets go of the
/// fingers that were on it.
fn touch(deaf: bool) {
    for i in list("/sys/class/input").filter(|i| read(i.join("capabilities/abs")).is_some_and(|c| has_bit(&c, ABS_MT_POSITION_X))) {
        if let Err(e) = fs::write(i.join("inhibited"), if deaf { "1" } else { "0" }) { eprintln!("azulejo-power: the touchscreen: {e}") }
    }
}

// ----------------------------------------------------------------- the button

/// Every device with a power button.
fn buttons(warn: bool) -> Vec<File> {
    list("/sys/class/input").filter_map(|e| {
        let name = e.file_name()?.to_str()?.to_owned();
        if !name.starts_with("event") || !has_bit(&read(e.join("device/capabilities/key"))?, KEY_POWER) { return None }
        OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(Path::new("/dev/input").join(name))
            .inspect_err(|e| if warn { eprintln!("azulejo-power: the power button: {e}") }).ok()
    }).collect()
}

/// How often the button went down since the last look; an error when it is gone.
fn presses(button: &mut File) -> std::io::Result<usize> {
    const SIZE: usize = size_of::<libc::input_event>();
    const AT: usize = std::mem::offset_of!(libc::input_event, type_);
    let (mut n, mut b) = (0, [0; SIZE * 16]);
    loop {
        match button.read(&mut b) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(got) => n += b[..got].chunks_exact(SIZE).filter(|e| {
                // The kind (a key), the code and the value (down), as the kernel lays them out.
                let mut down = [0; 8];
                down[..2].copy_from_slice(&1u16.to_ne_bytes());
                down[2..4].copy_from_slice(&(KEY_POWER as u16).to_ne_bytes());
                down[4..].copy_from_slice(&1i32.to_ne_bytes());
                e[AT..AT + 8] == down
            }).count(),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(n),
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

fn facts() -> Facts {
    let (call, ringing) = calls(&read("/run/azulejo-modem/state.json").unwrap_or_default());
    Facts {
        call, ringing,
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
fn sleep(buttons: &mut [File]) -> Event {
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
        if buttons.iter_mut().any(|b| presses(b).is_ok_and(|n| n > 0)) { return Event::Button }
        if facts().ringing { return Event::On }
        thread::sleep(Duration::from_millis(50));
    }
    println!("azulejo-power: the sleep never began");
    Event::Refused
}

// ---------------------------------------------------------------- the service

fn settings() -> Duration {
    let home = || env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
    let dir = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(home);
    timeout(&dir.and_then(|d| read(d.join("azulejo/start.json"))).unwrap_or_default())
}

struct Service { display: Display, policy: Policy, notifier: Notifier, seat: WlSeat, idle: Option<Idle>, buttons: Vec<File>, start: Instant }

impl Service {
    fn now(&self) -> Duration { self.start.elapsed() }

    /// Counts the time from now, for a lit screen.
    fn count(&mut self) {
        if let Some(i) = self.idle.take() { i.destroy() }
        self.display.state.idle = false;
        if self.policy.dark() { return }
        self.idle = Some(self.notifier.get_idle_notification(settings().as_millis() as u32, &self.seat, &self.display.queue.handle(), ()));
    }
    fn light(&mut self) -> Done {
        self.display.set(true)?;
        panel("0");
        touch(false);
        self.count();
        Ok(())
    }
    fn darken(&mut self) -> Done {
        self.policy.ringing(calls(&read("/run/azulejo-modem/state.json").unwrap_or_default()).1);
        panel("4");
        touch(true);
        self.count();
        let locked = Command::new("azulejo-shell").arg("lock").stdin(Stdio::null()).status();
        if !locked.is_ok_and(|s| s.success()) { eprintln!("azulejo-power: the start screen didn't lock") }
        thread::sleep(DRAW);
        self.display.set(false)
    }
    fn hear(&mut self, event: Event) -> Done {
        let what = self.policy.hear(event, self.now());
        self.act(what)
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
    let mut s = Service { display, policy: Policy::default(), notifier, seat, idle: None, buttons: found, start: Instant::now() };
    s.light()?; // whatever an earlier one left
    let mut said = None;
    loop {
        s.display.connection.flush()?;
        if s.display.queue.dispatch_pending(&mut s.display.state)? == 0 {
            if let Some(read) = s.display.queue.prepare_read() {
                let mut fds = vec![read.connection_fd().as_raw_fd(), words.as_raw_fd()];
                fds.extend(s.buttons.iter().map(|b| b.as_raw_fd()));
                let wait_for = if s.policy.dark() { Some(LOOK) } else if s.buttons.is_empty() { Some(RETRY_BUTTON) } else { None };
                wait(&fds, wait_for);
                match read.read() {
                    Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    r => { r?; }
                }
            }
            s.display.queue.dispatch_pending(&mut s.display.state)?;
        }
        if s.buttons.is_empty() && last_button_try.elapsed() >= RETRY_BUTTON {
            last_button_try = Instant::now();
            s.buttons = buttons(false);
            if !s.buttons.is_empty() {
                println!("azulejo-power: power button ready");
                missing = false;
            }
        }
        let mut pressed = 0;
        s.buttons.retain_mut(|b| presses(b).map(|n| pressed += n).inspect_err(|e| eprintln!("azulejo-power: the power button: {e}")).is_ok());
        if s.buttons.is_empty() && !missing {
            eprintln!("azulejo-power: no power button");
            missing = true;
            last_button_try = Instant::now();
        }
        for _ in 0..pressed { s.hear(Event::Button)? }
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
