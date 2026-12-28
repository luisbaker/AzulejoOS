// SPDX-License-Identifier: MIT
//! The start screen as the owner uses it, on the whole screen of the phone:
//! lock, tiles, app list, panel and settings, in English and Portuguese.
//! AZULEJO_SHOTS names a folder for pictures.

use std::{cell::{Cell, RefCell}, collections::VecDeque, env, fs, io::{BufRead, BufReader, Read, Write}, path::{Path, PathBuf}, rc::Rc, sync::{Arc, Mutex}, time::Duration};

use azulejo_shell::{Device, MainWindow, Theme};
use i_slint_backend_testing::{ElementHandle, ElementQuery};
use slint::{
    platform::{software_renderer::{MinimalSoftwareWindow, RepaintBufferType}, EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent},
    ComponentHandle, EventLoopError, LogicalPosition, Model, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer,
};

const W: u32 = 480;
const H: u32 = 1040;
type Queue = Arc<Mutex<VecDeque<Box<dyn FnOnce() + Send>>>>;

/// The time is the test's own, so that a motion can be looked at half way.
struct Headless { window: Rc<MinimalSoftwareWindow>, now: Rc<Cell<u64>>, queue: Queue }
struct Proxy(Queue);
impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> { Ok(()) }
    fn invoke_from_event_loop(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), EventLoopError> {
        self.0.lock().unwrap().push_back(job);
        Ok(())
    }
}
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> { Ok(self.window.clone()) }
    fn duration_since_start(&self) -> Duration { Duration::from_millis(self.now.get()) }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> { Some(Box::new(Proxy(self.queue.clone()))) }
}

/// A finger and eyes. `azulejo::testing` has the screen of an app; this has
/// the phone's.
struct Phone { window: Rc<MinimalSoftwareWindow>, now: Rc<Cell<u64>>, queue: Queue, pixels: RefCell<SharedPixelBuffer<Rgb8Pixel>>, ui: RefCell<Option<MainWindow>> }

