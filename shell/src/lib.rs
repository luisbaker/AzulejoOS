// SPDX-License-Identifier: MIT
//! The start screen, with the lock over it.

mod behind;
#[cfg(target_os = "linux")]
mod notices;
mod settings;
mod sim;
mod start;
mod system;

use std::{cell::{Cell, RefCell}, collections::HashMap, fs, io::{self, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, rc::Rc, sync::mpsc, thread, time::Duration};

use azulejo::{packages, paths, tr};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use start::{Grid, Pinned, Size};

slint::include_modules!();

pub const ID: &str = "azulejo.start";
/// The sizes of text, as the settings have them.
const SCALES: [f32; 6] = [1., 1.15, 1.3, 1.5, 1.75, 2.];
const LANGUAGES: [&str; 2] = ["en_US.UTF-8", "pt_PT.UTF-8"];

fn language_file() -> PathBuf { paths::start_settings().with_file_name("language") }
/// The language picked in the settings.
pub fn chosen_language() -> Option<String> {
    let l = fs::read_to_string(language_file()).ok()?;
    LANGUAGES.into_iter().find(|k| *k == l.trim()).map(String::from)
}

#[cfg(unix)]
fn socket() -> PathBuf { PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("azulejo-shell") }

#[cfg(unix)]
pub fn tell(word: &str) -> io::Result<()> {
    std::os::unix::net::UnixDatagram::unbound()?.send_to(word.as_bytes(), socket()).map(|_| ())
}
#[cfg(not(unix))]
pub fn tell(_: &str) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }

/// Does what `azulejo-shell home`, `lock`, `search` and `open` ask.
#[cfg(unix)]
pub fn hear(ui: &MainWindow) -> io::Result<()> {
    let _ = fs::remove_file(socket());
    let s = std::os::unix::net::UnixDatagram::bind(socket())?;
    let weak = ui.as_weak();
    thread::spawn(move || {
        let mut b = [0; 8192]; // a path has at most 4096
        while let Ok(n) = s.recv(&mut b) {
            let word = String::from_utf8_lossy(&b[..n]).into_owned();
            let _ = weak.upgrade_in_event_loop(move |ui| show(&ui, &word));
        }
    });
    Ok(())
}
#[cfg(not(unix))]
pub fn hear(_: &MainWindow) -> io::Result<()> { Ok(()) }

pub fn show(ui: &MainWindow, word: &str) {
    if word == "lock" {
        ui.set_pin("".into());
        ui.set_wrong(false);
        ui.set_asking(false);
        ui.set_locked(true);
    } else if word == "search" {
        ui.invoke_arrive();
        if !ui.get_locked() { ui.invoke_search_apps() }
    } else if word == "sim-pin" {
        ui.invoke_arrive();
        if !ui.get_locked() {
            ui.invoke_close_all();
            with(ui, |s| { s.open_first_sim(); s.ask(system::Job::Read); });
        }
    } else if let Some((id, what)) = word.strip_prefix("open\0").and_then(|w| w.split_once('\0')) {
        // Nothing opens over the lock.
        if !ui.get_locked() { with(ui, |s| s.open_with(id, Some(what))) }
        return;
    } else {
        ui.invoke_home();
    }
    focus(ID);
}

