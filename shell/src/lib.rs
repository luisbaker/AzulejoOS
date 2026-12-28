// SPDX-License-Identifier: MIT
//! The start screen, with the lock over it.

mod behind;
mod bluetooth;
mod sound;
mod news;
#[cfg(target_os = "linux")]
mod notices;
mod ring;
pub mod permissions;
mod settings;
mod sim;
mod start;
mod system;

use std::{cell::{Cell, RefCell}, collections::HashMap, fs, io::{self, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, rc::Rc, sync::mpsc, thread, time::{Duration, Instant}};

use azulejo::{packages, paths, tr};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use news::Held;
use start::{Grid, Pinned, Size};
use system::modem::Choice;

slint::include_modules!();

pub const ID: &str = "azulejo.start";
/// The sizes of text, as the settings have them.
const SCALES: [f32; 6] = [1., 1.15, 1.3, 1.5, 1.75, 2.];
const LANGUAGES: [&str; 10] = [
    "en_US.UTF-8",
    "zh_CN.UTF-8",
    "hi_IN.UTF-8",
    "es_ES.UTF-8",
    "fr_FR.UTF-8",
    "ar_SA.UTF-8",
    "bn_BD.UTF-8",
    "pt_PT.UTF-8",
    "ru_RU.UTF-8",
    "id_ID.UTF-8",
];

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
    if word == "lock" || word == "glance" {
        ui.set_power_menu(false);
        ui.set_power_after_unlock("".into());
        ui.set_pin("".into());
        ui.set_wrong(false);
        ui.set_asking(false);
        ui.set_glance(word == "glance");
        ui.set_locked(true);
    } else if word == "power-menu" {
        ui.invoke_arrive();
        ui.invoke_open_power_menu();
    } else if word == "search" {
        ui.invoke_arrive();
        if !ui.get_locked() { ui.invoke_search_apps() }
    } else if word == "panel" {
        // From the status bar over an app.
        ui.invoke_arrive();
        if !ui.get_locked() { ui.invoke_close_all(); ui.set_panel(true) }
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

/// Battery level, charging state, and optional health/life details from sysfs.
#[derive(Clone, Debug, PartialEq)]
pub struct BatteryInfo {
    pub level: i32,
    pub charging: bool,
    pub health: String,
    pub cycles: String,
    pub temp: String,
    pub remaining: String,
}
impl Default for BatteryInfo {
    fn default() -> Self { Self { level: -1, charging: false, health: String::new(), cycles: String::new(), temp: String::new(), remaining: String::new() } }
}

fn battery() -> BatteryInfo {
    let read = |d: &Path, f: &str| fs::read_to_string(d.join(f)).unwrap_or_default().trim().to_string();
    let num = |d: &Path, f: &str| read(d, f).parse::<i64>().ok();
    for d in fs::read_dir(std::env::var("AZULEJO_POWER").unwrap_or_else(|_| "/sys/class/power_supply".into())).into_iter().flatten().flatten().map(|d| d.path()) {
        let level = read(&d, "capacity");
        if let ("Battery", Ok(level)) = (read(&d, "type").as_str(), level.parse()) {
            let charging = read(&d, "status") == "Charging";
            let full = num(&d, "charge_full").or_else(|| num(&d, "energy_full"));
            let design = num(&d, "charge_full_design").or_else(|| num(&d, "energy_full_design"));
            let health = match (full, design) {
                (Some(f), Some(des)) if f > 0 && des > 0 => format!("{}%", (f * 100 / des).clamp(1, 100)),
                _ => {
                    let h = read(&d, "health");
                    if h.is_empty() { String::new() } else { h }
                }
            };
            let cycles = num(&d, "cycle_count").filter(|&c| c > 0).map(|c| c.to_string()).unwrap_or_default();
            let temp = num(&d, "temp").map(|t| format!("{} °C", t / 10)).unwrap_or_default();
            let now = num(&d, "charge_now").or_else(|| num(&d, "energy_now"));
            let rate = num(&d, "current_now").or_else(|| num(&d, "power_now")).map(i64::abs).filter(|&r| r > 0);
            let remaining = match (now, full, rate) {
                (Some(n), Some(f), Some(r)) if charging && f > n => format_mins(((f - n) * 60 / r).clamp(1, 24 * 60)),
                (Some(n), _, Some(r)) if !charging && n > 0 => format_mins((n * 60 / r).clamp(1, 99 * 60)),
                _ => String::new(),
            };
            return BatteryInfo { level, charging, health, cycles, temp, remaining };
        }
    }
    BatteryInfo::default()
}

fn format_mins(mins: i64) -> String {
    let (h, m) = (mins / 60, mins % 60);
    if h == 0 { format!("{m} min") } else if m == 0 { format!("{h} h") } else { format!("{h} h {m} min") }
}

fn torch_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AZULEJO_TORCH") { return Some(PathBuf::from(p)) }
    fs::read_dir("/sys/class/leds").ok()?.flatten().map(|d| d.path())
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains("torch") || n.contains("flash")))
        .map(|p| p.join("brightness"))
}
fn torch_on() -> bool {
    torch_path().and_then(|p| fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<u32>().ok()).is_some_and(|v| v > 0)
}
fn toggle_torch() -> bool {
    let Some(p) = torch_path() else { return false };
    let next = if torch_on() { "0" } else { "1" };
    fs::write(p, next).is_ok()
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
struct Shown { id: String, name: String, icon: slint::Image, own: bool, recent: bool, count: i32, title: String, body: String, pictures: Vec<PathBuf> }

fn picture(svg: &'static [u8]) -> slint::Image { slint::Image::load_from_svg_data(svg).unwrap_or_default() }

fn shown(icons: &mut HashMap<PathBuf, slint::Image>) -> Vec<Shown> {
    let three_days = Duration::from_secs(3 * 24 * 3600);
    let mut apps: Vec<_> = packages::installed().into_iter().map(|(id, (m, dir))| {
        let live: serde_json::Value = fs::read_to_string(azulejo::Tile::new(&id).path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let text = |k: &str| live[k].as_str().unwrap_or("").to_string();
        let icon = dir.join(&m.icon);
        let own = dir.starts_with(paths::apps());
        let recent = own && fs::metadata(dir.join("azulejo.json"))
            .and_then(|md| md.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_none_or(|age| age <= three_days);
        Shown {
            name: m.local_name().into(),
            icon: icons.entry(icon.clone()).or_insert_with(|| slint::Image::load_from_path(&icon).unwrap_or_default()).clone(),
            own, recent,
            count: live["count"].as_i64().unwrap_or(0).clamp(0, 999) as i32,
            title: text("title"), body: text("body"),
            pictures: live["pictures"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(PathBuf::from)).take(5).collect(),
            id,
        }
    }).collect();
    let part = |id: &str, name: String, svg| Shown {
        id: id.into(), name, own: false, recent: false, count: 0, title: String::new(), body: String::new(), pictures: Vec::new(),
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
        out.push(AppRow { id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone(), recent: a.recent, ..Default::default() });
    }
    out
}

/// Who sends what no app sends.
const SYSTEM: &str = "system";
/// The number the screen has for a notification; 0 is none.
fn notice_of(id: u64) -> i32 { (id % i32::MAX as u64) as i32 + 1 }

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
    news: news::News,
    bluetooth: Cell<Option<bool>>,
    sound: std::sync::mpsc::Sender<serde_json::Value>,
    volume_keys: Cell<Option<u64>>,
    system: RefCell<system::State>,
    jobs: RefCell<Option<mpsc::Sender<system::Job>>>,
    light_tx: RefCell<Option<mpsc::Sender<f32>>>,
    light_dragging: Cell<bool>,
    light_set_at: Cell<Option<Instant>>,
    /// The Wi-Fi network that is being joined.
    joining: RefCell<String>,
    zones: RefCell<Vec<String>>,
    tries: Cell<u32>,
    album: behind::Album,
    asking: sim::Asking,
    rings: ring::Rings,
    /// The app that was opened last.
    last: RefCell<Option<String>>,
    /// Keeps texts and missed calls, and tells of them, while their apps are closed.
    _phone: Option<azulejo::Phone>,
    asks: permissions::Asks,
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
    fn grid(&self) -> Grid {
        let ui = self.ui();
        Grid::with_density(ui.global::<Theme>().get_large_tiles(), ui.global::<Device>().get_more_tiles(), 480.)
    }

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
        self.limits();
        self.show_ask();
        self.not_opened();
    }

    /// The app list and its letters.
    fn list(&self) {
        let (ui, apps) = (self.ui(), self.apps.borrow());
        put(ui.get_rows(), rows(&apps, &ui.get_search()), |r| ui.set_rows(r));
        let recent: Vec<AppRow> = apps.iter().filter(|a| a.recent).map(|a| AppRow {
            id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone(), recent: true, ..Default::default()
        }).collect();
        put(ui.get_recent(), recent, |r| ui.set_recent(r));
        let all = rows(&apps, "");
        let letters = start::letters().map(|l| {
            let l: slint::SharedString = l.to_string().into();
            let row = all.iter().position(|r| r.letter == l).map_or(-1, |i| i as i32);
            Letter { letter: l, row }
        }).collect();
        put(ui.get_letters(), letters, |l| ui.set_letters(l));
    }

    /// The pinned apps (and folders) that are installed; one that isn't keeps its place in
    /// the file, for when it is back.
    fn there(&self) -> Vec<(Pinned, Shown)> {
        let apps = self.apps.borrow();
        self.tiles.borrow().iter().filter_map(|t| {
            if t.is_folder() {
                let kids: Vec<&Shown> = t.children.iter().filter_map(|cid| apps.iter().find(|a| &a.id == cid)).collect();
                if kids.is_empty() { return None }
                let count = kids.iter().map(|k| k.count.max(self.news_of(k).0)).sum::<i32>().clamp(0, 999);
                let name = if t.folder_name.is_empty() { tr("Folder") } else { t.folder_name.clone() };
                Some((t.clone(), Shown {
                    id: t.app.clone(), name, icon: kids[0].icon.clone(), own: false, recent: false, count,
                    title: String::new(), body: String::new(), pictures: Vec::new(),
                }))
            } else {
                let mut app = apps.iter().find(|a| a.id == t.app)?.clone();
                let (count, last) = self.news_of(&app);
                app.count = app.count.max(count.min(999));
                // An app with nothing of its own to say shows the newest.
                if let (true, Some(h)) = (app.title.is_empty() && app.pictures.is_empty(), last) { (app.title, app.body) = (h.title, h.text) }
                Some((t.clone(), app))
            }
        }).collect()
    }

    /// Puts each tile in its place. A tile that is there is moved, not made
    /// again, so it glides.
    fn place(&self) {
        let (ui, there) = (self.ui(), self.there());
        let (mut at, mut end) = start::places(&there.iter().map(|t| t.0.size).collect::<Vec<_>>(), &self.grid());
        let apps = self.apps.borrow();
        let open_id = ui.get_open_folder().to_string();
        let mut drawer_y = 0f32;
        let mut drawer_h = 0f32;
        let mut drawer_items: Vec<FolderItem> = Vec::new();
        if !open_id.is_empty() {
            if let Some(idx) = there.iter().position(|(t, _)| t.app == open_id && t.is_folder()) {
                let folder = &there[idx].0;
                drawer_items = folder.children.iter().filter_map(|cid| apps.iter().find(|a| &a.id == cid)).map(|a| FolderItem {
                    id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone(), count: a.count.max(self.news_of(a).0),
                }).collect();
                let rows = ((drawer_items.len().max(1) + 3) / 4) as f32;
                drawer_y = at[idx].y + at[idx].h + 8.;
                drawer_h = 68. + rows * 114.;
                for p in &mut at {
                    if p.y >= drawer_y - 4. { p.y += drawer_h + 8.; }
                }
                end += drawer_h + 8.;
                ui.set_open_folder_name(folder.folder_name.as_str().into());
            } else {
                ui.set_open_folder("".into());
            }
        }
        ui.set_folder_drawer_y(drawer_y);
        ui.set_folder_drawer_h(drawer_h);
        put(ui.get_folder_items(), drawer_items, |i| ui.set_folder_items(i));
        ui.set_rows_end(end);
        let new: Vec<_> = there.into_iter().zip(at).map(|((t, a), p)| {
            let back = !t.is_folder() && self.model.iter().any(|m| m.id == a.id.as_str() && m.back) && t.size == Size::Medium && !a.title.is_empty();
            let (picture, last_picture, picture_no) = if t.is_folder() { (Default::default(), Default::default(), 0) } else { self.album.on_tile(&a.id, &a.pictures) };
            let folder_icons: Vec<slint::Image> = if t.is_folder() {
                t.children.iter().filter_map(|cid| apps.iter().find(|x| &x.id == cid).map(|x| x.icon.clone())).take(4).collect()
            } else {
                Vec::new()
            };
            TileData {
                picture, last_picture, picture_no,
                id: a.id.into(), name: a.name.into(), icon: a.icon, count: a.count, title: a.title.into(), body: a.body.into(),
                size: t.size as i32, x: p.x, y: p.y, w: p.w, h: p.h, back,
                is_folder: t.is_folder(),
                folder_icons: azulejo::list(folder_icons),
            }
        }).collect();
        drop(apps);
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
        self.tiles.borrow_mut().push(Pinned { app: id.into(), size, folder_name: String::new(), children: Vec::new() });
        self.say("", false); // an older "undo" is of no use now
        self.save();
        self.place();
    }
    fn group_tile(&self, id: &str) {
        if id == start::CLOCK { return }
        let mut tiles = self.tiles.borrow_mut();
        let Some(pos) = tiles.iter().position(|t| t.app == id && !t.is_folder()) else { return };
        let folder_id = if let Some(f) = tiles.iter_mut().find(|t| t.is_folder()) {
            if !f.children.iter().any(|c| c == id) { f.children.push(id.to_string()); }
            let fid = f.app.clone();
            tiles.remove(pos);
            fid
        } else {
            let partner = tiles.iter().enumerate().find(|(i, t)| *i != pos && !t.is_folder() && t.app != start::CLOCK).map(|(i, t)| (i, t.app.clone()));
            let Some((pidx, pid)) = partner else { return };
            let fid = format!("folder:{}", tiles.len() + 1);
            let new_folder = start::folder(&fid, "", vec![id.to_string(), pid]);
            tiles[pos] = new_folder;
            tiles.remove(pidx);
            fid
        };
        drop(tiles);
        self.ui().set_editing(false);
        self.ui().set_open_folder(folder_id.into());
        self.save();
        self.place();
    }
    fn toggle_folder(&self, id: &str) {
        let ui = self.ui();
        if ui.get_open_folder().as_str() == id { ui.set_open_folder("".into()); }
        else { ui.set_open_folder(id.into()); }
        self.place();
    }
    fn rename_folder(&self, id: &str, name: &str) {
        if let Some(f) = self.tiles.borrow_mut().iter_mut().find(|t| t.app == id && t.is_folder()) {
            f.folder_name = name.to_string();
        }
        self.save();
        self.place();
    }
    fn remove_from_folder(&self, folder_id: &str, app_id: &str) {
        let mut tiles = self.tiles.borrow_mut();
        let Some(idx) = tiles.iter().position(|t| t.app == folder_id && t.is_folder()) else { return };
        tiles[idx].children.retain(|c| c != app_id);
        let unwrapped = if tiles[idx].children.len() <= 1 {
            let only = tiles[idx].children.pop();
            if let Some(rem) = only {
                tiles[idx] = Pinned { app: rem, size: Size::Medium, folder_name: String::new(), children: Vec::new() };
            } else {
                tiles.remove(idx);
            }
            true
        } else { false };
        if !tiles.iter().any(|t| t.app == app_id) {
            let at = (idx + 1).min(tiles.len());
            tiles.insert(at, Pinned { app: app_id.into(), size: Size::Medium, folder_name: String::new(), children: Vec::new() });
        }
        drop(tiles);
        if unwrapped { self.ui().set_open_folder("".into()); }
        self.save();
        self.place();
    }
    fn refresh_tasks(&self) {
        let mut running = self.running.borrow_mut();
        running.retain(|_, c| c.try_wait().ok().flatten().is_none());
        let apps = self.apps.borrow();
        let cards: Vec<TaskCard> = running.keys().filter_map(|id| {
            let a = apps.iter().find(|a| &a.id == id)?;
            Some(TaskCard { id: a.id.as_str().into(), name: a.name.as_str().into(), icon: a.icon.clone() })
        }).collect();
        drop(running);
        put(self.ui().get_tasks(), cards, |t| self.ui().set_tasks(t));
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

    /// An installed app that couldn't be closed in, and so didn't start.
    fn not_opened(&self) {
        let mut running = self.running.borrow_mut();
        let failed: Vec<String> = running.iter_mut().filter_map(|(id, c)| {
            let ended = c.try_wait().ok().flatten()?;
            (ended.code() == Some(packages::NOT_STARTED)).then(|| id.clone())
        }).collect();
        for id in &failed { running.remove(id); }
        if !failed.is_empty() { self.ui().invoke_arrive(); self.say(&tr("The app didn't open"), false) }
    }

    fn open(&self, id: &str) { self.open_with(id, None) }
    fn open_with(&self, id: &str, what: Option<&str>) {
        if id == start::CLOCK { return }
        if id == start::SETTINGS { return self.ui().invoke_settings("".into()) }
        self.ui().invoke_leave(); // moves while the app starts
        match launch(id, what, &mut self.running.borrow_mut()) {
            Ok(()) => *self.last.borrow_mut() = Some(id.into()),
            Err(e) => {
                self.ui().invoke_arrive();
                eprintln!("azulejo-shell: {id}: {e}");
                self.say(&tr("The app didn't open"), false);
            }
        }
    }

    /// The panel, and what waits on the lock: how many, never what.
    fn panel(&self) {
        let (ui, apps, held, s) = (self.ui(), self.apps.borrow(), self.news.held.borrow(), self.system.borrow());
        let app = |h: &Held| apps.iter().find(|a| a.sent(h));
        let name = |h: &Held| app(h).map_or_else(|| Self::stranger(h), |a| a.name.clone());
        let icon = |h: &Held| app(h).map(|a| a.icon.clone()).unwrap_or_default();
        // By app, the one with the newest first.
        let mut notices: Vec<Notice> = Vec::new();
        for h in held.iter().rev() {
            let app: slint::SharedString = name(h).into();
            let after = notices.iter().rposition(|n| n.app == app);
            notices.insert(after.map_or(notices.len(), |i| i + 1), Notice {
                id: notice_of(h.id), first: after.is_none(), app, icon: icon(h), title: h.title.as_str().into(), text: h.text.as_str().into(), at: h.at.as_str().into(),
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

        let bat = battery();
        if ui.global::<Device>().get_auto_battery_saver() && bat.level >= 0 && bat.level <= 20 && !bat.charging && !ui.global::<Device>().get_battery_saver() {
            ui.global::<Device>().set_battery_saver(true);
        }
        let show_preview = ui.global::<Device>().get_show_lock_preview();
        let detail = if show_preview {
            if let Some(h) = held.last() {
                let body = if !h.title.is_empty() { h.title.as_str() } else { h.text.as_str() };
                if body.is_empty() || h.private { name(h) } else { format!("{}: {body}", name(h)) }
            } else if let Some(a) = apps.iter().find(|a| a.count > 0 && !a.title.is_empty()) {
                format!("{}: {}", a.name, a.title)
            } else if bat.level >= 0 && bat.charging {
                tr("Charging, {}%").replace("{}", &bat.level.to_string())
            } else if (0..=15).contains(&bat.level) {
                tr("Battery low, {}%").replace("{}", &bat.level.to_string())
            } else {
                String::new()
            }
        } else if bat.level >= 0 && bat.charging {
            tr("Charging, {}%").replace("{}", &bat.level.to_string())
        } else if (0..=15).contains(&bat.level) {
            tr("Battery low, {}%").replace("{}", &bat.level.to_string())
        } else {
            String::new()
        };
        if ui.get_lock_detail().as_str() != detail { ui.set_lock_detail(detail.into()) }

        let status = settings::status(&s, (bat.level, bat.charging));
        if ui.get_status() != status { ui.set_status(status) }
        settings::show(&ui, &s, &bat);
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
        if ui.global::<Device>().get_audio() { all.push(switch("silent", tr("Silent mode"), ui.global::<Icons>().get_speaker(), ui.global::<Device>().get_silent())) }
        all.push(switch("saver", tr("Battery saver"), pic.get_battery(), ui.global::<Device>().get_battery_saver()));
        if let Some(level) = s.light { all.push(switch("bright", tr("Brightness level"), pic.get_brightness(), level >= 0.55)) }
        all.push(switch("rotate", tr("Rotation lock"), pic.get_display(), ui.global::<Device>().get_rotation_lock()));
        all.push(switch("torch", tr("Flashlight"), pic.get_bolt(), torch_on()));
        all.push(switch("location", tr("Location"), pic.get_zone(), ui.global::<Device>().get_location_on()));
        all.push(switch("hotspot", tr("Hotspot"), pic.get_network(), false));
        all.push(switch("contrast", tr("High contrast"), pic.get_contrast(), ui.global::<Theme>().get_high_contrast()));
        all.push(switch("motion", tr("Less motion"), pic.get_motion(), ui.global::<Theme>().get_reduced_motion()));
        put(ui.get_switches(), all, |a| ui.set_switches(a));
    }

    fn ask(&self, job: system::Job) {
        if let Some(j) = &*self.jobs.borrow() { let _ = j.send(job); }
    }
    fn set_light(&self, to: f32) {
        let to = to.clamp(0.0, 1.0);
        self.light_set_at.set(Some(Instant::now()));
        self.system.borrow_mut().light = Some(to);
        if let Some(tx) = &*self.light_tx.borrow() { let _ = tx.send(to); }
    }
    fn choose_sim(&self, what: Choice) {
        if let Some(cell) = &mut self.system.borrow_mut().cell { cell.choose(what) }
        self.ask(system::Job::Sim(what));
        settings::show(&self.ui(), &self.system.borrow(), &battery());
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
                drop(s);
                self.ui().set_light(next);
                self.set_light(next);
                return self.panel();
            }
            "silent" => {
                drop(s);
                return self.silent(!self.ui().global::<Device>().get_silent());
            }
            "quiet" => {
                drop(s);
                return self.set_quiet(!self.ui().global::<Device>().get_quiet_hours());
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
            "rotate" => {
                drop(s);
                let on = !self.ui().global::<Device>().get_rotation_lock();
                self.ui().global::<Device>().set_rotation_lock(on);
                self.setting("rotationLock", on.into());
                return self.panel();
            }
            "location" => {
                drop(s);
                let on = !self.ui().global::<Device>().get_location_on();
                self.ui().global::<Device>().set_location_on(on);
                self.setting("locationOn", on.into());
                return self.panel();
            }
            "torch" => {
                drop(s);
                if !toggle_torch() { self.say(&tr("Flashlight isn't available on this phone yet"), false); }
                return self.panel();
            }
            "hotspot" => {
                drop(s);
                self.say(&tr("Mobile hotspot isn't working on this phone yet"), false);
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
            system::Event::State(mut state) => {
                let ui = self.ui();
                let lock_active = self.light_dragging.get()
                    || self.light_set_at.get().is_some_and(|t| t.elapsed() < Duration::from_millis(600));
                if lock_active {
                    if let Some(local) = self.system.borrow().light { state.light = Some(local); }
                } else if let Some(l) = state.light {
                    if (ui.get_light() - l).abs() > 0.02 { ui.set_light(l) }
                }
                *self.system.borrow_mut() = system::State { bluetooth: self.bluetooth.get(), ..state };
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
            let power = ui.get_power_after_unlock();
            ui.set_after("".into());
            ui.set_power_after_unlock("".into());
            ui.set_locked(false);
            self.show_ring();
            self.sims_soon();
            self.show_ask();
            if !power.is_empty() { ui.set_question(power); }
            else if !after.is_empty() { self.open(&after) }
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
    if let Some(mut old) = open.insert(id.into(), packages::command(packages::canonical_id(id), &m, &dir).args(what).stdin(Stdio::null()).spawn()?) {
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
    let lang_index = azulejo::lang::pick(&azulejo::lang::locale(), LANGUAGES.iter().map(|l| l.split('_').next().unwrap_or("")))
        .and_then(|code| LANGUAGES.iter().position(|l| l.starts_with(code)))
        .unwrap_or(0) as i32;
    device.set_language(lang_index);
    device.set_scale(SCALES.iter().rposition(|s| *s <= theme.get_text_scale()).unwrap_or(0) as i32);
    device.set_show_waiting(start::setting("showWaiting") != false);
    device.set_tile_opacity(start::setting("tileOpacity").as_f64().unwrap_or(0.8).clamp(0., 1.) as f32);
    device.set_show_banners(start::setting("showBanners") != false);
    device.set_show_lock_preview(start::setting("showLockPreview") == true);
    device.set_hide_pin_keys(start::setting("hidePinKeys") == true);
    device.set_quiet_hours(start::setting("quietHours") == true);
    device.set_battery_saver(start::setting("batterySaver") == true);
    device.set_auto_battery_saver(start::setting("autoBatterySaver") == true);
    device.set_more_tiles(start::setting("moreTiles") == true);
    device.set_glance_mode(start::setting("glanceMode").as_u64().unwrap_or(0).min(2) as i32);
    device.set_rotation_lock(start::setting("rotationLock") == true);
    device.set_location_on(start::setting("locationOn") == true);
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
        news: Default::default(),
        bluetooth: Default::default(),
        sound: sound::start(ui.as_weak()),
        volume_keys: Default::default(),
        system: Default::default(),
        jobs: Default::default(),
        light_tx: Default::default(),
        light_dragging: Cell::new(false),
        light_set_at: Cell::new(None),
        joining: Default::default(),
        zones: Default::default(),
        tries: Cell::new(0),
        album: behind::Album::new(ui.as_weak()),
        asking: Default::default(),
        rings: Default::default(),
        last: Default::default(),
        _phone: (!azulejo::simulated()).then(|| azulejo::Phone::start(false)),
        asks: Default::default(),
        #[cfg(target_os = "linux")]
        notices: Default::default(),
    });
    SHELL.with(|h| *h.borrow_mut() = Some(s.clone()));
    ui.set_tiles(s.model.clone().into());
    s.large();
    s.refresh();

    let weak = ui.as_weak();
    *s.jobs.borrow_mut() = Some(system::start(move |e| { let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| s.heard(e))); }));
    let weak = ui.as_weak();
    *s.light_tx.borrow_mut() = Some(system::start_light(move |e| { let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| s.heard(e))); }));
    #[cfg(target_os = "linux")]
    {
        let weak = ui.as_weak();
        thread::spawn(move || {
            let to = weak.clone();
            let n = notices::Notices::start(move |e| {
                let _ = to.upgrade_in_event_loop(move |ui| with(&ui, |s| match e {
                    notices::Event::New { id, tap } => { if tap { s.news.taps.borrow_mut().insert(id); } else { s.news.taps.borrow_mut().remove(&id); } }
                    notices::Event::Gone(id) => s.took_back(id),
                }));
            });
            match n {
                Ok(n) => { let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| *s.notices.borrow_mut() = Some(n))); }
                Err(e) => eprintln!("azulejo-shell: no notifications: {e}"),
            }
        });
    }

    ring::follow(&ui);
    news::follow(&ui);
    bluetooth::follow(&ui);
    sound::follow(&ui);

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
    on!(on_snooze_ring, |s| s.answer_ring(true));
    on!(on_stop_ring, |s| s.answer_ring(false));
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
    on!(on_group_tile, |s, id| s.group_tile(&id));
    on!(on_toggle_folder, |s, id| s.toggle_folder(&id));
    on!(on_rename_folder, |s, id, name| s.rename_folder(&id, &name));
    on!(on_remove_from_folder, |s, fid, aid| s.remove_from_folder(&fid, &aid));
    on!(on_open_switcher, |s| { s.refresh_tasks(); s.ui().set_switcher_open(true); });
    on!(on_focus_task, |s, id| s.open(&id));
    on!(on_close_task, |s, id| {
        if let Some(mut c) = s.running.borrow_mut().remove(id.as_str()) { let _ = c.kill(); let _ = c.wait(); }
        s.refresh_tasks();
    });
    on!(on_close_all_tasks, |s| {
        for (_, mut c) in s.running.borrow_mut().drain() { let _ = c.kill(); let _ = c.wait(); }
        s.refresh_tasks();
    });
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
    on!(on_open_notice, |s, id| s.open_notice(id));
    on!(on_dismiss, |s, id| s.dismiss(Some(id)));
    on!(on_clear_notices, |s| s.dismiss(None));
    on!(on_toggle, |s, id| s.switch(&id));
    on!(on_lighten, |s, to| s.set_light(to));
    on!(on_light_dragging, |s, on| {
        s.light_dragging.set(on);
        if !on { s.light_set_at.set(Some(Instant::now())); }
    });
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
        let ui = s.ui();
        if ui.get_locked() || ui.get_power_running() || !matches!(what.as_str(), "reboot" | "poweroff") { return; }
        ui.set_power_running(true);
        let theme = ui.global::<Theme>();
        let accent = theme.get_accent();
        let look = format!("#{:02X}{:02X}{:02X}{}", accent.red(), accent.green(), accent.blue(),
            if theme.get_reduced_motion() { " still" } else { "" });
        let before = if theme.get_reduced_motion() { 160 } else { 460 };
        let back = ui.as_weak();
        thread::spawn(move || {
            let mut splash = Command::new("azulejo-splash").args(["shutdown", &look])
                .stdin(Stdio::null()).spawn().ok();
            if let Some(window) = &mut splash {
                let until = Instant::now() + Duration::from_millis(before);
                while Instant::now() < until && window.try_wait().is_ok_and(|s| s.is_none()) {
                    thread::sleep(Duration::from_millis(12));
                }
            }
            let done = Command::new(std::env::var("AZULEJO_SYSTEMCTL").unwrap_or_else(|_| "systemctl".into()))
                .arg(what.as_str()).stdin(Stdio::null()).status();
            let accepted = done.is_ok_and(|d| d.success());
            if !accepted {
                if let Some(window) = &mut splash { let _ = window.kill(); }
            }
            if let Some(mut window) = splash { let _ = window.wait(); }
            let _ = back.upgrade_in_event_loop(move |ui| {
                ui.set_power_running(false);
                if !accepted { with(&ui, |s| s.say(&tr("The phone didn't accept that"), false)); }
            });
        });
    });
    connect_settings(&ui, &s);
    permissions::connect(&ui, &s);
    permissions::follow(&ui);
    Ok(ui)
}