impl Phone {
    fn new() -> Phone {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        let (queue, now) = (Queue::default(), Rc::new(Cell::new(1000)));
        slint::platform::set_platform(Box::new(Headless { window: window.clone(), now: now.clone(), queue: queue.clone() })).unwrap();
        window.set_size(PhysicalSize::new(W, H));
        Phone { window, now, queue, pixels: RefCell::new(SharedPixelBuffer::new(W, H)), ui: RefCell::new(None) }
    }
    fn ui(&self) -> MainWindow { self.ui.borrow().as_ref().unwrap().clone_strong() }
    /// Starts the shell, as after a restart.
    fn boot(&self) {
        *self.ui.borrow_mut() = None;
        let ui = azulejo_shell::open().unwrap();
        ui.show().unwrap();
        *self.ui.borrow_mut() = Some(ui);
        self.wait(700);
    }
    fn wait(&self, ms: u64) {
        let end = self.now.get() + ms;
        loop {
            while let Some(job) = { let j = self.queue.lock().unwrap().pop_front(); j } { job() }
            slint::platform::update_timers_and_animations();
            self.window.draw_if_needed(|r| { r.render(self.pixels.borrow_mut().make_mut_slice(), W as usize); });
            if self.now.get() >= end { break }
            self.now.set(end.min(self.now.get() + 8));
        }
    }
    /// For what other threads and programs do: the phone's time stands still.
    #[track_caller]
    fn until(&self, what: &str, f: impl Fn() -> bool) {
        for _ in 0..400 {
            self.wait(0);
            if f() { return }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("never: {what}");
    }
    /// Everything a screen reader can reach by this name, on the screen or not.
    fn all(&self, label: &str) -> Vec<ElementHandle> {
        ElementQuery::from_root(&self.ui()).match_descendants().match_accessible_label(label).find_all()
    }
    fn on_screen(&self, label: &str) -> Vec<ElementHandle> {
        self.all(label).into_iter().filter(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            s.width > 0. && s.height > 0. && p.x + s.width > 1. && p.x < W as f32 - 1. && p.y + s.height > 1. && p.y < H as f32 - 1.
        }).collect()
    }
    #[track_caller]
    fn place(&self, label: &str) -> (f32, f32) {
        let p = self.all(label).into_iter().next().expect(label).absolute_position();
        (p.x, p.y)
    }
    #[track_caller]
    fn opacity(&self, label: &str) -> f32 { self.all(label)[0].computed_opacity() }
    fn shows(&self, label: &str) -> bool { !self.on_screen(label).is_empty() }
    #[track_caller]
    fn middle(&self, label: &str) -> (f32, f32) {
        // The last one is the one on top.
        let e = self.on_screen(label).pop().expect(label);
        let (p, s) = (e.absolute_position(), e.size());
        (p.x + s.width / 2., p.y + s.height / 2.)
    }
    fn send(&self, e: WindowEvent) { self.window.dispatch_event(e) }
    fn down(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.send(WindowEvent::PointerMoved { position });
        self.send(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        self.wait(30);
    }
    fn glide(&self, from: (f32, f32), to: (f32, f32)) {
        for i in 1..=10 {
            let i = i as f32 / 10.;
            self.send(WindowEvent::PointerMoved { position: LogicalPosition::new(from.0 + (to.0 - from.0) * i, from.1 + (to.1 - from.1) * i) });
            self.wait(16);
        }
    }
    fn up(&self, x: f32, y: f32) {
        self.send(WindowEvent::PointerReleased { position: LogicalPosition::new(x, y), button: PointerEventButton::Left });
        self.send(WindowEvent::PointerExited);
        self.wait(400);
    }
    fn touch(&self, x: f32, y: f32) { self.down(x, y); self.up(x, y) }
    #[track_caller]
    fn tap(&self, label: &str) { let (x, y) = self.middle(label); self.touch(x, y) }
    /// A touch whose answer is looked at right away: the time stands still
    /// from the moment the finger leaves.
    #[track_caller]
    fn press(&self, label: &str) { let (x, y) = self.middle(label); self.press_at(x, y) }
    fn press_at(&self, x: f32, y: f32) {
        self.down(x, y);
        self.send(WindowEvent::PointerReleased { position: LogicalPosition::new(x, y), button: PointerEventButton::Left });
        self.send(WindowEvent::PointerExited);
    }
    /// Moves Start with a finger until all of a tile is between the bars.
    #[track_caller]
    fn scroll_to(&self, label: &str) {
        for _ in 0..8 {
            let e = self.all(label).into_iter().find(|e| (0. ..W as f32).contains(&e.absolute_position().x)).expect(label);
            let (top, end) = (e.absolute_position().y, e.absolute_position().y + e.size().height);
            if top >= 48. && end <= H as f32 - 48. { return }
            let (from, to) = if top < 48. { (400., 700.) } else { (700., 400.) };
            self.swipe((240., from), (240., to));
            self.wait(400);
        }
        panic!("{label} can't be reached");
    }
    /// From Start, page by page.
    #[track_caller]
    fn settings(&self, pages: &[&str]) {
        self.tap("Start");
        self.scroll_to("Settings");
        self.tap("Settings");
        self.wait(300);
        for page in pages { self.row(page) }
    }
    /// A row of a page, not the button of the same name in the bar.
    #[track_caller]
    fn row(&self, label: &str) {
        let e = self.on_screen(label).into_iter().rfind(|e| e.absolute_position().y < H as f32 - 48.).expect(label);
        let (at, size) = (e.absolute_position(), e.size());
        self.touch(at.x + size.width / 2., at.y + size.height / 2.);
    }
    #[track_caller]
    fn hold(&self, label: &str) { let (x, y) = self.middle(label); self.down(x, y); self.wait(600); self.up(x, y) }
    fn swipe(&self, from: (f32, f32), to: (f32, f32)) { self.down(from.0, from.1); self.glide(from, to); self.up(to.0, to.1) }
    fn keys(&self, text: &str) {
        for c in text.chars() {
            let text: slint::SharedString = c.into();
            self.send(WindowEvent::KeyPressed { text: text.clone() });
            self.send(WindowEvent::KeyReleased { text });
        }
        self.wait(100);
    }
    fn back(&self) { self.keys("\u{1b}"); self.wait(400) }
    #[track_caller]
    fn pin(&self, digits: &str, tick: &str) {
        for d in digits.chars() { self.tap(&d.to_string()) }
        self.press(tick);
    }
    #[track_caller]
    fn unlock(&self, tick: &str) {
        self.touch(240., 700.);
        self.pin("2580", tick);
        self.until("unlocked", || !self.ui().get_locked());
        self.wait(400);
    }
    fn tile(&self, id: &str) -> Option<(f32, f32, f32, f32)> {
        self.ui().get_tiles().iter().find(|t| t.id == id).map(|t| (t.x, t.y, t.w, t.h))
    }
    fn shot(&self, name: &str) {
        let Some(dir) = env::var_os("AZULEJO_SHOTS") else { return };
        self.window.request_redraw();
        self.wait(30);
        let mut out = format!("P6\n{W} {H}\n255\n").into_bytes();
        out.extend(self.pixels.borrow().as_slice().iter().flat_map(|c| [c.r, c.g, c.b]));
        fs::create_dir_all(&dir).unwrap();
        fs::write(Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
    }
}

/// This program is also the system's PIN check and its tools, by its name's
/// arguments. Each notes what it was asked in a file.
fn stand_in(args: &[String]) -> Option<i32> {
    let home = PathBuf::from(env::var_os("AZULEJO_TEST_HOME")?);
    let has = |f: &str| home.join(f).exists();
    let set = |f: &str, on: bool| if on { fs::write(home.join(f), "").unwrap() } else { let _ = fs::remove_file(home.join(f)); };
    let line = args[1..].join(" ");
    if args.get(2).is_some_and(|a| a == "nonull") {
        let mut pin = Vec::new();
        std::io::stdin().read_to_end(&mut pin).unwrap();
        return Some(if pin == b"2580\0" { 0 } else { 1 });
    }
    if args.len() == 1 { return Some(0) } // an app that is opened
    if args.len() == 2 && ["reboot", "poweroff"].contains(&args[1].as_str()) {
        fs::write(home.join("power"), &args[1]).unwrap();
        return Some(0);
    }
    if args.len() == 2 && args[1] == "settings" {
        fs::write(home.join("power-settings"), "ok").unwrap();
        return Some(0);
    }
    // Every program can read what is on a command line.
    let mut log = fs::OpenOptions::new().append(true).create(true).open(home.join("asked")).unwrap();
    writeln!(log, "{line}").unwrap();
    let text = |f: &str| fs::read_to_string(home.join(f)).unwrap_or_default();
    if line.ends_with("TYPE device") {
        println!("wifi\nloopback\ngsm");
    } else if line.contains("WIFI,WWAN radio") {
        println!("{}:disabled", if has("wifi") { "enabled" } else { "disabled" });
    } else if line.contains("radio wifi") {
        set("wifi", line.ends_with("on"));
    } else if line.contains("radio wwan") {
        return Some(1); // refused
    } else if line.contains("radio all off") {
        set("wifi", false);
    } else if line.contains("device wifi list") {
        for (name, signal, security) in [("Casa", 90, "WPA2"), ("Café", 70, ""), ("Novo", 55, "WPA3"), ("Vizinho", 30, "WPA1 WPA2"), ("Escola", 20, "WPA2 802.1X")] {
            println!("{}:{name}:{signal}:{security}", if text("on") == name { "*" } else { " " });
        }
    } else if line.contains("device wifi rescan") {
    } else if line.contains("UUID,TYPE connection show") {
        for f in fs::read_dir(home.join("ways")).unwrap() { println!("{}:802-11-wireless", f.unwrap().file_name().to_string_lossy()) }
    } else if line.contains("802-11-wireless.ssid connection show") {
        println!("{}", text(&format!("ways/{}", args.last()?)).lines().next()?);
    } else if line.contains("connection add") {
        let after = |key: &str| args.iter().position(|a| a == key).map_or("", |i| &args[i + 1]);
        let id = format!("00000000-0000-4000-8000-{:012}", text("asked").lines().count());
        fs::write(home.join("ways").join(&id), format!("{}\n{}", after("ssid"), after("802-11-wireless-security.key-mgmt"))).unwrap();
        println!("Connection '{}' ({id}) successfully added.", after("ssid"));
    } else if line.contains("connection up") {
        let mut secret = String::new();
        std::io::stdin().read_to_string(&mut secret).unwrap();
        let way = text(&format!("ways/{}", args[args.iter().position(|a| a == "uuid")? + 1]));
        let right = match way.split_once('\n')? {
            ("Casa", _) => true, // it is kept
            ("Café", "") => secret.is_empty(),
            ("Novo", "sae") => secret == format!("802-11-wireless-security.psk:{WPA3}\n"),
            ("Vizinho", "wpa-psk") => secret == format!("802-11-wireless-security.psk:{WPA2}\n"),
            _ => false,
        };
        if !right { return Some(4) }
        fs::write(home.join("on"), way.lines().next()?).unwrap();
    } else if line.contains("connection delete") {
        let way = home.join("ways").join(args.last()?);
        if fs::read_to_string(&way).ok()?.lines().next()? == text("on") { fs::remove_file(home.join("on")).unwrap() }
        fs::remove_file(way).unwrap();
    } else if line.contains("show -p Timezone") {
        println!("Timezone={}\nNTP={}", text("zone"), if has("ntp") { "yes" } else { "no" });
    } else if line.contains("list-timezones") {
        println!("America/Sao_Paulo\nAtlantic/Azores\nEurope/Lisbon\nEurope/Madrid");
    } else if line.contains("set-timezone") {
        fs::write(home.join("zone"), args.last()?).unwrap();
    } else if line.contains("set-ntp") {
        set("ntp", line.ends_with("yes"));
    } else if line.contains("--output=size,avail") {
        println!("   1B-blocks        Avail\n115000000000  98000000000");
    } else {
        return Some(2);
    }
    std::io::stdout().flush().unwrap();
    Some(0)
}

/// Stands in for one of the phone's services: says what it is like to those
/// that follow it, and does what `act` makes of a request.
#[derive(Clone)]
struct Service { state: Arc<Mutex<serde_json::Value>>, followers: Arc<Mutex<Vec<std::os::unix::net::UnixStream>>>, asked: Arc<Mutex<Vec<serde_json::Value>>> }
type Act = fn(&mut serde_json::Value, &serde_json::Value) -> Result<serde_json::Value, String>;

impl Service {
    fn start(home: &Path, name: &str, state: serde_json::Value, act: Act) -> Service {
        let dir = home.join(name);
        fs::create_dir_all(&dir).unwrap();
        env::set_var(format!("AZULEJO_{}_DIR", name.to_uppercase()), &dir);
        let listener = std::os::unix::net::UnixListener::bind(dir.join("socket")).unwrap();
        let s = Service { state: Arc::new(Mutex::new(state)), followers: Default::default(), asked: Default::default() };
        let it = s.clone();
        std::thread::spawn(move || for mut client in listener.incoming().flatten() {
            let mut line = String::new();
            BufReader::new(&client).read_line(&mut line).unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            if request["action"] == "subscribe" {
                let _ = writeln!(client, "{}\n{}", serde_json::json!({ "ok": true, "result": { "subscribed": true } }), it.state.lock().unwrap());
                it.followers.lock().unwrap().push(client);
                continue;
            }
            let answer = if request["action"] == "status" { Ok(it.state.lock().unwrap().clone()) } else { act(&mut it.state.lock().unwrap(), &request) };
            let answer = match answer { Ok(r) => serde_json::json!({ "ok": true, "result": r }), Err(e) => serde_json::json!({ "ok": false, "error": e }) };
            if request["action"] != "status" { it.asked.lock().unwrap().push(request) }
            it.tell();
            let _ = writeln!(client, "{answer}");
        });
        s
    }
    fn tell(&self) {
        let line = format!("{}\n", self.state.lock().unwrap());
        self.followers.lock().unwrap().retain_mut(|f| f.write_all(line.as_bytes()).is_ok());
    }
    fn say(&self, state: serde_json::Value) { *self.state.lock().unwrap() = state; self.tell() }
    fn was_asked(&self, what: serde_json::Value) -> bool {
        self.asked.lock().unwrap().iter().any(|r| what.as_object().unwrap().iter().all(|(k, v)| &r[k] == v))
    }
}

/// The phone's own notification service, in a folder of the test's.
fn notifyd(home: &Path) {
    let dir = home.join("notifications");
    env::set_var("AZULEJO_NOTIFICATIONS_DIR", &dir);
    let config = azulejo_notifications::daemon::DaemonConfig { store_path: dir.join("kept.json"), runtime_dir: dir, cap: 200 };
    std::thread::spawn(move || azulejo_notifications::daemon::run(config, Arc::new(azulejo_notifications::hooks::NoopAlertHook)).unwrap());
}
/// Asks it, as a program of the phone would, and waits until Start has heard.
#[track_caller]
fn tells(p: &Phone, request: serde_json::Value) {
    let ask = |r: &serde_json::Value| azulejo::service::ask("notifications", r, 5).unwrap();
    ask(&request);
    p.until("Start shows what the service has", || {
        ask(&serde_json::json!({ "action": "status" }))["notifications"].as_array().unwrap().len() == p.ui().get_notices().row_count()
    });
    p.wait(0);
}
/// Another program than the phone's apps, unless `app_id` is one of them. The same tag takes the same place.
#[track_caller]
fn notify(p: &Phone, tag: &str, app: &str, app_id: &str, title: &str, text: &str) {
    let newest = || p.ui().get_notices().iter().map(|n| n.id).max().unwrap_or(0);
    let before = newest();
    tells(p, serde_json::json!({ "action": "post", "tag": tag, "app_name": app, "app_id": if app_id.is_empty() { "org.example.update" } else { app_id }, "title": title, "body": text }));
    p.until("the new one", || newest() > before);
}

/// The modem's service: a text came while no app was open, and a call that nobody took.
fn texts(p: &Phone, home: &Path) {
    let ui = p.ui();
    let place = home.join("sit/socket");
    let service = std::os::unix::net::UnixListener::bind(&place).unwrap();
    let deleted = Arc::new(Mutex::new(Vec::<String>::new()));
    std::thread::spawn({
        let deleted = deleted.clone();
        move || {
            let mut kept = Vec::new();
            for mut client in service.incoming().flatten() {
                let mut asked = String::new();
                BufReader::new(&client).read_line(&mut asked).unwrap();
                let asked: serde_json::Value = serde_json::from_str(&asked).unwrap();
                let status = serde_json::json!({ "modem": { "present": false }, "sms": { "received": ["t1"] },
                    "calls": [{ "id": "c1", "number": "+351900000008", "direction": "incoming", "state": "terminated", "since": 1_800_000_000 }] });
                let answer = match asked["action"].as_str().unwrap() {
                    "status" => status.clone(),
                    "sms-list" => serde_json::json!([{ "id": "t1", "number": "+351900000009", "text": "Dinner at eight?", "timestamp": "2026-12-25T19:00:00Z" }]),
                    _ => serde_json::json!({}),
                };
                writeln!(client, "{}", serde_json::json!({ "ok": true, "result": answer })).unwrap();
                if asked["action"] == "subscribe" {
                    writeln!(client, "{}", serde_json::json!({ "event": "status", "status": status })).unwrap();
                    kept.push(client);
                } else if asked["action"].as_str().unwrap().contains("delete") {
                    deleted.lock().unwrap().push(asked["id"].as_str().unwrap().into());
                }
                if deleted.lock().unwrap().len() == 2 { return }
            }
        }
    });
    azulejo_shell::show(&ui, "lock");
    p.until("they are counted on the lock", || p.shows("Messages, 1 new") && p.shows("Phone, 1 new"));
    assert!(p.all("Dinner at eight?").is_empty(), "never what it says");
    p.until("the modem lets go of them", || deleted.lock().unwrap().len() == 2);
    fs::remove_file(place).unwrap();
    p.unlock("Unlock");
    assert!(p.shows("Messages, 1 new") && p.shows("Phone, 1 new"), "and on the tiles");
    p.swipe((100., 20.), (110., 300.));
    p.wait(400);
    assert!(p.shows("+351900000009, Dinner at eight?, Messages") && p.shows("+351900000008, Missed call, Phone"));
    p.shot("en-06-texts");
    // Read in the app: it leaves the panel by itself.
    azulejo::Phone::start(false).mark_read(1);
    p.until("read", || ui.get_notices().row_count() == 1);
    p.tap("Clear all");
    p.back();
    // The clearing went to the service too.
    p.until("gone for good", || azulejo::service::ask("notifications", &serde_json::json!({ "action": "status" }), 5).unwrap()["notifications"].as_array().unwrap().is_empty());
    assert!(p.all("Messages, 1 new").is_empty());
}

const WPA2: &str = "uma casa azul";
const WPA3: &str = "novo: 3?";

fn settings() -> serde_json::Value { serde_json::from_str(&fs::read_to_string(azulejo::paths::start_settings()).unwrap()).unwrap() }
fn saved_order() -> Vec<String> { settings()["tiles"].as_array().unwrap().iter().map(|t| t["app"].as_str().unwrap().into()).collect() }

fn main() {
    let args: Vec<_> = env::args().collect();
    if let Some(code) = stand_in(&args) { std::process::exit(code) }
    if args.iter().any(|a| a == "--list") { return println!("shell: test") }

    let home = tempfile::tempdir().unwrap();
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME"] { env::set_var(var, home.path().join(var)) }
    env::set_var("AZULEJO_TEST_HOME", home.path());
    env::set_var("AZULEJO_BLUETOOTH_DIR", home.path().join("bluetooth"));
    env::set_var("AZULEJO_AUDIO_DIR", home.path().join("audio"));
    let me = env::current_exe().unwrap();
    for var in ["AZULEJO_PIN_CHECK", "AZULEJO_NMCLI", "AZULEJO_BUSCTL", "AZULEJO_SYSTEMCTL", "AZULEJO_TIMEDATECTL", "AZULEJO_DF", "AZULEJO_POWER_CMD"] { env::set_var(var, &me) }
    env::set_var("USER", "ana");
    env::set_var("AZULEJO_SYSTEM_APPS", concat!(env!("CARGO_MANIFEST_DIR"), "/../apps"));
    let lamp = home.path().join("backlight/panel");
    fs::create_dir_all(&lamp).unwrap();
    fs::write(lamp.join("max_brightness"), "1000\n").unwrap();
    fs::write(lamp.join("brightness"), "500\n").unwrap();
    env::set_var("AZULEJO_BACKLIGHT", home.path().join("backlight"));
    for dir in ["ways", "sit", "root/usr/lib", "root/proc/sys/kernel", "root/sys/firmware/devicetree/base"] { fs::create_dir_all(home.path().join(dir)).unwrap() }
    for (file, text) in [
        ("wifi", ""), ("on", "Casa"), ("ways/00000000-0000-4000-8000-000000000000", "Casa\nwpa-psk"), ("zone", "Europe/Lisbon"), ("ntp", ""),
        ("root/usr/lib/os-release", "NAME=AzulejoOS\nPRETTY_NAME=\"AzulejoOS 0.2\"\n"), ("root/proc/sys/kernel/osrelease", "6.12.0-azulejo\n"),
        ("root/sys/firmware/devicetree/base/model", "Google Pixel 7 Pro\0"),
    ] { fs::write(home.path().join(file), text).unwrap() }
    env::set_var("AZULEJO_ROOT", home.path().join("root"));
    env::set_var("AZULEJO_SIT", home.path().join("sit"));
    env::set_var("AZULEJO_SYSTEM_DIR", home.path().join("system"));
    #[cfg(unix)]
    let broker = Broker::new(&home.path().join("system"));
    // An app of the user's own, which can be uninstalled.
    let own = azulejo::paths::apps().join("org.example.agua");
    fs::create_dir_all(&own).unwrap();
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/notes/azulejo.json")).unwrap();
    let mut m: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    m["id"] = "org.example.agua".into();
    m["name"] = "Água".into();
    m["permissions"] = serde_json::json!(["internet", "contacts"]);
    m.as_object_mut().unwrap().remove("names");
    fs::write(own.join("azulejo.json"), m.to_string()).unwrap();
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/notes/icon.svg"), own.join("icon.svg")).unwrap();
    let exec = own.join("bin").join(format!("azulejo-notes{}", env::consts::EXE_SUFFIX));
    fs::create_dir_all(exec.parent().unwrap()).unwrap();
    if fs::hard_link(&me, &exec).is_err() { fs::copy(&me, &exec).unwrap(); }
    let power = home.path().join("power_supply/battery");
    fs::create_dir_all(&power).unwrap();
    for (f, t) in [("type", "Battery"), ("capacity", "68"), ("status", "Discharging")] { fs::write(power.join(f), t).unwrap() }
    env::set_var("AZULEJO_POWER", home.path().join("power_supply"));

    azulejo::lang::set("en_US.UTF-8");
    azulejo::Tile::new("azulejo.notes").update(2, "Shopping", "Milk, bread");
    let alarms = Service::start(home.path(), "alarms", serde_json::json!({ "ringing": [] }), |state, asked| {
        let rings = state["ringing"].as_array_mut().unwrap();
        let before = rings.len();
        rings.retain(|a| a["id"] != asked["id"]);
        if rings.len() == before { Err("No ringing alarm with that id".into()) } else { Ok(serde_json::json!({})) }
    });
    notifyd(home.path());
    let p = Phone::new();
    p.boot();
    lock(&p);
    power_menu(&p, home.path());
    rings(&p, &alarms);
    texts(&p, home.path());
    navigation(&p);
    tiles(&p);
    #[cfg(unix)]
    asks(&p, &broker);
    #[cfg(unix)]
    installed(&p, home.path());
    apps(&p);
    motion(&p);
    panel(&p, home.path());
    options(&p, home.path());
    pages(&p, home.path());
    wifi(&p, home.path());
    sound(&p, home.path());
    let service = bluetooth(&p, home.path());
    aeroplane(&p, home.path(), &service);
    mobile(&p, home.path());
    ease(&p);
    banner(&p);
    broken(&p);
    portuguese(&p);
    println!("shell: ok");
}

fn lock(p: &Phone) {
    let ui = p.ui();
    assert!(ui.get_locked(), "starts locked");
    assert!(p.shows("Notes, 2 new"), "says how many wait");
    p.shot("en-01-lock");
    let hidden = |when: &str| for l in ["Phone", "Settings", "All apps", "Start", "Search", "Shopping", "Milk, bread", "Casa", "Notifications and quick settings", "Search apps"] {
        assert!(p.all(l).is_empty(), "{l:?} can be reached under the lock ({when})");
    };
    hidden("clock");
    // Up, as a finger opens it, and with the finger.
    p.down(240., 700.);
    p.glide((240., 700.), (240., 400.));
    let (y, clock) = (p.place("1").1, p.place(&ui.get_date()).1);
    p.shot("motion-0-lock-pulled");
    p.up(240., 400.);
    assert!((y - p.place("1").1 - 224.).abs() < 4. && p.place(&ui.get_date()).1 < clock);
    assert!(ui.get_asking());
    hidden("keypad");
    p.shot("en-02-pin");
    for d in ["1", "2", "3"] { p.tap(d) }
    p.shot("en-03-pin-typed");
    p.tap("Delete digit");
    assert_eq!(ui.get_pin(), "12", "one digit goes");
    p.hold("Delete digit");
    assert_eq!(ui.get_pin(), "", "all go");
    p.tap("emergency call");
    assert!(ui.get_emergency());
    hidden("emergency");
    p.shot("en-04-emergency");
    p.back();
    assert!(!ui.get_emergency() && ui.get_asking());
    p.back();
    assert!(!ui.get_asking() && ui.get_locked(), "back to the clock, still locked");
    for _ in 0..3 { p.back() }
    assert!(ui.get_locked());
    p.touch(240., 700.);
    for i in 1..=5 {
        p.pin("1234", "Unlock");
        p.until("the wrong PIN is refused", || !ui.get_checking());
        assert!(ui.get_locked() && ui.get_wrong() && ui.get_pin().is_empty());
        if i == 1 {
            // It shakes and comes to rest.
            let at = |ms| { p.wait(ms); p.place("That's not the PIN").0 };
            let xs = [at(30), at(40), at(40), at(400)];
            assert!(xs[..3].iter().any(|x| (x - xs[3]).abs() > 2.) && xs[3] == 16., "{xs:?}");
            p.shot("en-05-wrong");
        }
    }
    assert!((25..=30).contains(&ui.get_seconds()), "five wrong ones make it wait");
    p.shot("en-06-wait");
    p.pin("2580", "Unlock");
    assert!(ui.get_locked() && ui.get_pin().is_empty(), "no try before the time");
    ui.set_seconds(1);
    p.wait(1200);
    // The places that system/test touches, on 480x1040.
    for y in [600., 688., 776., 864.] { p.touch(240., y) }
    assert_eq!(ui.get_pin(), "2580", "the keys are where system/test touches");
    // The lock goes up and the tiles come, one after the other.
    let y = p.place("Unlock").1;
    p.press_at(392., 864.);
    p.until("unlocked", || !ui.get_locked());
    p.wait(80);
    let half = p.place("Unlock").1;
    assert!(half < y - 100. && half > y - 1040., "{y} {half}");
    let (first, last) = (p.opacity("Phone"), p.opacity("Settings"));
    assert!(first > last && last < 1. && p.place("Phone").0 != 320., "{first} {last}");
    p.shot("motion-1-unlock");
    p.wait(500);
    assert!(p.all("Unlock").is_empty() && p.all("Unlock the phone").is_empty(), "nothing is left of the lock");
    assert_eq!((p.opacity("Phone"), p.opacity("Settings"), p.place("Phone").0), (1., 1., 320.));
    assert!(p.shows("Battery 68%"));
}

fn power_menu(p: &Phone, home: &Path) {
    let ui = p.ui();
    let open = || {
        azulejo_shell::show(&ui, "power-menu");
        assert!(ui.get_power_menu(), "the shell accepts the power menu request");
        p.wait(400);
        assert!(p.shows("Restart and turn off"), "the power menu is on-screen");
    };
    azulejo_shell::show(&ui, "lock");
    p.wait(400);
    open();
    p.tap("turn off");
    assert!(ui.get_locked() && ui.get_asking());
    assert!(!home.join("power").exists());
    p.back();
    assert!(ui.get_power_after_unlock().is_empty(), "Back clears the pending action");

    open();
    p.tap("restart");
    assert_eq!(ui.get_power_after_unlock(), "reboot");
    p.pin("2580", "Unlock");
    p.until("unlocked for confirmation", || !ui.get_locked());
    p.until("the owner's confirmation opens", || ui.get_question() == "reboot");
    p.wait(400);
    assert!(p.shows("Restart the phone?"));
    assert!(!home.join("power").exists(), "unlocking never starts the power action");
    p.tap("cancel");
    open();
    p.tap("turn off");
    assert_eq!(ui.get_question(), "poweroff");
    p.back();
    assert!(ui.get_question().is_empty() && !home.join("power").exists());
}

/// Over the lock and over Start: put off, stopped, one after the other.
fn rings(p: &Phone, alarms: &Service) {
    let ui = p.ui();
    let alarm = |id: &str, owner: &str, label: &str| serde_json::json!({ "id": id, "owner": owner, "label": label, "trigger_epoch_s": 1_800_000_000, "snooze_s": 600 });
    let locked = ui.get_locked();
    azulejo_shell::show(&ui, "lock");
    p.wait(300);
    alarms.say(serde_json::json!({ "ringing": [alarm("azulejo.clock/1", "azulejo.clock", "Wake up"), alarm("azulejo.calendar/e@", "azulejo.calendar", "09:30 · Dentist")] }));
    p.until("the alarm over the lock", || p.shows("Wake up"));
    p.shot("en-05-alarm");
    p.back();
    assert!(p.shows("Wake up") && ui.get_locked(), "Back doesn't end it");
    p.tap("snooze for 10 min");
    p.until("snoozed", || alarms.was_asked(serde_json::json!({ "action": "snooze", "id": "azulejo.clock/1", "snooze_s": 600 })));
    assert!(p.shows("Reminder") && p.all("09:30 · Dentist").is_empty(), "what it is about is for after the PIN");
    p.tap("dismiss");
    p.until("dismissed", || alarms.was_asked(serde_json::json!({ "action": "dismiss", "id": "azulejo.calendar/e@" })));
    p.until("quiet", || p.all("dismiss").is_empty());
    assert!(ui.get_locked(), "an alarm opens nothing");

    p.unlock("Unlock");
    alarms.say(serde_json::json!({ "ringing": [alarm("azulejo.calendar/e@", "azulejo.calendar", "09:30 · Dentist")] }));
    p.until("the reminder over Start", || p.shows("09:30 · Dentist"));
    // Stopped somewhere else.
    alarms.say(serde_json::json!({ "ringing": [] }));
    p.until("gone", || p.all("dismiss").is_empty());
    assert!(p.shows("Start"));
    if locked {
        azulejo_shell::show(&ui, "lock");
        p.wait(300);
    }
}

fn navigation(p: &Phone) {
    let ui = p.ui();
    for app in ["Phone", "Messages", "Notes, 2 new"] { assert!(p.shows(app), "{app} has a tile") }
    p.shot("en-10-start");
    p.tap("All apps");
    assert_eq!(ui.get_page(), 1);
    p.wait(300);
    p.back();
    assert_eq!(ui.get_page(), 0);
    p.swipe((400., 700.), (100., 700.));
    assert_eq!(ui.get_page(), 1, "a swipe turns the page");
    p.swipe((100., 700.), (400., 700.));
    assert_eq!(ui.get_page(), 0);
    p.tap("Search");
    p.keys("no");
    assert_eq!((ui.get_page(), ui.get_search().as_str()), (1, "no"), "Search is ready to type");
    p.back();
    assert_eq!((ui.get_page(), ui.get_search().as_str()), (1, ""), "first the search goes");
    p.back();
    assert_eq!(ui.get_page(), 0);
    p.hold("Start");
    assert!(ui.get_reach());
    p.shot("en-11-reach");
    p.touch(240., 120.);
    assert!(!ui.get_reach(), "tapping the dark top space exits reachability");
    p.hold("Start");
    assert!(ui.get_reach());
    p.back();
    assert!(!ui.get_reach());
    // Hold Back opens the horizontal App Switcher.
    p.hold("Back");
    assert!(ui.get_switcher_open() && p.shows("Open apps") && p.shows("No open apps"));
    p.back();
    assert!(!ui.get_switcher_open());
    p.tap("Settings");
    assert_eq!((ui.get_page(), ui.get_place().as_str()), (2, ""));
    p.wait(300);
    p.tap("Update & security");
    p.tap("Restart and turn off");
    p.tap("restart");
    assert_eq!(ui.get_question(), "reboot");
    p.back();
    assert_eq!((ui.get_question().as_str(), ui.get_place().as_str()), ("", "power"));
    // One level at a time.
    for place in ["update", ""] {
        p.tap("Back");
        assert_eq!((ui.get_page(), ui.get_place().as_str()), (2, place));
    }
    p.tap("Back");
    assert_eq!(ui.get_page(), 0);
    for _ in 0..3 { p.back() }
    assert!(!ui.get_locked() && ui.get_page() == 0, "Start is the end of the way back");
}

fn tiles(p: &Phone) {
    let ui = p.ui();
    assert_eq!(p.tile("live:clock"), Some((12., 12., 302., 148.)));
    assert_eq!(p.tile("azulejo.phone"), Some((320., 12., 148., 148.)));
    p.hold("Phone");
    assert!(ui.get_editing() && ui.get_chosen().id == "azulejo.phone");
    p.shot("en-12-edit");
    p.tap("Change the size of Phone");
    assert_eq!(p.tile("azulejo.phone").unwrap().2, 302., "medium, then wide");
    p.tap("Change the size of Phone");
    assert_eq!(p.tile("azulejo.phone").unwrap().2, 71., "then small");
    p.tap("Change the size of Phone");
    assert_eq!(p.tile("azulejo.phone").unwrap().2, 148.);
    // The phone's tile goes to where the clock is.
    let from = p.middle("Phone");
    p.down(from.0, from.1);
    p.glide(from, (86., 134.));
    p.shot("en-13-drag");
    p.up(86., 134.);
    assert_eq!(saved_order()[..2], ["azulejo.phone", "live:clock"], "moved and saved");
    assert_eq!(p.tile("azulejo.phone").unwrap().0, 12.);
    p.tap("Unpin Phone");
    assert!(p.tile("azulejo.phone").is_none() && !saved_order().contains(&"azulejo.phone".into()));
    p.shot("en-14-unpinned");
    p.tap("undo");
    assert_eq!(saved_order()[0], "azulejo.phone", "undone");
    p.back();
    assert!(!ui.get_editing());
    p.boot(); // the choice outlives a restart
    p.unlock("Unlock");
    assert_eq!(p.tile("azulejo.phone").unwrap().0, 12.);
    // The news turn up on the medium tile, after 6 to 10 s.
    let turned = || p.ui().get_tiles().iter().any(|t| t.back);
    let was = turned();
    let mut waited = 0;
    while turned() == was { p.wait(100); waited += 100; assert!(waited < 11000, "the tile turns") }
    p.wait(200);
    p.shot("motion-2-flip");
    if was { while !turned() { p.wait(100) } }
    p.wait(700);
    p.shot("en-15-live");
}

/// Stands in for the permission service: hears the shell, and asks through it.
#[cfg(unix)]
#[derive(Clone, Default)]
struct Broker { heard: Arc<Mutex<Vec<serde_json::Value>>>, asking: Arc<Mutex<Vec<std::os::unix::net::UnixStream>>> }

#[cfg(unix)]
impl Broker {
    fn new(dir: &Path) -> Broker {
        fs::create_dir_all(dir).unwrap();
        let (b, socket) = (Broker::default(), std::os::unix::net::UnixListener::bind(dir.join("owner")).unwrap());
        let me = b.clone();
        std::thread::spawn(move || for s in socket.incoming() {
            let mut s = s.unwrap();
            let mut line = String::new();
            BufReader::new(&s).read_line(&mut line).unwrap();
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            if request["action"] == "questions" { me.asking.lock().unwrap().push(s); continue }
            me.heard.lock().unwrap().push(request);
            let _ = s.write_all(b"{\"ok\":true}\n");
        });
        b
    }
    fn ask(&self, questions: serde_json::Value) {
        for s in self.asking.lock().unwrap().iter_mut() { let _ = writeln!(s, "{}", serde_json::json!({ "questions": questions })); }
    }
    fn heard(&self, request: &serde_json::Value) -> bool { self.heard.lock().unwrap().contains(request) }
}

/// An installed app wants something: Start asks, and Settings takes it back.
#[cfg(unix)]
fn asks(p: &Phone, broker: &Broker) {
    use serde_json::json;
    let ui = p.ui();
    p.until("Start listens", || !broker.asking.lock().unwrap().is_empty());
    let says = "Água wants to read your contacts: names and numbers.\norg.example.agua";
    let ask = |id: u32| {
        broker.ask(json!([{ "id": id, "app": "org.example.agua", "permission": "contacts" }]));
        p.until("the question", || ui.get_permission().id == id as i32);
        p.wait(400);
        assert!(p.shows(says));
    };
    ask(1);
    p.shot("en-15-question");
    p.back();
    assert_eq!(ui.get_permission().id, 1, "a touch that came too soon is no answer");
    p.wait(400);
    p.tap("allow");
    p.until("allowed", || broker.heard(&json!({ "action": "answer", "id": 1, "allow": true })));
    assert!(!p.shows(says));
    broker.ask(json!([]));
    ask(2);
    p.wait(400);
    p.back();
    p.until("back is a no", || broker.heard(&json!({ "action": "answer", "id": 2, "allow": false })));
    broker.ask(json!([]));
    p.wait(100);

    p.settings(&["Privacy & security", "App permissions"]);
    let mut limited: Vec<_> = ui
        .global::<Device>()
        .get_limited()
        .iter()
        .map(|app| (app.id.to_string(), app.about.to_string()))
        .collect();
    limited.sort_unstable();
    assert_eq!(
        limited,
        [
            ("azulejo.browser".to_owned(), "Internet".to_owned()),
            ("org.example.agua".to_owned(), "Internet".to_owned()),
        ],
        "only sandboxed apps"
    );
    p.row("Água");
    p.until("its page", || p.shows("org.example.agua"));
    p.shot("en-16-permissions");
    p.row("Internet");
    p.until("taken back", || broker.heard(&json!({ "action": "set", "app": "org.example.agua", "permission": "internet", "allow": false })));
    p.tap("Start");
    p.wait(400);
}

/// What an installed app says through the permission service, which gives no
/// more than this. A tap opens the app, and only closed in.
#[cfg(unix)]
fn installed(p: &Phone, home: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let ui = p.ui();
    let (bin, started) = (home.join("bin"), home.join("started"));
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join("azulejo-sandbox"), format!("#!/bin/sh\necho \"$@\" > '{}'\n", started.display())).unwrap();
    fs::set_permissions(bin.join("azulejo-sandbox"), fs::Permissions::from_mode(0o755)).unwrap();
    env::set_var("PATH", env::join_paths(std::iter::once(bin).chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap());
    let before = ui.get_notices().row_count();
    tells(p, serde_json::json!({ "action": "post", "app_id": "org.example.agua", "title": "Time to drink", "body": "A glass" }));
    let n = ui.get_notices().iter().find(|n| n.title == "Time to drink").unwrap();
    assert_eq!((n.app.as_str(), n.text.as_str()), ("Água", "A glass"));
    ui.invoke_open_notice(n.id);
    p.until("it starts in its sandbox", || fs::read_to_string(&started).is_ok_and(|s| s.trim() == "org.example.agua"));
    p.until("it was read", || ui.get_notices().row_count() == before);
    azulejo_shell::show(&ui, "home");
    p.wait(6000);
}

fn apps(p: &Phone) {
    let ui = p.ui();
    p.tap("All apps");
    p.wait(300);
    let names: Vec<String> = ui.get_rows().iter().filter(|r| !r.id.is_empty()).map(|r| r.name.to_string()).collect();
    assert_eq!(names.first().map(String::as_str), Some("Água"), "{names:?}");
    // The clock tile isn't an app; the app of the same name is there once.
    assert!(names.contains(&"Settings".into()) && names.iter().filter(|n| *n == "Clock").count() == 1, "{names:?}");
    p.shot("en-20-apps");
    p.tap("Letters, a");
    assert!(ui.get_letters_open());
    p.shot("en-21-letters");
    p.tap("Jump to z"); // no app has it
    assert!(ui.get_letters_open());
    p.tap("Jump to n");
    assert!(!ui.get_letters_open());
    p.tap("Search");
    p.keys("agu");
    assert!(p.shows("Água") && !p.on_screen("Notes").iter().any(|e| e.absolute_position().x >= 0.), "accents don't matter");
    p.shot("en-22-search");
    p.keys("x");
    assert_eq!(ui.get_rows().row_count(), 0);
    p.back();
    p.hold("Água");
    assert_eq!(ui.get_menu_app(), "org.example.agua");
    p.shot("en-23-menu");
    p.tap("unpin from start");
    assert!(!saved_order().contains(&"org.example.agua".into()));
    p.hold("Água");
    p.tap("pin to start");
    assert_eq!(saved_order().last().unwrap(), "org.example.agua");
    p.hold("Contacts");
    assert_eq!(ui.get_menu_app(), "azulejo.contacts");
    assert!(!p.shows("uninstall"), "the system's stay");
    p.back();
    p.hold("Água");
    p.tap("uninstall");
    p.shot("en-24-uninstall");
    p.tap("cancel");
    assert!(p.shows("Água"));
    p.hold("Água");
    p.tap("uninstall");
    p.tap("uninstall");
    assert!(!p.shows("Água") && !azulejo::paths::apps().join("org.example.agua").exists());
    p.tap("Start");
    assert_eq!(ui.get_page(), 0);
}

/// Each at its start, half way and at its end.
fn motion(p: &Phone) {
    let ui = p.ui();
    p.until("the tools have answered", || ui.get_has_light());
    // The pages follow the finger, one to one, then settle.
    let x = || p.place("All apps").0;
    let start = x();
    p.down(400., 700.);
    p.glide((400., 700.), (250., 700.));
    let held = x();
    assert!((start - held - 150.).abs() < 2., "{start} {held}");
    p.shot("motion-3-pages");
    p.send(WindowEvent::PointerReleased { position: LogicalPosition::new(250., 700.), button: PointerEventButton::Left });
    p.wait(40);
    assert!(x() < held && x() > start - 480., "it goes on from there: {held} {}", x());
    p.wait(400);
    assert_eq!((ui.get_page(), p.all("All apps").len()), (1, 0));
    p.back();
    assert_eq!(x(), start);
    // The panel too, from above.
    p.down(100., 20.);
    p.glide((100., 20.), (100., 320.));
    p.shot("motion-4-panel");
    let y = p.place("Close").1;
    p.up(100., 320.);
    let open = p.place("Close").1;
    assert!(ui.get_panel() && open > y + 500.);
    p.send(WindowEvent::KeyPressed { text: "\u{1b}".into() });
    p.wait(40);
    assert!(!ui.get_panel() && p.place("Close").1 < open);
    p.touch(394., 700.); // counts while it leaves
    assert!(p.all("Brightness").is_empty());
    // A question comes from below and goes back.
    p.settings(&["Update & security", "Restart and turn off"]);
    p.press("turn off");
    p.wait(64);
    let y = p.place("Turn off the phone?").1;
    p.wait(300);
    let end = p.place("Turn off the phone?").1;
    assert!(y > end + 20. && end > 700. && end < 992., "{y} {end}");
    p.back();
    assert!(p.all("cancel").is_empty());
    p.tap("Start");
    p.wait(300);
    // A tile gives way under the finger.
    let (tx, ty) = p.middle("Messages");
    p.down(tx, ty);
    p.wait(100);
    p.shot("motion-5-press");
    // An app: the page turns away at once, and is back when the app isn't there.
    p.up(tx, ty);
    p.wait(200);
    ui.invoke_leave();
    p.wait(56);
    let half = p.opacity("Phone");
    assert!(half > 0. && half < 1., "{half}");
    p.shot("motion-6-leave");
    p.wait(200);
    assert_eq!(p.opacity("Phone"), 0.);
    azulejo_shell::show(&ui, "home");
    p.wait(60);
    assert!(p.opacity("Phone") > 0. && p.opacity("Phone") < 1.);
    p.shot("motion-7-return");
    p.wait(500);
    assert_eq!((p.opacity("Phone"), x()), (1., start));
    // By the window: the app took the keyboard, then gave it back.
    p.send(WindowEvent::WindowActiveChanged(true));
    ui.invoke_leave();
    p.send(WindowEvent::WindowActiveChanged(false));
    p.wait(5000);
    assert!(ui.get_away() && p.opacity("Phone") == 0., "it waits under the app");
    p.send(WindowEvent::WindowActiveChanged(true));
    p.wait(500);
    assert!(!ui.get_away() && p.opacity("Phone") == 1.);
    ui.invoke_leave();
    p.wait(3600);
    assert!(!ui.get_away() && p.opacity("Phone") == 1., "an app that never came");
    // Less motion: it fades where it is.
    ui.global::<Theme>().set_reduced_motion(true);
    ui.invoke_leave();
    p.wait(48);
    assert!(x() == start && p.opacity("Phone") < 1. && p.opacity("Phone") > 0.);
    ui.invoke_arrive();
    p.wait(200);
    assert_eq!(p.opacity("Phone"), 1.);
    ui.global::<Theme>().set_reduced_motion(false);
}

fn panel(p: &Phone, home: &Path) {
    let ui = p.ui();
    p.swipe((100., 20.), (110., 300.));
    assert!(ui.get_panel(), "a swipe down opens it");
    p.wait(400);
    assert!(p.shows("Casa") && p.shows("Mobile data") && p.shows("All settings") && p.shows("Brightness"));
    assert!(!p.shows("Bluetooth"), "what the phone lacks isn't there");
    assert!(!p.shows("Phone"), "nothing under the panel can be touched");
    notify(p, "", "Notes", "azulejo.notes", "Shopping", "Milk, bread and a very long line that has to go on to the next one, and then some more of it to be cut");
    notify(p, "", "Update", "", "The system is up to date", "");
    p.wait(200);
    assert_eq!(ui.get_notices().row_count(), 2);
    p.wait(5200);
    p.shot("en-30-panel");
    let y = p.middle("The system is up to date, , Update").1;
    p.swipe((100., y), (400., y));
    assert_eq!(ui.get_notices().row_count(), 1, "a swipe puts it away");
    p.tap("Casa");
    p.until("Wi-Fi off", || !home.join("wifi").exists() && p.shows("Wi-Fi") && ui.get_status().wifi == 0);
    p.tap("Wi-Fi");
    p.until("Wi-Fi on", || home.join("wifi").exists() && ui.get_status().wifi == 4);
    p.tap("Mobile data");
    p.until("a refusal is told", || p.shows("The phone didn't accept that change"));
    assert!(!ui.get_switches().iter().any(|s| s.id == "data" && s.on), "and the switch says the truth");
    let y = p.middle("Brightness").1;
    p.touch(456., y);
    p.until("brighter", || fs::read_to_string(home.join("backlight/panel/brightness")).unwrap().trim() == "1000");
    p.touch(56., y);
    p.until("dimmer, never dark", || fs::read_to_string(home.join("backlight/panel/brightness")).unwrap().trim() == "5");
    assert!(!p.shows("Quiet hours"));
    p.tap("Expand");
    assert!(p.shows("Dark") && p.shows("Quiet hours") && p.shows("Battery saver") && p.shows("Brightness level") && p.shows("Rotation lock") && p.shows("Flashlight") && p.shows("Location") && p.shows("Hotspot"));
    p.shot("en-30-panel-expanded");
    p.tap("Quiet hours");
    assert!(ui.global::<Device>().get_quiet_hours() && settings()["quietHours"] == true);
    let quiet = |on: bool| p.until("the service knows of the quiet hours", || azulejo::service::ask("notifications", &serde_json::json!({ "action": "status" }), 5).unwrap()["quiet_hours"] == on);
    quiet(true);
    p.tap("Quiet hours");
    quiet(false);
    assert!(!ui.global::<Device>().get_quiet_hours());
    p.tap("Battery saver");
    assert!(ui.global::<Device>().get_battery_saver() && settings()["batterySaver"] == true);
    p.tap("Battery saver");
    assert!(!ui.global::<Device>().get_battery_saver());
    p.tap("Dark");
    assert!(ui.global::<Theme>().get_light() && settings()["light"] == true);
    p.wait(5200);
    p.shot("en-31-panel-light");
    // Per-item dismiss button works too.
    notify(p, "secret", "Update", "", "A secret", "to keep");
    p.wait(200);
    assert_eq!(ui.get_notices().row_count(), 2);
    p.tap("Dismiss");
    assert_eq!(ui.get_notices().row_count(), 1, "dismiss button removes one item");
    // What waits shows on the lock as a number only by default.
    notify(p, "secret", "Update", "", "A secret", "to keep");
    azulejo_shell::show(&ui, "lock");
    p.wait(400);
    assert!(p.shows("Update, 1 new") && p.all("A secret").is_empty());
    p.shot("en-32-lock-waiting");
    p.unlock("Unlock");
    // Opt-in lock screen preview shows the detailed status line on the lock screen.
    p.settings(&["Personalisation", "Lock screen"]);
    p.tap("Show notification text on the lock screen");
    assert!(ui.global::<Device>().get_show_lock_preview() && settings()["showLockPreview"] == true);
    azulejo_shell::show(&ui, "lock");
    p.wait(400);
    assert!(p.shows("Update: A secret"), "detailed status shows when preview is enabled");
    p.unlock("Unlock");
    p.settings(&["Personalisation", "Lock screen"]);
    p.tap("Show notification text on the lock screen");
    assert!(!ui.global::<Device>().get_show_lock_preview());
    // Glance screen setting + live OLED preview.
    p.tap("Peek");
    assert_eq!((ui.global::<Device>().get_glance_mode(), settings()["glanceMode"].as_u64()), (1, Some(1)));
    p.tap("preview glance");
    assert!(ui.get_locked() && ui.get_glance());
    p.tap("Wake from Glance screen");
    assert!(ui.get_locked() && !ui.get_glance());
    p.unlock("Unlock");
    // Tile transparency slider under Personalisation -> Start.
    p.settings(&["Personalisation"]);
    p.row("Start");
    assert!(p.shows("Tile transparency") && p.shows("Show more tiles"));
    p.tap("Start");
    p.shot("en-33-start-light");
    p.swipe((100., 20.), (110., 300.));
    p.wait(300);
    p.tap("Clear all");
    assert!(ui.get_notices().row_count() == 0 && p.shows("Nothing new"));
    // Held, a switch opens its page; Back returns from there at once.
    p.hold("Casa");
    p.wait(300);
    assert_eq!((ui.get_panel(), ui.get_page(), ui.get_place().as_str()), (false, 2, "wifi"));
    p.back();
    assert_eq!(ui.get_page(), 0);
    p.swipe((100., 20.), (110., 300.));
    p.wait(300);
    p.tap("All settings");
    assert_eq!((ui.get_panel(), ui.get_page(), ui.get_place().as_str()), (false, 2, ""));
    p.back();
    // By app, the one with the newest first.
    for (app, title) in [("Update", "4"), ("Notes", "5"), ("Update", "6")] { notify(p, "", app, if app == "Notes" { "azulejo.notes" } else { "" }, title, "") }
    let order: Vec<_> = ui.get_notices().iter().map(|n| (n.title.to_string(), n.first)).collect();
    assert_eq!(order, [("6".into(), true), ("4".into(), false), ("5".into(), true)]);
    // They are the service's: a restart of Start loses none.
    p.boot();
    let ui = p.ui();
    p.unlock("Unlock");
    p.until("still there", || ui.get_notices().row_count() == 3);
    assert!(ui.get_banner().id == 0, "and none is told as new");
    ui.invoke_clear_notices();
    p.wait(300);
}

fn options(p: &Phone, home: &Path) {
    let ui = p.ui();
    p.settings(&[]);
    p.shot("en-40-settings-light");
    p.tap("Personalisation");
    p.tap("Background");
    p.tap("Dark");
    assert!(!ui.global::<Theme>().get_light() && settings()["light"] == false);
    p.back();
    p.tap("Colours");
    p.tap("Cereja");
    let red = ui.global::<Theme>().get_accents().row_data(7).unwrap();
    assert_eq!(ui.global::<Theme>().get_accent(), red);
    assert_eq!(azulejo::accent(), red, "the apps get it too");
    p.shot("en-41-colours");
    p.back();
    p.row("Start");
    p.tap("Larger tiles");
    p.tap("Clock");
    assert!(p.tile("live:clock").is_none());
    p.tap("Clock");
    assert!(p.tile("live:clock").is_some());
    p.tap("Start");
    assert_eq!(p.tile("azulejo.phone").unwrap().2, 224.);
    p.shot("en-42-larger");
    p.settings(&["Personalisation"]);
    p.row("Start");
    p.tap("Larger tiles");
    p.settings(&["Ease of access", "Less motion"]);
    p.row("Less motion");
    assert!(ui.global::<Theme>().get_reduced_motion() && settings()["reducedMotion"] == true);
    p.row("Less motion");
    assert!(!ui.global::<Theme>().get_reduced_motion());
    p.settings(&["Update & security", "Restart and turn off"]);
    p.tap("turn off");
    p.shot("en-43-turn-off");
    p.tap("cancel");
    assert!(!home.join("power").exists(), "it asks first");
    p.tap("restart");
    // The button of the question, not the one behind it.
    p.tap("restart");
    p.until("the confirmed restart is sent", || {
        fs::read_to_string(home.join("power")).is_ok_and(|word| word == "reboot")
    });
    // What was typed is found among the pages, by name or by what is in them.
    p.settings(&[]);
    p.tap("Find a setting");
    p.keys("bright");
    assert!(p.shows("Display") && !p.shows("System") && !p.shows("Battery"));
    p.shot("en-44-find");
    p.tap("Display");
    assert_eq!(ui.get_place(), "display");
    p.back();
    assert!(p.shows("Display") && !p.shows("System"), "Back returns to what was found");
    p.back();
    assert_eq!(ui.get_page(), 0);
    p.settings(&[]);
    assert!(p.shows("System"), "a new visit starts over");
}

/// Every page opens, says what the phone knows, and Back goes up from it.
fn pages(p: &Phone, home: &Path) {
    let ui = p.ui();
    p.settings(&[]);
    p.shot("en-50-settings");
    let all: [(&str, &[(&str, &str)]); 8] = [
        ("System", &[("Display", "Brightness"), ("Notifications", "Show new ones over Start"), ("Battery", "68%"), ("Storage", "17.0 GB used of 115.0 GB"), ("About", "Model, Google Pixel 7 Pro")]),
        ("Devices", &[("Bluetooth", "Bluetooth isn't working on this phone yet.")]),
        ("Network & wireless", &[("Wi-Fi", "Café"), ("Mobile & SIM", "The mobile network isn't working on this phone yet."), ("Aeroplane mode", "Aeroplane mode")]),
        ("Personalisation", &[("Start", "Larger tiles"), ("Colours", "Azul"), ("Background", "Light"), ("Lock screen", "Show how many wait on the lock screen")]),
        ("Time & language", &[("Date & time", "Time zone"), ("Language", "Português")]),
        ("Ease of access", &[("Text size", "100%"), ("High contrast", "High contrast"), ("Less motion", "Less motion")]),
        ("Update & security", &[("Phone update", "Version, AzulejoOS 0.2"), ("Restart and turn off", "restart")]),
        ("Privacy & security", &[("Lock PIN", "Hide pressed PIN keys"), ("App permissions", "Review or change permissions for the apps listed here.")]),
    ];
    for (i, (category, inside)) in all.iter().enumerate() {
        p.row(category);
        p.shot(&format!("en-51-{i}"));
        for (j, (page, says)) in inside.iter().enumerate() {
            p.row(page);
            p.until(&format!("{page} says {says}"), || p.shows(says));
            p.shot(&format!("en-51-{i}-{j}"));
            p.back();
        }
        p.back();
        assert_eq!((ui.get_page(), ui.get_place().as_str()), (2, ""), "{category}");
    }

    p.settings(&["System", "Display"]);
    p.touch(236., p.middle("Brightness").1);
    p.touch(236., p.on_screen("Brightness").last().map(|e| e.absolute_position().y + e.size().height / 2.).unwrap());
    p.until("half as bright", || fs::read_to_string(home.join("backlight/panel/brightness")).unwrap().trim() == "222");
    assert_eq!(ui.global::<Device>().get_screen_off(), 60);
    p.tap("2 minutes");
    assert_eq!((ui.global::<Device>().get_screen_off(), settings()["screenOff"].as_u64()), (120, Some(120)));
    assert!(home.join("power-settings").exists(), "azulejo-power was told");

    p.settings(&["Time & language", "Date & time"]);
    p.tap("Set the time automatically");
    p.until("the time isn't set by itself", || !home.join("ntp").exists() && !ui.global::<Device>().get_auto_time());
    p.tap("Time zone");
    p.until("the zones", || p.shows("Europe/Madrid"));
    p.tap("Find a city");
    p.keys("sao p");
    assert!(p.shows("America/Sao_Paulo") && !p.shows("Europe/Madrid"));
    p.shot("en-52-zones");
    p.tap("America/Sao_Paulo");
    p.until("another zone", || fs::read_to_string(home.join("zone")).unwrap() == "America/Sao_Paulo" && ui.global::<Device>().get_zone() == "America/Sao_Paulo");
    assert_eq!(ui.get_place(), "clock", "chosen, and back");

    // Without a modem, a radio or a clock the pages say so, and offer nothing.
    p.settings(&["Network & wireless", "Mobile & SIM"]);
    assert!(p.shows("Mobile data") && !p.shows("SIM, Ready"));
    p.tap("eSIM");
    assert!(p.shows("eSIM profiles can't be added or changed here yet."));
    p.shot("en-53-esim");
}

fn wifi(p: &Phone, home: &Path) {
    let ui = p.ui();
    let on = || fs::read_to_string(home.join("on")).unwrap_or_default();
    let ways = || fs::read_dir(home.join("ways")).unwrap().count();
    let joined = |name: &str| ui.global::<Device>().get_nets().iter().any(|n| n.on && n.name == name);
    p.settings(&["Network & wireless", "Wi-Fi"]);
    // The one in use first, then by strength.
    let names: Vec<_> = ui.global::<Device>().get_nets().iter().map(|n| n.name.to_string()).collect();
    assert_eq!(names, ["Casa", "Café", "Novo", "Vizinho", "Escola"]);

    p.tap("Vizinho");
    p.tap("join");
    assert!(!ui.global::<Device>().get_joining(), "not without a password");
    p.tap("Password");
    p.keys("curta");
    p.tap("join");
    assert!(ui.global::<Device>().get_refused() && ways() == 1, "too short to be tried");
    p.keys(" mas errada");
    assert!(!ui.global::<Device>().get_refused());
    p.shot("en-60-password");
    assert!(p.on_screen("Password").iter().all(|e| e.accessible_value().is_none_or(|v| v.is_empty())), "no reader says it");
    p.tap("join");
    p.until("a wrong password is told", || ui.global::<Device>().get_refused());
    assert!(!ui.global::<Device>().get_joining() && ways() == 1 && on() == "Casa", "and nothing of it is kept");
    p.shot("en-61-refused");
    p.tap("Show the password");
    p.shot("en-62-shown");
    for _ in 0.."curta mas errada".len() { p.keys("\u{8}") }
    p.keys(WPA2);
    p.tap("join");
    p.until("joined", || joined("Vizinho"));
    p.wait(300);
    assert!(p.shows("Connected") && !p.shows("join") && !p.shows("Password"));
    p.shot("en-63-joined");

    // WPA3 alone, then one without a password.
    p.back();
    p.tap("Novo");
    p.tap("Password");
    p.keys(WPA3);
    p.tap("join");
    p.until("joined with WPA3", || joined("Novo"));
    p.back();
    p.tap("Café");
    assert!(!p.shows("Password"));
    p.tap("join");
    p.until("joined an open one", || joined("Café"));
    p.back();
    p.wait(300);
    p.tap("Casa");
    assert!(!p.shows("Password"), "its password is kept");
    p.tap("join");
    p.until("joined again", || joined("Casa"));
    p.back();
    p.tap("Escola");
    assert!(!p.shows("join") && !p.shows("Password"));
    p.back();

    p.tap("Vizinho");
    p.tap("forget");
    p.until("forgotten", || ways() == 3 && !ui.global::<Device>().get_nets().iter().any(|n| n.saved && n.name == "Vizinho"));
    assert_eq!(ui.get_place(), "wifi");
    p.tap("Wi-Fi");
    p.until("Wi-Fi off", || !home.join("wifi").exists() && ui.global::<Device>().get_nets().row_count() == 0);
    p.tap("Wi-Fi");
    p.until("Wi-Fi on", || home.join("wifi").exists() && joined("Casa"));
    let asked = fs::read_to_string(home.join("asked")).unwrap();
    for password in [WPA2, WPA3, "errada", "curta"] { assert!(!asked.contains(password), "a password on a command line") }
}

fn sound(p: &Phone, home: &Path) {
    let ui = p.ui();
    p.settings(&["System", "Sound"]);
    assert!(p.shows("The phone's sound isn't working."));
    let state = serde_json::json!({ "present": false, "ringer": "normal", "call_active": false, "ringing": false, "keys": 7, "volumes": { "media": 50, "ring": 60, "call": 70, "alarm": 80 } });
    let service = Service::start(home, "audio", state, |state, r| {
        match r["action"].as_str().unwrap() {
            "set-volume" => state["volumes"][r["stream"].as_str().unwrap()] = r["level"].clone(),
            "set-ringer" => state["ringer"] = r["mode"].clone(),
            _ => return Err("Unsupported action".into()),
        }
        Ok(state.clone())
    });
    p.until("the service is there", || ui.global::<Device>().get_audio());
    assert!(p.shows("This phone has no sound yet. What you choose here is kept for when it has."));
    assert!(ui.get_volume_of().is_empty(), "no key was pressed now");
    p.shot("en-74-sound");
    p.row("Silent mode");
    p.until("silent", || service.was_asked(serde_json::json!({ "action": "set-ringer", "mode": "silent" })));
    assert!(ui.get_switches().iter().any(|s| s.id == "silent" && s.on));
    ui.global::<Device>().invoke_set_volume("alarm".into(), 0.3);
    p.until("the alarms' volume", || service.was_asked(serde_json::json!({ "action": "set-volume", "stream": "alarm", "level": 30 })));
    // A volume key, which the service has read.
    let mut state = service.state.lock().unwrap().clone();
    (state["keys"], state["volumes"]["media"]) = (8.into(), 55.into());
    service.say(state.clone());
    p.until("the panel", || ui.get_volume_of() == "media" && (ui.global::<Device>().get_volume_media() - 0.55).abs() < 0.001);
    p.shot("en-75-volume");
    p.wait(3200);
    p.until("it goes by itself", || ui.get_volume_of().is_empty());
    // It also shows on the lock, and when it can't go any higher.
    azulejo_shell::show(&ui, "lock");
    (state["keys"], state["ringing"]) = (9.into(), true.into());
    service.say(state);
    p.until("the panel over the lock", || ui.get_volume_of() == "ring" && p.shows("Ringing"));
    p.wait(3200);
    p.until("it goes from there too", || ui.get_volume_of().is_empty());
    p.unlock("Unlock");
}

fn bluetooth(p: &Phone, home: &Path) -> Service {
    let ui = p.ui();
    let speaker = |id: u32, name: &str| serde_json::json!({ "address": format!("02:00:00:00:00:{id:02}"), "name": name, "paired": false, "connected": false, "battery": null });
    p.settings(&["Devices", "Bluetooth"]);
    assert!(p.shows("Bluetooth isn't working on this phone yet."));
    // The service finds an adapter, which is off.
    let service = Service::start(home, "bluetooth", serde_json::json!({ "present": true, "powered": false, "discovering": false, "devices": [speaker(1, "Speaker"), speaker(2, "Old car"), speaker(3, "02-00-00-00-00-03")] }), |state, r| {
        let i = state["devices"].as_array().unwrap().iter().position(|d| d["address"] == r["address"]);
        match (r["action"].as_str().unwrap(), i) {
            ("power", _) => state["powered"] = r["enabled"].clone(),
            ("scan", _) => {}
            ("pair", Some(0)) => state["devices"][0]["paired"] = true.into(),
            ("connect", Some(0)) if state["devices"][0]["paired"] == true => { state["devices"][0]["connected"] = true.into(); state["devices"][0]["battery"] = 80.into(); }
            ("disconnect", Some(i)) => state["devices"][i]["connected"] = false.into(),
            ("forget", Some(i)) => { state["devices"].as_array_mut().unwrap().remove(i); }
            _ => return Err("Bluetooth command failed".into()),
        }
        Ok(state.clone())
    });
    p.until("it is there", || ui.global::<Device>().get_has_bluetooth());
    assert!(ui.global::<Device>().get_gadgets().row_count() == 0 && !ui.get_status().bluetooth);
    p.row("Bluetooth");
    p.until("on, and it searches", || ui.get_status().bluetooth && service.was_asked(serde_json::json!({ "action": "scan", "enabled": true })));
    p.until("what is near", || p.shows("Speaker"));
    assert!(!ui.global::<Device>().get_gadgets().iter().any(|g| g.name.contains("02")), "no address is shown");
    p.shot("en-72-bluetooth");
    p.row("Old car");
    p.tap("connect");
    p.until("it says so", || p.shows("It didn't connect. See that it's on, close, and set to pairing."));
    p.back();
    p.row("Speaker");
    p.tap("connect");
    p.until("paired and connected", || p.shows("disconnect") && p.shows("Battery, 80%"));
    p.shot("en-73-gadget");
    p.tap("disconnect");
    p.until("not connected", || p.shows("connect") && p.shows("Paired"));
    p.tap("forget");
    p.until("forgotten", || ui.get_place() == "bluetooth" && ui.global::<Device>().get_gadgets().row_count() == 1);
    service
}

fn aeroplane(p: &Phone, home: &Path, bluetooth: &Service) {
    let ui = p.ui();
    let powered = || bluetooth.state.lock().unwrap()["powered"] == true;
    p.settings(&["Network & wireless", "Aeroplane mode"]);
    p.until("Bluetooth", || ui.get_status().bluetooth);
    p.row("Aeroplane mode");
    p.until("all off", || !home.join("wifi").exists() && !powered() && ui.get_status().plane && ui.get_status().wifi == 0);
    p.shot("en-70-aeroplane");
    assert!(!ui.get_status().bluetooth);
    // Wi-Fi alone can be on again, and then stays as it was before.
    p.row("Aeroplane mode");
    p.until("all back", || home.join("wifi").exists() && powered() && !ui.get_status().plane && ui.get_status().wifi == 4);
}

fn mobile(p: &Phone, home: &Path) {
    let ui = p.ui();
    assert_eq!((ui.get_status().cell.as_str(), ui.get_status().tech.as_str()), ("", ""), "no signal is made up");
    let file = home.join("sit/state.json");
    let data = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let service = std::os::unix::net::UnixListener::bind(home.join("sit/socket")).unwrap();
    std::thread::spawn({
        let (data, file) = (data.clone(), file.clone());
        move || for mut client in service.incoming().flatten() {
            let mut asked = String::new();
            BufReader::new(&client).read_line(&mut asked).unwrap();
            let asked: serde_json::Value = serde_json::from_str(&asked).unwrap();
            if asked["action"] == "data" {
                data.store(asked["on"] == true, std::sync::atomic::Ordering::SeqCst);
                let mut state: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
                state["data"]["on"] = asked["on"].clone();
                azulejo::paths::write_atomic(&file, &state.to_string()).unwrap();
            } else if ["sim", "data_sim", "call_sim"].contains(&asked["action"].as_str().unwrap()) {
                let mut state: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
                match asked["action"].as_str().unwrap() {
                    "sim" => state["sims"][asked["sim"].as_u64().unwrap() as usize]["on"] = asked["on"].clone(),
                    "data_sim" => state["data"]["chosen"] = asked["sim"].clone(),
                    _ => state["call_sim"] = asked["sim"].clone(),
                }
                azulejo::paths::write_atomic(&file, &state.to_string()).unwrap();
            } else if asked["action"] == "sim-pin" {
                let mut state: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
                if asked["pin"] == "1234" {
                    state["modem"]["sim"] = serde_json::json!({ "state": "ready", "pin_tries": null });
                    azulejo::paths::write_atomic(&file, &state.to_string()).unwrap();
                } else {
                    state["modem"]["sim"]["pin_tries"] = serde_json::json!(1);
                    azulejo::paths::write_atomic(&file, &state.to_string()).unwrap();
                    writeln!(client, r#"{{"ok":false,"error":"The SIM did not accept this PIN"}}"#).unwrap();
                    continue;
                }
            }
            writeln!(client, r#"{{"ok":true,"result":{{}}}}"#).unwrap();
        }
    });
    let on = data.clone();
    let say = |registration: &str, network: &str, tech: &str, signal: i32, sim: &str| {
        let state = serde_json::json!({ "data": { "on": data.load(std::sync::atomic::Ordering::SeqCst) }, "modem": { "present": true, "registration": registration, "network": network, "tech": tech, "signal": signal, "radio": "on", "operator_name": "Rede Azul", "sim": { "state": sim, "pin_tries": if sim == "pin" { serde_json::json!(2) } else { serde_json::Value::Null } } } });
        azulejo::paths::write_atomic(&file, &state.to_string()).unwrap();
    };
    say("home", "4G", "LTE-CA", 75, "ready");
    p.settings(&["Network & wireless"]);
    p.until("the signal", || p.shows("Mobile signal, 4 of 5"));
    assert_eq!(ui.get_status().tech, "4G");
    p.tap("Mobile & SIM");
    assert!(p.shows("Operator, Rede Azul") && p.shows("Network, 4G") && !p.all("Rede Azul").is_empty() && p.all("Internet from").is_empty());
    p.tap("Mobile data");
    p.until("data on", || on.load(std::sync::atomic::Ordering::SeqCst) && ui.global::<Device>().get_data());
    p.shot("en-71-mobile");
    p.tap("Start");
    p.shot("en-72-status-4g");
    p.swipe((100., 20.), (110., 300.));
    p.wait(400);
    p.shot("en-73-panel-4g");
    p.back();
    // Under the lock too, but not whose networks they are.
    azulejo_shell::show(&ui, "lock");
    p.wait(300);
    assert!(p.shows("Mobile signal, 4 of 5") && p.all("Casa").is_empty() && p.all("Rede Azul").is_empty());
    p.shot("en-74-lock-4g");
    p.unlock("Unlock");
    for (registration, network, tech, sim, says) in [
        ("roaming", "5G SA", "NR", "ready", "Mobile signal, 1 of 5"),
        ("searching", "", "NR", "ready", "Looking for a network"),
        ("not-registered", "", "NR", "absent", "No SIM"),
        ("not-registered", "", "NR", "pin", "SIM locked by a PIN"),
    ] {
        say(registration, network, tech, 12, sim);
        p.until(says, || p.shows(says));
        assert_eq!(ui.get_status().tech, if registration == "roaming" { "5G+" } else { "" });
        p.shot(&format!("en-75-status-{registration}-{sim}"));
    }
    // The SIM PIN screen opens by itself, can be skipped, reopened via `sim-pin`, and unlocked.
    assert!(ui.get_sim_ask().on);
    p.tap("skip");
    assert!(!ui.get_sim_ask().on);
    azulejo_shell::show(&ui, "sim-pin");
    p.wait(200);
    assert!(ui.get_sim_ask().on);
    for d in ["0", "0", "0", "0"] { p.tap(d) }
    p.tap("ok");
    p.until("wrong sim pin", || ui.get_sim_ask().trouble == "That's not the PIN" && ui.get_sim_ask().tries == 1);
    for d in ["1", "2", "3", "4"] { p.tap(d) }
    p.tap("ok");
    assert!(ui.get_sim_ask().warning, "warns on the last try");
    p.tap("try it");
    p.until("sim unlocked", || !ui.get_sim_ask().on);
    say("home", "5G NSA", "LTE", 60, "ready");
    p.settings(&["Network & wireless", "Mobile & SIM"]);
    p.until("5G NSA", || p.shows("Network, 5G NSA"));
    assert_eq!(ui.get_status().tech, "5G", "NSA shows 5G");
    say("home", "5G SA", "NR", 60, "ready");
    p.until("which 5G it is", || p.shows("Network, 5G SA"));
    assert_eq!(ui.get_status().tech, "5G+", "SA shows 5G+");
    // Two SIMs: which one does what, and one off.
    let one = |name: &str, built_in: bool| serde_json::json!({ "present": true, "on": true, "built_in": built_in, "registration": "home", "network": "4G", "tech": "LTE", "signal": 60, "radio": "on", "operator_name": name, "sim": { "state": "ready", "pin_tries": null } });
    let state = serde_json::json!({ "data": { "on": true, "abroad": false, "sim": 0, "chosen": null }, "call_sim": null, "main": 0, "modem": one("Rede Azul", false), "sims": [one("Rede Azul", false), one("Rede Verde", true)] });
    azulejo::paths::write_atomic(&file, &state.to_string()).unwrap();
    p.until("both", || p.shows("Rede Azul, internet") && p.shows("Rede Verde"));
    p.shot("en-76-two-sims");
    let said = |what: &dyn Fn(&serde_json::Value) -> bool| serde_json::from_str(&fs::read_to_string(&file).unwrap()).is_ok_and(|v: serde_json::Value| what(&v));
    ui.global::<Device>().invoke_use_call_sim(1);
    p.until("calls from the second", || said(&|v| v["call_sim"] == 1) && ui.global::<Device>().get_call_sim() == 1);
    ui.global::<Device>().invoke_use_data_sim(1);
    p.until("internet from the second", || said(&|v| v["data"]["chosen"] == 1));
    ui.global::<Device>().invoke_use_data_sim(-1);
    p.until("the phone chooses", || said(&|v| v["data"]["chosen"].is_null()));
    // Its switch is the first; the choices below have the same name.
    let switch = p.on_screen("SIM 2 (eSIM)").remove(0);
    let (at, size) = (switch.absolute_position(), switch.size());
    p.touch(at.x + size.width / 2., at.y + size.height / 2.);
    p.until("one off", || said(&|v| v["sims"][1]["on"] == false) && p.shows("Turned off") && !ui.global::<Device>().get_two_sims());
    p.shot("en-77-one-sim-off");
    fs::remove_file(&file).unwrap();
    p.until("no news, no icon", || ui.get_status().cell.is_empty());
}

/// Large text and high contrast, on every kind of screen.
fn ease(p: &Phone) {
    let ui = p.ui();
    p.settings(&["Ease of access", "Text size"]);
    let y = p.middle("Text size").1;
    p.touch(456., y);
    assert_eq!((ui.global::<Theme>().get_text_scale(), settings()["textScale"].as_f64()), (2., Some(2.)));
    p.shot("large-80-text-size");
    let tour = |name: &str| {
        p.settings(&[]);
        p.shot(&format!("{name}-81-settings"));
        p.row("Network & wireless");
        p.row("Wi-Fi");
        p.shot(&format!("{name}-82-wifi"));
        p.tap("Start");
        p.shot(&format!("{name}-83-start"));
        // Large tiles can push the All apps button below the viewport.
        p.swipe((400., 700.), (100., 700.));
        p.until("the app list opens", || ui.get_page() == 1);
        p.wait(300);
        p.shot(&format!("{name}-84-apps"));
        p.tap("Start");
        p.wait(300);
        p.swipe((100., 20.), (110., 300.));
        p.wait(400);
        p.shot(&format!("{name}-85-panel"));
        p.back();
        azulejo_shell::show(&ui, "lock");
        p.wait(300);
        p.shot(&format!("{name}-86-lock"));
        p.touch(240., 700.);
        p.shot(&format!("{name}-87-pin"));
        p.back();
        p.unlock("Unlock");
    };
    tour("large");
    p.settings(&["Ease of access", "Text size"]);
    p.touch(16., p.middle("Text size").1);
    assert_eq!(ui.global::<Theme>().get_text_scale(), 1.);
    p.back();
    p.row("High contrast");
    p.row("High contrast");
    assert!(ui.global::<Theme>().get_high_contrast() && settings()["highContrast"] == true);
    tour("contrast");
    p.settings(&["Ease of access", "High contrast"]);
    p.row("High contrast");
    assert!(!ui.global::<Theme>().get_high_contrast());
    p.tap("Start");
}

fn banner(p: &Phone) {
    let ui = p.ui();
    let ready = |tag| notify(p, tag, "Update", "", "Ready", "To install");
    let label = "Ready, To install, Update";
    p.tap("Start");
    ready("21");
    p.wait(300);
    assert!(p.shows(label));
    p.shot("en-90-banner");
    let y = p.middle(label).1;
    p.swipe((100., y), (400., y));
    assert!(!p.shows(label) && ui.get_notices().row_count() == 1, "put away, but on the panel");
    ready("22");
    p.wait(5000);
    assert!(p.shows(label));
    p.wait(1500);
    assert!(!p.shows(label));
    p.settings(&["System", "Notifications"]);
    p.tap("Show new ones over Start");
    p.tap("Show how many wait on the lock screen");
    ready("23");
    p.wait(300);
    assert!(!p.shows(label));
    azulejo_shell::show(&ui, "lock");
    p.wait(300);
    assert!(p.all("Update, 3 new").is_empty());
    p.unlock("Unlock");
    p.settings(&["System", "Notifications"]);
    p.tap("Show new ones over Start");
    p.tap("Show how many wait on the lock screen");
    ui.invoke_clear_notices();
    // What the Search button of an app asks.
    azulejo_shell::show(&ui, "search");
    p.wait(300);
    assert_eq!(ui.get_page(), 1);
    p.keys("not");
    assert_eq!(ui.get_search(), "not");
    p.tap("Start");
}

fn broken(p: &Phone) {
    let file = azulejo::paths::start_settings();
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, "{\"tiles\": [{\"app\"").unwrap();
    p.boot();
    p.unlock("Unlock");
    assert!(p.tile("azulejo.phone").is_some() && p.tile("live:clock").is_some(), "the first tiles");
    p.hold("Phone");
    p.tap("Change the size of Phone");
    p.back();
    assert_eq!(saved_order()[0], "live:clock");
    assert!(fs::read_to_string(file.with_extension("json.bad")).unwrap().starts_with("{\"tiles\": [{"), "the broken one is kept");
    // Entries that make no sense are passed over; an app that isn't
    // installed keeps its place.
    fs::write(&file, r#"{"tiles":[{"app":"gone.app","size":"wide"},{"app":7},null,{"app":"azulejo.notas","size":"huge"},{"app":"azulejo.notes"}]}"#).unwrap();
    p.boot();
    p.unlock("Unlock");
    assert_eq!(p.ui().get_tiles().row_count(), 1);
    assert_eq!(p.tile("azulejo.notes"), Some((12., 12., 148., 148.)));
    p.hold("Notes, 2 new");
    p.tap("Change the size of Notes");
    p.back();
    assert!(saved_order().contains(&"gone.app".into()));
    fs::write(&file, good).unwrap();
    p.boot();
    p.unlock("Unlock");
}

fn portuguese(p: &Phone) {
    let ui = p.ui();
    p.settings(&["Time & language", "Language"]);
    p.tap("Português");
    p.wait(300);
    p.back();
    p.back();
    assert!(p.shows("Rede e sem fios") && p.shows("Acessibilidade"), "the language changes at once");
    p.shot("pt-40-settings");
    p.tap("Sistema");
    p.tap("Armazenamento");
    assert!(p.shows("17,0 GB usados de 115,0 GB"));
    p.shot("pt-41-storage");
    p.back();
    p.back();
    p.tap("Atualização e segurança");
    p.tap("Reiniciar e desligar");
    p.tap("desligar");
    p.shot("pt-43-turn-off");
    p.tap("cancelar");
    p.tap("Início");
    assert!(p.shows("Notas, 2 por ver"));
    p.shot("pt-10-start");
    p.hold("Telefone");
    p.shot("pt-12-edit");
    p.back();
    p.tap("Procurar");
    p.keys("def");
    assert!(p.shows("Definições"));
    p.back();
    p.shot("pt-20-apps");
    p.back();
    p.swipe((100., 20.), (110., 300.));
    p.wait(400);
    assert!(p.shows("Dados móveis") && p.shows("Brilho"));
    p.shot("pt-30-panel");
    azulejo_shell::show(&ui, "home");
    p.wait(300);
    assert!(!ui.get_panel());
    azulejo_shell::show(&ui, "lock");
    p.wait(300);
    assert!(ui.get_locked() && ui.get_pin().is_empty() && p.shows("Notas, 2 por ver") && p.all("Compras").is_empty() && p.all("Telefone").is_empty());
    p.shot("pt-01-lock");
    p.touch(240., 700.);
    p.shot("pt-02-pin");
    p.tap("chamada de emergência");
    p.shot("pt-04-emergency");
    p.back();
    p.pin("9", "Desbloquear");
    p.until("refused", || ui.get_wrong());
    assert!(p.shows("Esse não é o PIN"));
    ui.set_seconds(30);
    assert!(p.shows("Tenta outra vez daqui a 30 segundos"));
}