fn focus(id: &str) -> bool {
    Command::new("wlrctl").args(["toplevel", "focus", &format!("app_id:{id}")]).stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Asks the system whether this is the owner's PIN. Anything unclear is a no.
fn right_pin(pin: &str) -> bool {
    let helper = std::env::var("AZULEJO_PIN_CHECK").unwrap_or_else(|_| "/usr/bin/unix_chkpwd".into());
    let run = || -> io::Result<bool> {
        let mut c = Command::new(helper).args([std::env::var("USER").unwrap_or_default().as_str(), "nonull"])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        c.stdin.take().unwrap().write_all(&[pin.as_bytes(), b"\0"].concat())?;
        Ok(c.wait()?.success())
    };
    run().unwrap_or(false)
}

/// The level, and whether it is charging.
fn battery() -> (i32, bool) {
    let read = |d: &Path, f: &str| fs::read_to_string(d.join(f)).unwrap_or_default().trim().to_string();
    for d in fs::read_dir(std::env::var("AZULEJO_POWER").unwrap_or_else(|_| "/sys/class/power_supply".into())).into_iter().flatten().flatten().map(|d| d.path()) {
        let level = read(&d, "capacity");
        if let ("Battery", Ok(level)) = (read(&d, "type").as_str(), level.parse()) { return (level, read(&d, "status") == "Charging") }
    }
    (-1, false)
}

/// "Friday, 25 December", in the phone's language.
fn date() -> String {
    const DAYS: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
    const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    use chrono::Datelike;
    let now = chrono::Local::now();
    if azulejo::lang::locale().starts_with("pt") {
        format!("{}, {} de {}", DAYS[now.weekday().num_days_from_monday() as usize], now.day(), MONTHS[now.month0() as usize])
    } else {
        now.format("%A, %-d %B").to_string()
    }
}

/// An app of the list or the tiles, with what its live tile says.
#[derive(Clone, PartialEq)]
struct Shown { id: String, name: String, icon: slint::Image, own: bool, count: i32, title: String, body: String, pictures: Vec<PathBuf> }

fn picture(svg: &'static [u8]) -> slint::Image { slint::Image::load_from_svg_data(svg).unwrap_or_default() }

fn shown(icons: &mut HashMap<PathBuf, slint::Image>) -> Vec<Shown> {
    let mut apps: Vec<_> = packages::installed().into_iter().map(|(id, (m, dir))| {
        let live: serde_json::Value = fs::read_to_string(azulejo::Tile::new(&id).path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let text = |k: &str| live[k].as_str().unwrap_or("").to_string();
        let icon = dir.join(&m.icon);
        Shown {
            name: m.local_name().into(),
            icon: icons.entry(icon.clone()).or_insert_with(|| slint::Image::load_from_path(&icon).unwrap_or_default()).clone(),
            own: dir.starts_with(paths::apps()),
            count: live["count"].as_i64().unwrap_or(0).clamp(0, 999) as i32,
            title: text("title"), body: text("body"),
            pictures: live["pictures"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(PathBuf::from)).take(5).collect(),
            id,
        }
    }).collect();
    let part = |id: &str, name: String, svg| Shown {
        id: id.into(), name, own: false, count: 0, title: String::new(), body: String::new(), pictures: Vec::new(),
        icon: icons.entry(id.into()).or_insert_with(|| picture(svg)).clone(),
    };
    let mut part = part;
    apps.push(part(start::SETTINGS, tr("Settings"), include_bytes!("../../crates/azulejo/ui/icons/settings.svg")));
    apps.push(part(start::CLOCK, tr("Clock"), include_bytes!("../ui/icons/clock.svg")));
    apps.sort_by_cached_key(|a| start::sort_key(&a.name));
    apps
}

/// The rows of the app list: each letter over its apps, or only the apps
/// that a search finds.
fn rows(apps: &[Shown], search: &str) -> Vec<AppRow> {
    let (mut out, mut last) = (Vec::new(), None);
    for a in apps.iter().filter(|a| a.id != start::CLOCK && start::matches(&a.name, search)) {
        let letter = start::letter(&a.name);
        if search.trim().is_empty() && last != Some(letter) {
            out.push(AppRow { letter: letter.to_string().into(), ..Default::default() });
            last = Some(letter);
        }
        out.push(AppRow { id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone(), ..Default::default() });
    }
    out
}

/// A notification on the panel.
#[derive(Clone, PartialEq)]
pub struct Held { pub id: u32, pub app: String, pub app_id: String, pub title: String, pub text: String, pub at: String, pub tap: bool }
const MOST_HELD: usize = 50;

/// What the start screen holds, all on the window's own thread.
struct Shell {
    ui: slint::Weak<MainWindow>,
    icons: RefCell<HashMap<PathBuf, slint::Image>>,
    apps: RefCell<Vec<Shown>>,
    tiles: RefCell<Vec<Pinned>>,
    /// Before the last change, for "undo".
    before: RefCell<Option<Vec<Pinned>>>,
    model: Rc<VecModel<TileData>>,
    running: RefCell<HashMap<String, Child>>,
    held: RefCell<Vec<Held>>,
    system: RefCell<system::State>,
    jobs: RefCell<Option<mpsc::Sender<system::Job>>>,
    /// The Wi-Fi network that is being joined.
    joining: RefCell<String>,
    zones: RefCell<Vec<String>>,
    tries: Cell<u32>,
    album: behind::Album,
    asking: sim::Asking,
    #[cfg(target_os = "linux")]
    notices: RefCell<Option<notices::Notices>>,
}

/// A model only when something in it changed, so nothing is drawn for nothing.
fn put<T: Clone + PartialEq + 'static>(now: ModelRc<T>, new: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    if !now.iter().eq(new.iter().cloned()) { set(azulejo::list(new)) }
}

impl Shell {
    fn ui(&self) -> MainWindow { self.ui.unwrap() }
    fn say(&self, text: &str, undo: bool) {
        self.ui().set_can_undo(undo);
        self.ui().set_said(text.into());
    }
    fn grid(&self) -> Grid { Grid::new(self.ui().global::<Theme>().get_large_tiles(), 480.) }

    /// Reads what can change by itself.
    fn refresh(&self) {
        let ui = self.ui();
        ui.set_time(chrono::Local::now().format("%H:%M").to_string().into());
        ui.set_date(date().into());
        ui.set_day(azulejo::day().into());
        let apps = shown(&mut self.icons.borrow_mut());
        if *self.apps.borrow() != apps { *self.apps.borrow_mut() = apps }
        self.look_behind();
        self.list();
        self.place();
        self.panel();
    }

    /// The app list and its letters.
    fn list(&self) {
        let (ui, apps) = (self.ui(), self.apps.borrow());
        put(ui.get_rows(), rows(&apps, &ui.get_search()), |r| ui.set_rows(r));
        let all = rows(&apps, "");
        let letters = start::letters().map(|l| {
            let l: slint::SharedString = l.to_string().into();
            let row = all.iter().position(|r| r.letter == l).map_or(-1, |i| i as i32);
            Letter { letter: l, row }
        }).collect();
        put(ui.get_letters(), letters, |l| ui.set_letters(l));
    }

    /// The pinned apps that are installed; one that isn't keeps its place in
    /// the file, for when it is back.
    fn there(&self) -> Vec<(Pinned, Shown)> {
        let apps = self.apps.borrow();
        self.tiles.borrow().iter().filter_map(|t| Some((t.clone(), apps.iter().find(|a| a.id == t.app)?.clone()))).collect()
    }

    /// Puts each tile in its place. A tile that is there is moved, not made
    /// again, so it glides.
    fn place(&self) {
        let (ui, there) = (self.ui(), self.there());
        let (at, end) = start::places(&there.iter().map(|t| t.0.size).collect::<Vec<_>>(), &self.grid());
        ui.set_rows_end(end);
        let new: Vec<_> = there.into_iter().zip(at).map(|((t, a), p)| {
            let back = self.model.iter().any(|m| m.id == a.id.as_str() && m.back) && t.size == Size::Medium && !a.title.is_empty();
            let (picture, last_picture, picture_no) = self.album.on_tile(&a.id, &a.pictures);
            TileData {
                picture, last_picture, picture_no,
                id: a.id.into(), name: a.name.into(), icon: a.icon, count: a.count, title: a.title.into(), body: a.body.into(),
                size: t.size as i32, x: p.x, y: p.y, w: p.w, h: p.h, back,
            }
        }).collect();
        // While tiles are being changed they keep their rows; else the rows
        // go by place, which is how a screen reader reads them.
        if !ui.get_editing() && !self.model.iter().map(|m| m.id).eq(new.iter().map(|n| n.id.clone())) {
            self.model.set_vec(new);
        } else {
            for i in (0..self.model.row_count()).rev() {
                match new.iter().find(|n| n.id == self.model.row_data(i).unwrap().id) {
                    Some(n) if *n != self.model.row_data(i).unwrap() => self.model.set_row_data(i, n.clone()),
                    Some(_) => {}
                    None => { self.model.remove(i); }
                }
            }
            for n in new {
                if !self.model.iter().any(|m| m.id == n.id) { self.model.push(n) }
            }
        }
        let chosen = self.model.iter().find(|m| m.id == ui.get_chosen().id).unwrap_or_default();
        if ui.get_chosen() != chosen { ui.set_chosen(chosen) }
        ui.global::<Device>().set_clock_tile(self.tiles.borrow().iter().any(|t| t.app == start::CLOCK));
    }

    fn save(&self) {
        if let Err(e) = start::save_tiles(&self.tiles.borrow()) {
            eprintln!("azulejo-shell: {e}");
            self.say(&tr("The tiles couldn't be saved"), false);
        }
    }
    fn setting(&self, key: &str, value: serde_json::Value) {
        if let Err(e) = start::save(key, value) {
            eprintln!("azulejo-shell: {e}");
            self.say(&tr("The setting couldn't be saved"), false);
        }
    }

    fn pin(&self, id: &str, size: Size) {
        if self.tiles.borrow().iter().any(|t| t.app == id) { return }
        self.tiles.borrow_mut().push(Pinned { app: id.into(), size });
        self.say("", false); // an older "undo" is of no use now
        self.save();
        self.place();
    }
    fn unpin(&self, id: &str) {
        let Some(name) = self.apps.borrow().iter().find(|a| a.id == id).map(|a| a.name.clone()) else { return };
        *self.before.borrow_mut() = Some(self.tiles.borrow().clone());
        self.tiles.borrow_mut().retain(|t| t.app != id);
        self.save();
        self.place();
        self.say(&tr("{} is off Start").replace("{}", &name), true);
    }
    /// Among the tiles that show, `by` places on.
    fn shift(&self, id: &str, by: i32) {
        let there = self.there();
        let Some(i) = there.iter().position(|t| t.0.app == id) else { return };
        let Some((other, _)) = i.checked_add_signed(by as isize).and_then(|i| there.get(i)) else { return };
        let mut t = self.tiles.borrow_mut();
        let find = |t: &[Pinned], id: &str| t.iter().position(|t| t.app == id).unwrap();
        let (a, b) = (find(&t, id), find(&t, &other.app));
        t.swap(a, b);
        drop(t);
        self.save();
        self.place();
    }
    fn drag(&self, id: &str, x: f32, y: f32) {
        let mut there: Vec<_> = self.there().into_iter().map(|t| t.0).collect();
        let Some(i) = there.iter().position(|t| t.app == id) else { return };
        let was = there.clone();
        start::move_to(&mut there, i, x, y, &self.grid());
        if there == was { return }
        // Those that aren't installed go to the end.
        let mut tiles = self.tiles.borrow_mut();
        let absent: Vec<_> = tiles.iter().filter(|t| !there.contains(t)).cloned().collect();
        *tiles = [there, absent].concat();
        drop(tiles);
        self.place();
    }

    /// Turns one tile over, when that is worth it.
    fn turn(&self, tick: usize) {
        let ui = self.ui();
        if ui.get_locked() || ui.get_away() || ui.get_editing() || ui.get_page() != 0 || ui.get_panel() { return }
        let still = ui.global::<Theme>().get_reduced_motion() || ui.global::<Device>().get_battery_saver();
        let live: Vec<_> = (0..self.model.row_count()).filter(|&i| self.model.row_data(i).is_some_and(|t| t.live())).collect();
        // With less motion the news stays up.
        for i in live.iter().copied().filter(|i| still || Some(i) == live.get(tick % live.len().max(1))) {
            let mut t = self.model.row_data(i).unwrap();
            if t.picture.size().width > 0 {
                if !still { self.album.next(&t.id); self.place() }
                continue
            }
            if still && t.back { continue }
            t.back = !t.back;
            self.model.set_row_data(i, t);
        }
    }

    fn open(&self, id: &str) { self.open_with(id, None) }
    fn open_with(&self, id: &str, what: Option<&str>) {
        if id == start::CLOCK { return }
        if id == start::SETTINGS { return self.ui().invoke_settings("".into()) }
        self.ui().invoke_leave(); // moves while the app starts
        match launch(id, what, &mut self.running.borrow_mut()) {
            Ok(()) => {}
            Err(e) => {
                self.ui().invoke_arrive();
                eprintln!("azulejo-shell: {id}: {e}");
                self.say(&tr("The app didn't open"), false);
            }
        }
    }

    /// The panel, and what waits on the lock: how many, never what.
    fn panel(&self) {
        let (ui, apps, held, s) = (self.ui(), self.apps.borrow(), self.held.borrow(), self.system.borrow());
        let app = |h: &Held| apps.iter().find(|a| a.id == h.app_id || a.name == h.app);
        let name = |h: &Held| app(h).map_or(if h.app.is_empty() { tr("System") } else { h.app.clone() }, |a| a.name.clone());
        let icon = |h: &Held| app(h).map(|a| a.icon.clone()).unwrap_or_default();
        // By app, the one with the newest first.
        let mut notices: Vec<Notice> = Vec::new();
        for h in held.iter().rev() {
            let app: slint::SharedString = name(h).into();
            let after = notices.iter().rposition(|n| n.app == app);
            notices.insert(after.map_or(notices.len(), |i| i + 1), Notice {
                id: h.id as i32, first: after.is_none(), app, icon: icon(h), title: h.title.as_str().into(), text: h.text.as_str().into(), at: h.at.as_str().into(),
            });
        }
        put(ui.get_notices(), notices, |n| ui.set_notices(n));
        let mut waiting: Vec<_> = apps.iter().filter(|a| a.count > 0).map(|a| Waiting { id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone(), count: a.count }).collect();
        for h in held.iter() {
            match waiting.iter_mut().find(|w| w.name == name(h).as_str()) {
                Some(w) if app(h).is_some_and(|a| a.count > 0) => _ = w, // its own count has it
                Some(w) => w.count += 1,
                None => waiting.push(Waiting { id: app(h).map_or("", |a| &a.id).into(), name: name(h).into(), icon: icon(h), count: 1 }),
            }
        }
        if !ui.global::<Device>().get_show_waiting() { waiting.clear() }
        put(ui.get_waiting(), waiting, |w| ui.set_waiting(w));
        ui.global::<Device>().set_app_count(apps.iter().filter(|a| a.id != start::CLOCK).count() as i32);

        let battery = battery();
        let show_preview = ui.global::<Device>().get_show_lock_preview();
        let detail = if show_preview {
            if let Some(h) = held.last() {
                let body = if !h.title.is_empty() { h.title.as_str() } else { h.text.as_str() };
                if body.is_empty() { name(h) } else { format!("{}: {body}", name(h)) }
            } else if let Some(a) = apps.iter().find(|a| a.count > 0 && !a.title.is_empty()) {
                format!("{}: {}", a.name, a.title)
            } else if battery.0 >= 0 && battery.1 {
                tr("Charging, {}%").replace("{}", &battery.0.to_string())
            } else if (0..=15).contains(&battery.0) {
                tr("Battery low, {}%").replace("{}", &battery.0.to_string())
            } else {
                String::new()
            }
        } else if battery.0 >= 0 && battery.1 {
            tr("Charging, {}%").replace("{}", &battery.0.to_string())
        } else if (0..=15).contains(&battery.0) {
            tr("Battery low, {}%").replace("{}", &battery.0.to_string())
        } else {
            String::new()
        };
        if ui.get_lock_detail().as_str() != detail { ui.set_lock_detail(detail.into()) }

        let status = settings::status(&s, battery);
        if ui.get_status() != status { ui.set_status(status) }
        settings::show(&ui, &s, battery);
        ui.set_has_light(s.light.is_some());
        let pic = ui.global::<Pics>();
        let switch = |id: &str, name: String, icon, on| Switch { id: id.into(), name: name.into(), icon, on };
        let mut all = Vec::new();
        if let Some(on) = s.wifi { all.push(switch("wifi", s.network().map_or("Wi-Fi".into(), |n| n.name.clone()), pic.get_wifi(), on)) }
        if let Some(on) = s.bluetooth { all.push(switch("bluetooth", "Bluetooth".into(), pic.get_bluetooth(), on)) }
        if let Some(on) = s.data { all.push(switch("data", tr("Mobile data"), pic.get_data(), on)) }
        if s.radios() { all.push(switch("plane", tr("Aeroplane mode"), pic.get_plane(), s.plane)) }
        all.push(switch("dark", tr("Dark"), pic.get_dark(), !ui.global::<Theme>().get_light()));
        // Among the first four, which always show.
        all.insert(all.len().min(3), switch("settings", tr("All settings"), ui.global::<Icons>().get_settings(), false));
        all.push(switch("quiet", tr("Quiet hours"), pic.get_notices(), ui.global::<Device>().get_quiet_hours()));
        all.push(switch("saver", tr("Battery saver"), pic.get_battery(), ui.global::<Device>().get_battery_saver()));
        if let Some(level) = s.light { all.push(switch("bright", tr("Brightness level"), pic.get_brightness(), level >= 0.55)) }
        all.push(switch("contrast", tr("High contrast"), pic.get_contrast(), ui.global::<Theme>().get_high_contrast()));
        all.push(switch("motion", tr("Less motion"), pic.get_motion(), ui.global::<Theme>().get_reduced_motion()));
        put(ui.get_switches(), all, |a| ui.set_switches(a));
    }

    fn ask(&self, job: system::Job) {
        if let Some(j) = &*self.jobs.borrow() { let _ = j.send(job); }
    }
    fn switch(&self, id: &str) {
        let mut s = self.system.borrow_mut();
        // Shown at once; what the system says after it is what stays.
        let flip = |v: &mut Option<bool>| { let on = !v.unwrap_or(false); *v = Some(on); on };
        let job = match id {
            "wifi" => system::Job::Wifi(flip(&mut s.wifi)),
            "data" => system::Job::Data(flip(&mut s.data)),
            "bluetooth" => system::Job::Bluetooth(flip(&mut s.bluetooth)),
            "plane" => { s.plane = !s.plane; system::Job::Plane(s.plane) }
            "bright" => {
                let next = match s.light.unwrap_or(0.5) { l if l < 0.4 => 0.6, l if l < 0.85 => 1.0, _ => 0.25 };
                s.light = Some(next);
                self.ui().set_light(next);
                system::Job::Light(next)
            }
            "quiet" => {
                drop(s);
                let on = !self.ui().global::<Device>().get_quiet_hours();
                self.ui().global::<Device>().set_quiet_hours(on);
                self.setting("quietHours", on.into());
                return self.panel();
            }
            "saver" => {
                drop(s);
                let on = !self.ui().global::<Device>().get_battery_saver();
                self.ui().global::<Device>().set_battery_saver(on);
                self.setting("batterySaver", on.into());
                return self.panel();
            }
            "contrast" => {
                drop(s);
                let on = !self.ui().global::<Theme>().get_high_contrast();
                self.ui().global::<Theme>().set_high_contrast(on);
                self.setting("highContrast", on.into());
                return self.panel();
            }
            "motion" => {
                drop(s);
                let on = !self.ui().global::<Theme>().get_reduced_motion();
                self.ui().global::<Theme>().set_reduced_motion(on);
                self.setting("reducedMotion", on.into());
                return self.panel();
            }
            _ => {
                drop(s);
                let light = !self.ui().global::<Theme>().get_light();
                return self.light(light);
            }
        };
        drop(s);
        self.ask(job);
        self.panel();
    }
    fn light(&self, on: bool) {
        self.ui().global::<Theme>().set_light(on);
        self.setting("light", on.into());
        self.panel();
    }

    fn notice(&self, h: Held) {
        let mut held = self.held.borrow_mut();
        held.retain(|o| o.id != h.id);
        if held.len() >= MOST_HELD { held.remove(0); }
        let id = h.id as i32;
        held.push(h);
        drop(held);
        self.panel();
        let ui = self.ui();
        if ui.get_locked() || ui.get_panel() || !ui.global::<Device>().get_show_banners() || ui.global::<Device>().get_quiet_hours() { return }
        if let Some(mut n) = ui.get_notices().iter().find(|n| n.id == id) {
            n.text = n.text.replace('\n', " ").into();
            ui.set_banner(n)
        }
    }
    fn dismiss(&self, id: Option<u32>, _by_user: bool) {
        let gone: Vec<u32> = self.held.borrow().iter().map(|h| h.id).filter(|i| id.is_none_or(|id| id == *i)).collect();
        self.held.borrow_mut().retain(|h| !gone.contains(&h.id));
        if gone.contains(&(self.ui().get_banner().id as u32)) { self.ui().set_banner(Notice::default()) }
        #[cfg(target_os = "linux")]
        if let Some(n) = &*self.notices.borrow() { gone.iter().for_each(|i| n.closed(*i, _by_user)) }
        self.panel();
    }
    fn open_notice(&self, id: u32) {
        let Some(h) = self.held.borrow().iter().find(|h| h.id == id).cloned() else { return };
        #[cfg(target_os = "linux")]
        if let (true, Some(n)) = (h.tap, &*self.notices.borrow()) { n.tapped(id) }
        self.dismiss(Some(id), true);
        let app = self.apps.borrow().iter().find(|a| a.id == h.app_id || a.name == h.app).map(|a| a.id.clone());
        if let Some(app) = app { self.open(&app) }
    }

    /// Text of another size, and the tiles that go with it.
    fn scale(&self, step: i32) {
        let (ui, step) = (self.ui(), step.clamp(0, SCALES.len() as i32 - 1));
        let to = SCALES[step as usize];
        ui.global::<Device>().set_scale(step);
        ui.global::<Theme>().set_text_scale(to);
        self.setting("textScale", (to as f64).into());
        self.large();
    }
    /// Large text always has large tiles.
    fn large(&self) {
        let ui = self.ui();
        let theme = ui.global::<Theme>();
        theme.set_large_tiles(start::setting("largeTiles") == true || theme.get_text_scale() >= 1.5);
        self.place();
    }

    fn zones(&self, search: &str) {
        let zones = self.zones.borrow();
        if zones.is_empty() { self.ask(system::Job::Zones) }
        let found = zones.iter().filter(|z| start::matches(&z.replace(['/', '_'], " "), search)).map(|z| z.as_str().into()).collect();
        put(self.ui().global::<Device>().get_zones(), found, |z| self.ui().global::<Device>().set_zones(z));
    }

    fn join(&self, password: &str) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        let name = d.get_net().name.to_string();
        let Some(security) = self.system.borrow().networks.iter().find(|n| n.name == name).map(|n| n.security) else {
            d.set_refused(true);
            return;
        };
        d.set_refused(false);
        // A way in that is kept needs none; one that can't be right isn't tried.
        if !(password.is_empty() && d.get_net().saved) && !security.accepts(password) { return d.set_refused(true) }
        d.set_joining(true);
        *self.joining.borrow_mut() = name.clone();
        self.ask(system::Job::Join(system::wifi::Way { name, security, password: password.into() }));
    }
    fn joined(&self, on: bool) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        d.set_joining(false);
        if !on {
            if d.get_net().name == self.joining.borrow().as_str() { d.set_refused(true) }
            else { self.say(&tr("The phone couldn't join {}").replace("{}", &self.joining.borrow()), false) }
        }
        self.ask(system::Job::Read);
    }

    /// What the thread beside the window has to say.
    fn heard(&self, e: system::Event) {
        match e {
            system::Event::State(state) => {
                let ui = self.ui();
                if let Some(l) = state.light { if (ui.get_light() - l).abs() > 0.02 { ui.set_light(l) } }
                *self.system.borrow_mut() = state;
                self.panel();
                self.sims();
            }
            system::Event::Refused => self.say(&tr("The phone didn't accept that change"), false),
            system::Event::Joined => self.joined(true),
            system::Event::NotJoined => self.joined(false),
            system::Event::Zones(zones) => {
                *self.zones.borrow_mut() = zones;
                if !self.zones.borrow().is_empty() { self.zones("") }
            }
        }
    }

    /// Five wrong ones, then a wait that doubles each time.
    fn answered(&self, right: bool) {
        let ui = self.ui();
        ui.set_checking(false);
        ui.set_pin("".into());
        ui.set_wrong(!right);
        if right {
            self.tries.set(0);
            let after = ui.get_after();
            ui.set_after("".into());
            ui.set_locked(false);
            self.sims_soon();
            if !after.is_empty() { self.open(&after) }
            return;
        }
        self.tries.set(self.tries.get() + 1);
        if self.tries.get() >= 5 { ui.set_seconds(30 << (self.tries.get() - 5).min(7)) }
    }
}

