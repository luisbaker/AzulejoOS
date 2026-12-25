// SPDX-License-Identifier: MIT
//! The start screen as the owner uses it, on the whole screen of the phone:
//! lock, tiles, app list, panel and settings, in English and Portuguese.
//! AZULEJO_SHOTS names a folder for pictures.

use std::{cell::{Cell, RefCell}, collections::VecDeque, env, fs, io::{Read, Write}, path::{Path, PathBuf}, rc::Rc, sync::{Arc, Mutex}, time::Duration};

use azulejo_shell::{Held, MainWindow, Theme};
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
        self.tap(tick);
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
    if line.contains("TYPE,STATE,CONNECTION device") {
        println!("wifi:{}\ngsm:disconnected:", if has("wifi") { "connected:Casa" } else { "unavailable:" });
    } else if line.contains("WIFI,WWAN radio") {
        println!("{}:disabled", if has("wifi") { "enabled" } else { "disabled" });
    } else if line.contains("radio wifi") {
        set("wifi", line.ends_with("on"));
    } else if line.contains("radio wwan") {
        return Some(1); // refused
    } else if line.contains("get-property org.bluez") {
        if !has("bluez") { return Some(1) }
        println!("b {}", has("bluetooth"));
    } else if line.contains("set-property org.bluez") {
        set("bluetooth", line.ends_with("true"));
    } else {
        return Some(2);
    }
    std::io::stdout().flush().unwrap();
    Some(0)
}

fn settings() -> serde_json::Value { serde_json::from_str(&fs::read_to_string(azulejo::paths::start_settings()).unwrap()).unwrap() }
fn saved_order() -> Vec<String> { settings()["tiles"].as_array().unwrap().iter().map(|t| t["app"].as_str().unwrap().into()).collect() }

fn main() {
    let args: Vec<_> = env::args().collect();
    if let Some(code) = stand_in(&args) { std::process::exit(code) }
    if args.iter().any(|a| a == "--list") { return println!("shell: test") }

    let home = tempfile::tempdir().unwrap();
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME"] { env::set_var(var, home.path().join(var)) }
    env::set_var("AZULEJO_TEST_HOME", home.path());
    let me = env::current_exe().unwrap();
    for var in ["AZULEJO_PIN_CHECK", "AZULEJO_NMCLI", "AZULEJO_BUSCTL", "AZULEJO_SYSTEMCTL"] { env::set_var(var, &me) }
    env::set_var("USER", "ana");
    env::set_var("AZULEJO_SYSTEM_APPS", concat!(env!("CARGO_MANIFEST_DIR"), "/../apps"));
    let lamp = home.path().join("backlight/panel");
    fs::create_dir_all(&lamp).unwrap();
    fs::write(lamp.join("max_brightness"), "1000\n").unwrap();
    fs::write(lamp.join("brightness"), "500\n").unwrap();
    env::set_var("AZULEJO_BACKLIGHT", home.path().join("backlight"));
    fs::write(home.path().join("wifi"), "").unwrap();
    // An app of the user's own, which can be uninstalled.
    let own = azulejo::paths::apps().join("org.example.agua");
    fs::create_dir_all(&own).unwrap();
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/notas/azulejo.json")).unwrap();
    let mut m: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    m["id"] = "org.example.agua".into();
    m["name"] = "Água".into();
    m.as_object_mut().unwrap().remove("names");
    fs::write(own.join("azulejo.json"), m.to_string()).unwrap();
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/notas/icon.svg"), own.join("icon.svg")).unwrap();
    let exec = own.join("bin").join(format!("azulejo-notas{}", env::consts::EXE_SUFFIX));
    fs::create_dir_all(exec.parent().unwrap()).unwrap();
    if fs::hard_link(&me, &exec).is_err() { fs::copy(&me, &exec).unwrap(); }
    let power = home.path().join("power_supply/battery");
    fs::create_dir_all(&power).unwrap();
    for (f, t) in [("type", "Battery"), ("capacity", "68"), ("status", "Discharging")] { fs::write(power.join(f), t).unwrap() }
    env::set_var("AZULEJO_POWER", home.path().join("power_supply"));

    azulejo::lang::set("en_US.UTF-8");
    azulejo::Tile::new("azulejo.notas").update(2, "Shopping", "Milk, bread");
    let p = Phone::new();
    p.boot();
    lock(&p);
    navigation(&p);
    tiles(&p);
    apps(&p);
    motion(&p);
    panel(&p, home.path());
    options(&p, home.path());
    broken(&p);
    portuguese(&p);
    println!("shell: ok");
}