/// Each control of the settings.
fn connect_settings(ui: &MainWindow, s: &Rc<Shell>) {
    let d = ui.global::<Device>();
    macro_rules! on { ($event:ident, |$s:ident $(, $a:ident)*| $do:expr) => { d.$event({ let $s = s.clone(); move |$($a),*| { $do; } }) } }
    d.on_matches(|text, search| start::matches(&text, &search));
    on!(on_toggle, |s, id| s.switch(&id));
    on!(on_opened, |s, page| match page.as_str() { "wifi" => s.ask(system::Job::Scan), "bluetooth" => s.search(), _ => {} });
    on!(on_set_volume, |s, of, to| s.volume(&of, to));
    on!(on_set_silent, |s, on| s.silent(on));
    on!(on_use_gadget, |s, what| s.gadget(&what));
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
    on!(on_use_sim, |s, i, on| s.choose_sim(Choice::On(i as usize, on)));
    on!(on_use_data_sim, |s, i| s.choose_sim(Choice::Internet(usize::try_from(i).ok())));
    on!(on_use_call_sim, |s, i| s.choose_sim(Choice::Calls(usize::try_from(i).ok())));
    on!(on_use_abroad, |s, on| s.choose_sim(Choice::Abroad(on)));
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
    on!(on_quiet, |s, on| s.set_quiet(on));
    on!(on_saver, |s, on| { s.ui().global::<Device>().set_battery_saver(on); s.setting("batterySaver", on.into()); s.panel() });
    on!(on_auto_saver, |s, on| { s.ui().global::<Device>().set_auto_battery_saver(on); s.setting("autoBatterySaver", on.into()); s.panel() });
    on!(on_more, |s, on| { s.ui().global::<Device>().set_more_tiles(on); s.setting("moreTiles", on.into()); s.place() });
    on!(on_set_glance, |s, mode| { let m = mode.clamp(0, 2); s.ui().global::<Device>().set_glance_mode(m); s.setting("glanceMode", m.into()) });
    on!(on_preview_glance, |s| { show(&s.ui(), "glance") });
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