/// Opens an app, or shows it again when it's still open. With something to
/// show it starts again, as it reads that when it starts.
fn launch(id: &str, what: Option<&str>, open: &mut HashMap<String, Child>) -> io::Result<()> {
    if let Some(c) = open.get_mut(id) {
        if what.is_none() && c.try_wait()?.is_none() && focus(id) {
            return Ok(());
        }
    }
    let (m, dir) = packages::installed().remove(packages::canonical_id(id)).ok_or(io::ErrorKind::NotFound)?;
    if let Some(mut old) = open.insert(id.into(), Command::new(dir.join("bin").join(&m.exec)).args(what).stdin(Stdio::null()).spawn()?) {
        let _ = old.kill();
        let _ = old.wait();
    }
    Ok(())
}

impl TileData {
    /// Has something to turn to: its news, or another picture.
    fn live(&self) -> bool { (self.size == 1 && !self.title.is_empty()) || (self.size > 0 && self.picture.size().width > 0) }
}

/// Turns the live tiles over, one at a time: each shows a face for 6 to 10 s.
fn flip(s: std::rc::Weak<Shell>, tick: usize) {
    let Some(shell) = s.upgrade() else { return };
    let live = shell.model.iter().filter(TileData::live).count().max(1) as u64;
    let some = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_micros() as u64 % 4000);
    Timer::single_shot(Duration::from_millis(((6000 + some) / live).max(1000)), move || {
        if let Some(shell) = s.upgrade() { shell.turn(tick) }
        flip(s, tick + 1)
    });
}