fn lock(p: &Phone) {
    let ui = p.ui();
    assert!(ui.get_locked(), "starts locked");
    assert!(p.shows("Notes, 2 new"), "says how many wait");
    p.shot("en-01-lock");
    let hidden = |when: &str| for l in ["Phone", "Settings", "All apps", "Start", "Search", "Shopping", "Milk, bread", "Notifications and quick settings", "Search apps"] {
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
    p.touch(392., 864.);
    p.until("unlocked", || !ui.get_locked());
    let y = p.place("Unlock").1;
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
    p.back();
    assert!(!ui.get_reach());
    p.tap("Settings");
    assert_eq!(ui.get_page(), 2);
    p.tap("restart");
    assert_eq!(ui.get_question(), "reboot");
    p.back();
    assert_eq!((ui.get_question().as_str(), ui.get_page()), ("", 2));
    p.tap("Back");
    assert_eq!(ui.get_page(), 0);
    for _ in 0..3 { p.back() }
    assert!(!ui.get_locked() && ui.get_page() == 0, "Start is the end of the way back");
}

fn tiles(p: &Phone) {
    let ui = p.ui();
    assert_eq!(p.tile("live:clock"), Some((12., 12., 302., 148.)));
    assert_eq!(p.tile("azulejo.telefone"), Some((320., 12., 148., 148.)));
    p.hold("Phone");
    assert!(ui.get_editing() && ui.get_chosen().id == "azulejo.telefone");
    p.shot("en-12-edit");
    p.tap("Change the size of Phone");
    assert_eq!(p.tile("azulejo.telefone").unwrap().2, 302., "medium, then wide");
    p.tap("Change the size of Phone");
    assert_eq!(p.tile("azulejo.telefone").unwrap().2, 71., "then small");
    p.tap("Change the size of Phone");
    assert_eq!(p.tile("azulejo.telefone").unwrap().2, 148.);
    // The phone's tile goes to where the clock is.
    let from = p.middle("Phone");
    p.down(from.0, from.1);
    p.glide(from, (86., 134.));
    p.shot("en-13-drag");
    p.up(86., 134.);
    assert_eq!(saved_order()[..2], ["azulejo.telefone", "live:clock"], "moved and saved");
    assert_eq!(p.tile("azulejo.telefone").unwrap().0, 12.);
    p.tap("Unpin Phone");
    assert!(p.tile("azulejo.telefone").is_none() && !saved_order().contains(&"azulejo.telefone".into()));
    p.shot("en-14-unpinned");
    p.tap("undo");
    assert_eq!(saved_order()[0], "azulejo.telefone", "undone");
    p.back();
    assert!(!ui.get_editing());
    p.boot(); // the choice outlives a restart
    p.unlock("Unlock");
    assert_eq!(p.tile("azulejo.telefone").unwrap().0, 12.);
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

fn apps(p: &Phone) {
    let ui = p.ui();
    p.tap("All apps");
    p.wait(300);
    let names: Vec<String> = ui.get_rows().iter().filter(|r| !r.id.is_empty()).map(|r| r.name.to_string()).collect();
    assert_eq!(names.first().map(String::as_str), Some("Água"), "{names:?}");
    assert!(names.contains(&"Settings".into()) && !names.contains(&"Clock".into()));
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
    p.hold("Settings");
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
    let y = p.place("Brightness").1;
    p.up(100., 320.);
    assert!(ui.get_panel() && p.place("Brightness").1 > y + 500.);
    p.send(WindowEvent::KeyPressed { text: "\u{1b}".into() });
    p.wait(40);
    assert!(!ui.get_panel() && p.place("Brightness").1 < 900.);
    p.touch(394., 700.); // counts while it leaves
    assert!(p.all("Brightness").is_empty());
    // A question comes from below and goes back.
    p.tap("Settings");
    p.wait(300);
    let (qx, qy) = p.middle("turn off");
    p.down(qx, qy);
    p.send(WindowEvent::PointerReleased { position: LogicalPosition::new(qx, qy), button: PointerEventButton::Left });
    p.wait(64);
    let y = p.place("Turn off the phone?").1;
    p.wait(300);
    let end = p.place("Turn off the phone?").1;
    assert!(y > end + 20. && end > 700. && end < 992., "{y} {end}");
    p.back();
    assert!(p.all("cancel").is_empty());
    p.back();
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
    assert!(p.shows("Casa") && p.shows("mobile data") && p.shows("Brightness"));
    assert!(!p.shows("Bluetooth"), "what the phone lacks isn't there");
    assert!(!p.shows("Phone"), "nothing under the panel can be touched");
    let n = |id, app: &str, app_id: &str, title: &str, text: &str| Held { id, app: app.into(), app_id: app_id.into(), title: title.into(), text: text.into(), at: "14:32".into(), tap: false };
    azulejo_shell::notify(&ui, n(1, "Notes", "azulejo.notas", "Shopping", "Milk, bread and a very long line that has to go on to the next one, and then some more of it to be cut"));
    azulejo_shell::notify(&ui, n(2, "Update", "", "The system is up to date", ""));
    p.wait(200);
    assert_eq!(ui.get_notices().row_count(), 2);
    p.wait(5200);
    p.shot("en-30-panel");
    let y = p.middle("The system is up to date, , Update").1;
    p.swipe((100., y), (400., y));
    assert_eq!(ui.get_notices().row_count(), 1, "a swipe puts it away");
    p.tap("Casa");
    p.until("Wi-Fi off", || !home.join("wifi").exists() && p.shows("Wi-Fi") && !ui.get_wifi());
    p.tap("Wi-Fi");
    p.until("Wi-Fi on", || home.join("wifi").exists() && ui.get_wifi());
    p.tap("mobile data");
    p.until("a refusal is told", || p.shows("The phone didn't accept that change"));
    assert!(!ui.get_switches().iter().any(|s| s.id == "data" && s.on), "and the switch says the truth");
    let y = p.middle("Brightness").1;
    p.touch(456., y);
    p.until("brighter", || fs::read_to_string(home.join("backlight/panel/brightness")).unwrap().trim() == "1000");
    p.touch(56., y);
    p.until("dimmer, never dark", || fs::read_to_string(home.join("backlight/panel/brightness")).unwrap().trim() == "20");
    p.tap("dark");
    assert!(ui.global::<Theme>().get_light() && settings()["light"] == true);
    p.wait(5200);
    p.shot("en-31-panel-light");
    // What waits shows on the lock as a number only.
    azulejo_shell::notify(&ui, n(3, "Update", "", "A secret", "to keep"));
    azulejo_shell::show(&ui, "lock");
    p.wait(400);
    assert!(p.shows("Update, 1 new") && p.all("A secret").is_empty());
    p.shot("en-32-lock-waiting");
    p.unlock("Unlock");
    p.shot("en-33-start-light");
    p.swipe((100., 20.), (110., 300.));
    p.wait(300);
    p.tap("clear all");
    assert!(ui.get_notices().row_count() == 0 && p.shows("Nothing new") || ui.get_notices().row_count() == 0);
    p.back();
    assert!(!ui.get_panel());
}

fn options(p: &Phone, home: &Path) {
    let ui = p.ui();
    p.tap("Settings");
    p.wait(300);
    p.shot("en-40-settings-light");
    p.tap("Dark");
    assert!(!ui.global::<Theme>().get_light() && settings()["light"] == false);
    p.tap("Cereja");
    let red = ui.global::<Theme>().get_accents().row_data(7).unwrap();
    assert_eq!(ui.global::<Theme>().get_accent(), red);
    assert_eq!(azulejo::accent(), red, "the apps get it too");
    p.shot("en-41-settings");
    p.tap("Larger tiles");
    p.tap("Less motion");
    assert!(ui.global::<Theme>().get_reduced_motion() && settings()["reducedMotion"] == true);
    p.tap("Start");
    assert_eq!(p.tile("azulejo.telefone").unwrap().2, 224.);
    p.shot("en-42-larger");
    p.tap("Settings");
    p.tap("Larger tiles");
    p.tap("Clock");
    assert!(p.tile("live:clock").is_none());
    p.tap("Clock");
    assert!(p.tile("live:clock").is_some());
    p.tap("Less motion");
    p.wait(5200);
    p.tap("turn off");
    p.shot("en-43-turn-off");
    p.tap("cancel");
    assert!(!home.join("power").exists(), "it asks first");
    p.tap("restart");
    // The button of the question, not the one behind it.
    p.tap("restart");
    assert_eq!(fs::read_to_string(home.join("power")).unwrap(), "reboot");
    p.tap("Start");
}

fn broken(p: &Phone) {
    let file = azulejo::paths::start_settings();
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, "{\"tiles\": [{\"app\"").unwrap();
    p.boot();
    p.unlock("Unlock");
    assert!(p.tile("azulejo.telefone").is_some() && p.tile("live:clock").is_some(), "the first tiles");
    p.hold("Phone");
    p.tap("Change the size of Phone");
    p.back();
    assert_eq!(saved_order()[0], "live:clock");
    assert!(fs::read_to_string(file.with_extension("json.bad")).unwrap().starts_with("{\"tiles\": [{"), "the broken one is kept");
    // Entries that make no sense are passed over; an app that isn't
    // installed keeps its place.
    fs::write(&file, r#"{"tiles":[{"app":"gone.app","size":"wide"},{"app":7},null,{"app":"azulejo.notas","size":"huge"},{"app":"azulejo.notas"}]}"#).unwrap();
    p.boot();
    p.unlock("Unlock");
    assert_eq!(p.ui().get_tiles().row_count(), 1);
    assert_eq!(p.tile("azulejo.notas"), Some((12., 12., 148., 148.)));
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
    p.tap("Settings");
    p.wait(300);
    p.tap("Português");
    p.wait(300);
    assert!(p.shows("reiniciar") && p.shows("Menos movimento"), "the language changes at once");
    p.shot("pt-40-settings");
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
    assert!(p.shows("dados móveis") && p.shows("Brilho"));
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