/// Puts a notification on the panel, as the bus does.
pub fn notify(ui: &MainWindow, h: Held) { with(ui, |s| s.notice(h)) }

thread_local! { static SHELL: RefCell<Option<Rc<Shell>>> = const { RefCell::new(None) }; }
/// For what comes from other threads: the shell belongs to the window's.
fn with(_ui: &MainWindow, f: impl FnOnce(&Shell)) {
    if let Some(s) = SHELL.with(|s| s.borrow().clone()) { f(&s) }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let theme = ui.global::<Theme>();
    let device = ui.global::<Device>();
    settings::show_phone(&ui);
    device.set_language(azulejo::lang::locale().starts_with("pt") as i32);
    device.set_scale(SCALES.iter().rposition(|s| *s <= theme.get_text_scale()).unwrap_or(0) as i32);
    device.set_show_waiting(start::setting("showWaiting") != false);
    device.set_tile_opacity(start::setting("tileOpacity").as_f64().unwrap_or(0.8).clamp(0., 1.) as f32);
    device.set_show_banners(start::setting("showBanners") != false);
    device.set_show_lock_preview(start::setting("showLockPreview") == true);
    device.set_hide_pin_keys(start::setting("hidePinKeys") == true);
    device.set_quiet_hours(start::setting("quietHours") == true);
    device.set_battery_saver(start::setting("batterySaver") == true);
    device.set_screen_off(start::setting("screenOff").as_u64().unwrap_or(60) as i32);
    ui.set_emergency_text(azulejo::phone::emergency_text().into());

    let apps = shown(&mut HashMap::new());
    let s = Rc::new(Shell {
        ui: ui.as_weak(),
        icons: Default::default(),
        tiles: RefCell::new(start::load(&apps.iter().map(|a| a.id.clone()).filter(|a| a != start::CLOCK).collect::<Vec<_>>())),
        apps: RefCell::new(apps),
        before: Default::default(),
        model: Default::default(),
        running: Default::default(),
        held: Default::default(),
        system: Default::default(),
        jobs: Default::default(),
        joining: Default::default(),
        zones: Default::default(),
        tries: Cell::new(0),
        album: behind::Album::new(ui.as_weak()),
        asking: Default::default(),
        #[cfg(target_os = "linux")]
        notices: Default::default(),
    });
    SHELL.with(|h| *h.borrow_mut() = Some(s.clone()));
    ui.set_tiles(s.model.clone().into());
    s.large();
    s.refresh();

    let weak = ui.as_weak();
    *s.jobs.borrow_mut() = Some(system::start(move |e| { let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| s.heard(e))); }));
    #[cfg(target_os = "linux")]
    {
        let weak = ui.as_weak();
        thread::spawn(move || {
            let to = weak.clone();
            let n = notices::Notices::start(move |e| {
                let _ = to.upgrade_in_event_loop(move |ui| with(&ui, |s| match e {
                    notices::Event::New { id, app, app_id, title, text, tap } => s.notice(Held { id, app, app_id, title, text, tap, at: chrono::Local::now().format("%H:%M").to_string() }),
                    notices::Event::Gone(id) => s.dismiss(Some(id), false),
                }));
            });
            match n {
                Ok(n) => { let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| *s.notices.borrow_mut() = Some(n))); }
                Err(e) => eprintln!("azulejo-shell: no notifications: {e}"),
            }
        });
    }

    let every = |ms: u64, f: Box<dyn Fn(&Shell)>| {
        let (timer, weak) = (Timer::default(), Rc::downgrade(&s));
        timer.start(TimerMode::Repeated, Duration::from_millis(ms), move || if let Some(s) = weak.upgrade() { f(&s) });
        timer
    };
    flip(Rc::downgrade(&s), 0);
    let timers = [
        every(2000, Box::new(|s| s.refresh())),
        every(1000, Box::new(|s| {
            let ui = s.ui();
            if ui.get_seconds() > 0 { ui.set_seconds(ui.get_seconds() - 1); if ui.get_seconds() == 0 { ui.set_wrong(false) } }
        })),
    ];

    // Each asks the shell for one thing.
    macro_rules! on { ($event:ident, |$s:ident $(, $a:ident)*| $do:expr) => { ui.$event({ let $s = s.clone(); move |$($a),*| { $do; } }) } }
    ui.on_launch({
        let s = s.clone();
        move |id| {
            let _keep = &timers; // they run as long as the window
            s.open(&id)
        }
    });
    on!(on_choose, |s, id| { let t = s.model.iter().find(|m| m.id == id).unwrap_or_default(); s.ui().set_chosen(t) });
    on!(on_drag, |s, id, x, y| s.drag(&id, x, y));
    on!(on_drop, |s| { s.save(); s.place() });
    on!(on_resize, |s| {
        let id = s.ui().get_chosen().id;
        if let Some(t) = s.tiles.borrow_mut().iter_mut().find(|t| t.app == id.as_str()) { t.size = t.size.next() }
        s.save();
        s.place()
    });
    on!(on_unpin, |s, id| s.unpin(&id));
    on!(on_pin_tile, |s, id| { s.pin(&id, Size::Medium); let name = s.ui().get_menu_name(); s.say(&tr("{} is on Start").replace("{}", &name), false) });
    on!(on_undo, |s| if let Some(t) = s.before.borrow_mut().take() { *s.tiles.borrow_mut() = t; s.save(); s.place() });
    on!(on_shift, |s, id, by| s.shift(&id, by));
    on!(on_searched, |s, _text| s.list());
    on!(on_enter, |s| { let first = s.ui().get_rows().iter().find(|r| !r.id.is_empty()); if let Some(r) = first { s.open(&r.id) } });
    on!(on_open_menu, |s, id| {
        let ui = s.ui();
        if let Some(a) = s.apps.borrow().iter().find(|a| a.id == id.as_str()) {
            ui.set_menu_name(a.name.as_str().into());
            ui.set_menu_own(a.own);
            ui.set_menu_pinned(s.tiles.borrow().iter().any(|t| t.app == a.id));
            ui.set_menu_app(id);
        }
    });
    on!(on_uninstall, |s, id| {
        if let Err(e) = packages::remove(&id) {
            eprintln!("azulejo-shell: {id}: {e}");
            s.say(&tr("The app couldn't be uninstalled"), false);
        }
        s.refresh()
    });
    on!(on_open_notice, |s, id| s.open_notice(id as u32));
    on!(on_dismiss, |s, id| s.dismiss(Some(id as u32), true));
    on!(on_clear_notices, |s| s.dismiss(None, true));
    on!(on_toggle, |s, id| s.switch(&id));
    on!(on_lighten, |s, to| s.ask(system::Job::Light(to)));
    on!(on_erase, |s| { let mut p = s.ui().get_pin().to_string(); p.pop(); s.ui().set_pin(p.into()) });
    on!(on_try, |s, pin| {
        let (ui, pin) = (s.ui(), pin.to_string());
        ui.set_checking(true);
        ui.set_wrong(false);
        let back = ui.as_weak();
        thread::spawn(move || {
            let right = right_pin(&pin);
            if !right { thread::sleep(Duration::from_secs(1)) } // slows guessing
            let _ = back.upgrade_in_event_loop(move |ui| with(&ui, |s| s.answered(right)));
        })
    });
    on!(on_sim_digit, |s, d| s.sim_digit(&d));
    on!(on_sim_erase, |s, all| s.sim_erase(all));
    on!(on_sim_ok, |s, sure| s.try_sim(sure));
    on!(on_sim_unsure, |s| s.sim_unsure());
    on!(on_sim_skip, |s| s.skip_sim());
    on!(on_sim_first, |s| s.open_first_sim());
    on!(on_power, |s, what| {
        let done = Command::new(std::env::var("AZULEJO_SYSTEMCTL").unwrap_or_else(|_| "systemctl".into())).arg(what.as_str()).stdin(Stdio::null()).status();
        if !done.is_ok_and(|d| d.success()) { s.say(&tr("The phone didn't accept that"), false) }
    });
    connect_settings(&ui, &s);
    Ok(ui)
}

/// Each control of the settings.
fn connect_settings(ui: &MainWindow, s: &Rc<Shell>) {
    let d = ui.global::<Device>();
    macro_rules! on { ($event:ident, |$s:ident $(, $a:ident)*| $do:expr) => { d.$event({ let $s = s.clone(); move |$($a),*| { $do; } }) } }
    d.on_matches(|text, search| start::matches(&text, &search));
    on!(on_toggle, |s, id| s.switch(&id));
    on!(on_opened, |s, page| if page == "wifi" { s.ask(system::Job::Scan) });
    on!(on_join, |s, password| s.join(&password));
    on!(on_forget, |s| s.ask(system::Job::Forget(s.ui().global::<Device>().get_net().name.into())));
    on!(on_auto, |s, on| s.ask(system::Job::AutoTime(on)));
    on!(on_find_zone, |s, text| s.zones(&text));
    on!(on_pick_zone, |s, zone| s.ask(system::Job::Zone(zone.into())));
    on!(on_set_scale, |s, step| s.scale(step));
    on!(on_set_screen_off, |s, secs| {
        s.ui().global::<Device>().set_screen_off(secs);
        s.setting("screenOff", secs.into());
        let _ = Command::new(std::env::var("AZULEJO_POWER_CMD").unwrap_or_else(|_| "azulejo-power".into()))
            .arg("settings").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
    on!(on_contrast, |s, on| { s.ui().global::<Theme>().set_high_contrast(on); s.setting("highContrast", on.into()) });
    on!(on_still, |s, on| { s.ui().global::<Theme>().set_reduced_motion(on); s.setting("reducedMotion", on.into()) });
    on!(on_light, |s, on| s.light(on));
    on!(on_colour, |s, i| {
        let ui = s.ui();
        let theme = ui.global::<Theme>();
        if let Some(c) = theme.get_accents().row_data(i as usize) {
            theme.set_accent(c);
            s.setting("accent", format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue()).into())
        }
    });
    on!(on_open_sim, |s, i| s.open_sim(i as usize));
    on!(on_find_pictures, |s| s.find_pictures());
    on!(on_want_picture, |s, i| s.want_picture(i));
    on!(on_use_picture, |s, lock, i| s.use_picture(lock, i));
    on!(on_no_picture, |s, lock| s.no_picture(lock));
    on!(on_see_through, |s, to| { s.ui().global::<Device>().set_tile_opacity(to); s.setting("tileOpacity", ((to * 5.).round() as f64 / 5.).into()) });
    on!(on_large, |s, on| { s.setting("largeTiles", on.into()); s.large() });
    on!(on_clock, |s, on| if on { s.pin(start::CLOCK, Size::Wide) } else { s.unpin(start::CLOCK) });
    on!(on_waiting, |s, on| { s.ui().global::<Device>().set_show_waiting(on); s.setting("showWaiting", on.into()); s.panel() });
    on!(on_banners, |s, on| { s.ui().global::<Device>().set_show_banners(on); s.setting("showBanners", on.into()) });
    on!(on_lock_preview, |s, on| { s.ui().global::<Device>().set_show_lock_preview(on); s.setting("showLockPreview", on.into()); s.panel() });
    on!(on_hide_keys, |s, on| { s.ui().global::<Device>().set_hide_pin_keys(on); s.setting("hidePinKeys", on.into()) });
    on!(on_quiet, |s, on| { s.ui().global::<Device>().set_quiet_hours(on); s.setting("quietHours", on.into()); s.panel() });
    on!(on_saver, |s, on| { s.ui().global::<Device>().set_battery_saver(on); s.setting("batterySaver", on.into()); s.panel() });
    on!(on_speak, |s, i| {
        let (ui, l) = (s.ui(), LANGUAGES[(i as usize).min(LANGUAGES.len() - 1)]);
        if let Err(e) = paths::write_atomic(&language_file(), l) { eprintln!("azulejo-shell: {e}") }
        std::env::set_var("LANG", l); // for the apps opened from now on
        azulejo::lang::set(l);
        azulejo::prepare!(ui);
        ui.set_emergency_text(azulejo::phone::emergency_text().into());
        ui.global::<Device>().set_language(i);
        s.refresh()
    });
}
