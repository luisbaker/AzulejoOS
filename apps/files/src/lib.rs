// SPDX-License-Identifier: MIT
//! The files app: what is in the user's folder, and never above it.

use std::{
    cell::RefCell, cmp::Reverse, fs, io, path::{Path, PathBuf}, process::Command, rc::Rc,
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex}, thread, time::UNIX_EPOCH,
};

use azulejo::{bytes, packages, paths, tr, Storage};
use slint::ComponentHandle;

pub mod work;
use work::Task;

slint::include_modules!();

const MOST_FOUND: usize = 200;
/// More of a text than anybody reads here.
const MOST_TEXT: u64 = 256 << 10;

#[derive(Clone)]
struct Item { path: PathBuf, name: String, folder: bool, size: u64, at: i64 }
impl Item {
    fn read(path: PathBuf) -> Option<Item> {
        // What a link shows, when it shows something.
        let m = fs::metadata(&path).or_else(|_| fs::symlink_metadata(&path)).ok()?;
        let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_millis() as i64);
        Some(Item { name: path.file_name()?.to_string_lossy().into_owned(), folder: m.is_dir(), size: m.len(), at, path })
    }
    fn kind(&self) -> Kind { if self.folder { Kind::Folder } else { kind(&self.path) } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Folder, Picture, Video, Music, Contact, Text, Other }

fn kind(path: &Path) -> Kind {
    let end = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    match end.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" => Kind::Picture,
        "mp4" | "mkv" | "webm" | "mov" | "3gp" => Kind::Video,
        "mp3" | "ogg" | "opus" | "flac" | "wav" | "m4a" => Kind::Music,
        "vcf" => Kind::Contact,
        "txt" | "md" | "log" | "csv" | "json" | "toml" | "ini" | "conf" => Kind::Text,
        _ => Kind::Other,
    }
}
impl Kind {
    fn text(self) -> String {
        match self {
            Kind::Folder => tr("Folder"), Kind::Picture => tr("Picture"), Kind::Video => tr("Video"), Kind::Music => tr("Music"),
            Kind::Contact => tr("Contact"), Kind::Text => tr("Text"), Kind::Other => tr("File"),
        }
    }
    /// The app that shows it, when it is on the phone.
    fn app(self) -> Option<&'static str> {
        let id = match self { Kind::Picture => "azulejo.photos", Kind::Contact => "azulejo.contacts", _ => return None };
        packages::installed().contains_key(id).then_some(id)
    }
}

/// The phone's own folders have a name in each language.
fn shown(home: &Path, path: &Path) -> String {
    if path == home { return tr("this phone") }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if path.parent() != Some(home) { return name.into() }
    match &*name {
        "Documents" => tr("Documents"), "Downloads" => tr("Downloads"), "Music" => tr("Music"),
        "Pictures" => tr("Pictures"), "Videos" => tr("Videos"), _ => name.into(),
    }
}

/// All there is and what is free, in bytes.
fn storage() -> Option<(u64, u64)> {
    let out = Command::new(std::env::var("AZULEJO_DF").unwrap_or_else(|_| "df".into())).args(["-B1", "--output=size,avail"]).arg(paths::home()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut n = text.lines().nth(1)?.split_whitespace().map(|n| n.parse().ok());
    Some((n.next()??, n.next()??))
}

struct Files {
    ui: slint::Weak<MainWindow>, storage: Storage, home: PathBuf, at: PathBuf,
    items: Vec<Item>, chosen: Vec<PathBuf>,
    /// What waits for a place, and whether it leaves its own.
    carried: Option<(Vec<PathBuf>, bool)>,
    found: Vec<Item>,
    /// Where Back goes from the page about a file.
    behind: i32,
    /// How far each folder above was scrolled.
    scrolled: Vec<f32>,
    /// The task that runs, and how to end it.
    task: Task, stop: Arc<AtomicBool>, result: Arc<Mutex<Option<Result<(), work::Stopped>>>>,
    /// Only the last search counts.
    searches: Arc<AtomicU64>, results: Arc<Mutex<Vec<Item>>>,
}

impl Files {
    fn ui(&self) -> MainWindow { self.ui.unwrap() }
    fn say(&self, text: &str) { self.ui().global::<App>().invoke_say(text.into()) }
    fn own(&self, path: &Path) -> bool {
        path.parent() == Some(&self.home) && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| paths::FOLDERS.contains(&n))
    }
    fn depth(&self) -> usize { self.at.strip_prefix(&self.home).map_or(0, |p| p.components().count()) }

    fn entry(&self, i: &Item, place: bool) -> Entry {
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let glyph = match i.kind() {
            Kind::Folder if self.own(&i.path) => match i.name.as_str() {
                "Downloads" => icons.get_download(), "Music" => icons.get_music(), "Pictures" => icons.get_photo(), "Videos" => icons.get_video(), _ => icons.get_folder(),
            },
            Kind::Folder => icons.get_folder(), Kind::Picture => icons.get_photo(), Kind::Video => icons.get_video(),
            Kind::Music => icons.get_music(), Kind::Contact => icons.get_person(), Kind::Text | Kind::Other => icons.get_file(),
        };
        let about = if place { self.place(i.path.parent().unwrap_or(&self.home)) } else if i.folder { String::new() } else { bytes(i.size) };
        Entry { name: shown(&self.home, &i.path).into(), about: about.into(), detail: azulejo::when(i.at).into(), glyph, chosen: self.chosen.contains(&i.path) }
    }

    /// "this phone › Documents › Trip"
    fn way(&self, path: &Path) -> Vec<String> {
        let mut way: Vec<_> = path.ancestors().take_while(|p| p.starts_with(&self.home)).map(|p| shown(&self.home, p)).collect();
        way.reverse();
        way
    }
    fn place(&self, path: &Path) -> String { self.way(path).join(" › ") }

    /// Reads the folder again.
    fn read(&mut self) {
        let ui = self.ui();
        // A folder that is gone: the nearest one that is there.
        while !self.at.is_dir() && self.at != self.home { self.at.pop(); }
        let read = fs::read_dir(&self.at);
        ui.set_trouble(if read.is_err() { tr("This folder can't be opened").into() } else { Default::default() });
        self.items = read.into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).filter_map(|e| Item::read(e.path()))
            .filter(|i| i.folder || self.carried.is_none()).collect();
        let by = self.storage.get("sort").unwrap_or("name").to_string();
        self.items.sort_by_cached_key(|i| i.name.to_lowercase());
        match by.as_str() {
            "date" => self.items.sort_by_key(|i| Reverse(i.at)),
            "size" => self.items.sort_by_key(|i| Reverse(if i.folder { 0 } else { i.size })),
            _ => {}
        }
        // Folders first, and the phone's own before the others.
        let mut items = std::mem::take(&mut self.items);
        items.sort_by_key(|i| (!self.own(&i.path), !i.folder));
        self.items = items;
        self.chosen.retain(|c| self.items.iter().any(|i| i.path == *c));
        ui.set_sort(by.into());
        self.show();
        if self.at == self.home {
            let s = storage();
            ui.set_full(s.map_or(-1., |(all, free)| 1. - free as f32 / all.max(1) as f32));
            if let Some((all, free)) = s { ui.set_storage(tr("{free} free of {all}").replace("{free}", &bytes(free)).replace("{all}", &bytes(all)).into()) }
        }
    }
    fn show(&self) {
        let ui = self.ui();
        ui.set_entries(azulejo::list(self.items.iter().map(|i| self.entry(i, false))));
        ui.set_chosen(self.chosen.len() as i32);
        ui.set_place(shown(&self.home, &self.at).into());
        ui.set_way(azulejo::list(self.way(&self.at).into_iter().map(Into::into)));
        ui.set_carried(self.carried.as_ref().map_or(String::new(), |(what, moves)| {
            let one = what[0].file_name().unwrap_or_default().to_string_lossy();
            match (what.len(), moves) {
                (1, false) => tr("Where should the copy of {} go?").replace("{}", &one), (1, true) => tr("Where should {} go?").replace("{}", &one),
                (n, false) => tr("Where should the copies of {} items go?").replace("{}", &n.to_string()), (n, true) => tr("Where should these {} items go?").replace("{}", &n.to_string()),
            }
        }).into());
    }

    fn go(&mut self, to: PathBuf) {
        let ui = self.ui();
        let (was, now) = (self.depth(), to.strip_prefix(&self.home).map_or(0, |p| p.components().count()));
        if now > was { self.scrolled.resize(was, 0.); self.scrolled.push(ui.get_scrolled()) }
        self.at = to;
        self.leave_choosing();
        self.read();
        ui.set_scrolled(if now < was { self.scrolled.get(now).copied().unwrap_or(0.) } else { 0. });
        ui.global::<App>().set_page(self.depth().min(99) as i32);
    }
    fn leave_choosing(&mut self) {
        self.chosen.clear();
        self.ui().set_choosing(false);
        self.show();
    }

    fn open(&mut self, item: Item) {
        if item.folder { return self.go(item.path) }
        self.behind = self.ui().global::<App>().get_page();
        match item.kind() {
            k if k.app().is_some_and(|app| azulejo::open_app(app, &item.path.to_string_lossy())) => {}
            Kind::Text => match text(&item.path) {
                Ok(t) => {
                    let ui = self.ui();
                    ui.set_name(item.name.into());
                    ui.set_text(t.into());
                    ui.global::<App>().set_page(103);
                }
                Err(_) => self.say(&tr("{} can't be read").replace("{}", &item.name)),
            },
            _ => self.details(&item, &tr("No app on this phone opens this kind of file.")),
        }
    }

    fn details(&mut self, i: &Item, hint: &str) {
        let ui = self.ui();
        let changed = chrono::TimeZone::timestamp_millis_opt(&chrono::Local, i.at).single()
            .map_or(String::new(), |t| format!("{}, {}", azulejo::dates::short(t.date_naive()), t.format("%H:%M")));
        let facts = move |name: &str, kind: String, place: String, size: String| azulejo::list([
            (tr("Name"), name.to_string()), (tr("Kind"), kind), (tr("Folder"), place), (tr("Size"), size), (tr("Changed"), changed.clone()),
        ].map(|(name, value)| Fact { name: name.into(), value: value.into() }));
        let (name, kind, place) = (i.name.clone(), i.kind().text(), self.place(i.path.parent().unwrap_or(&self.home)));
        ui.set_name(name.clone().into());
        ui.set_hint(hint.into());
        if i.folder {
            // All that is in it, which can take a while.
            ui.set_facts(facts(&name, kind.clone(), place.clone(), "…".into()));
            let (weak, path) = (self.ui.clone(), i.path.clone());
            thread::spawn(move || {
                let size = bytes(work::size(&path));
                let _ = weak.upgrade_in_event_loop(move |ui| if ui.get_name() == name.as_str() { ui.set_facts(facts(&name, kind, place, size)) });
            });
        } else {
            ui.set_facts(facts(&name, kind, place, bytes(i.size)));
        }
        ui.global::<App>().set_page(101);
    }

    fn start(&mut self, task: Task, items: Vec<PathBuf>) {
        let ui = self.ui();
        self.task = task;
        self.stop = Arc::default();
        self.leave_choosing();
        ui.set_doing(match task { Task::Copy => tr("Copying…"), Task::Move => tr("Moving…"), Task::Delete => tr("Deleting…") }.into());
        ui.set_done_part(0.);
        ui.set_busy(true);
        let (weak, to, stop, result) = (self.ui.clone(), self.at.clone(), self.stop.clone(), self.result.clone());
        thread::spawn(move || {
            let told = weak.clone();
            let done = work::run(task, &items, &to, &stop, &move |part| { let _ = told.upgrade_in_event_loop(move |ui| ui.set_done_part(part)); });
            *result.lock().unwrap() = Some(done);
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_ended());
        });
    }
    fn ended(&mut self) {
        self.ui().set_busy(false);
        self.read();
        let Some(Err(stopped)) = self.result.lock().unwrap().take() else { return };
        let text = match stopped.why.kind() {
            io::ErrorKind::Interrupted => tr("Stopped"),
            io::ErrorKind::StorageFull => tr("There is no room left on the phone"),
            io::ErrorKind::InvalidInput => tr("A folder can't go into itself"),
            _ => match self.task { Task::Copy => tr("{} couldn't be copied"), Task::Move => tr("{} couldn't be moved"), Task::Delete => tr("{} couldn't be deleted") },
        };
        self.say(&text.replace("{}", &stopped.name));
    }

    /// The new folder's name, or the chosen one's new name.
    fn set_name(&mut self) {
        let ui = self.ui();
        let (typed, old) = (ui.get_typed().trim().to_string(), ui.get_renaming().then(|| self.chosen.first().cloned()).flatten());
        let was = old.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let to = self.at.join(&typed);
        if let Err(why) = work::check(&self.at, &typed, was.as_deref()) {
            return ui.set_typed_error(match why {
                "empty" => tr("Write a name"), "taken" => tr("Something here is already called that"), _ => tr("A name can't start with a dot or have a / in it"),
            }.into());
        }
        let done = match &old { Some(old) => fs::rename(old, &to), None => fs::create_dir(&to) };
        if done.is_err() { return ui.set_typed_error(tr("The phone didn't accept this name").into()) }
        self.leave_choosing();
        self.read();
        ui.global::<App>().set_page(self.depth().min(99) as i32);
    }

    fn search(&mut self) {
        let ui = self.ui();
        let (text, mine) = (ui.get_find().trim().to_string(), self.searches.fetch_add(1, Ordering::Relaxed) + 1);
        self.found.clear();
        ui.set_found(Default::default());
        ui.set_searching(!text.is_empty());
        if text.is_empty() { return }
        let (weak, at, searches, results) = (self.ui.clone(), self.at.clone(), self.searches.clone(), self.results.clone());
        thread::spawn(move || {
            let old = || searches.load(Ordering::Relaxed) != mine;
            let found = work::search(&at, &text, MOST_FOUND, &old).into_iter().filter_map(Item::read).collect();
            let mut last = results.lock().unwrap();
            if old() { return }
            *last = found;
            drop(last);
            // A newer search may finish before this callback runs.
            let _ = weak.upgrade_in_event_loop(move |ui| {
                if searches.load(Ordering::Relaxed) == mine { ui.invoke_results() }
            });
        });
    }
}

/// The beginning of a text; an error when it isn't one.
fn text(path: &Path) -> io::Result<String> {
    let mut b = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(fs::File::open(path)?, MOST_TEXT), &mut b)?;
    if b.contains(&0) { return Err(io::ErrorKind::InvalidData.into()) }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let home = paths::home();
    for f in paths::FOLDERS { let _ = fs::create_dir_all(home.join(f)); }
    let files = Rc::new(RefCell::new(Files {
        ui: ui.as_weak(), storage: Storage::open("azulejo.files"), at: home.clone(), home, items: vec![], chosen: vec![], carried: None, found: vec![],
        behind: 0, scrolled: vec![], task: Task::Copy, stop: Arc::default(), result: Arc::default(), searches: Arc::default(), results: Arc::default(),
    }));
    files.borrow_mut().read();

    /// A callback that has the files to change.
    macro_rules! on {
        ($name:ident, |$f:ident $(, $arg:ident)*| $body:expr) => {{
            let files = files.clone();
            ui.$name(move |$($arg),*| { let $f = &mut *files.borrow_mut(); $body; });
        }};
    }
    on!(on_open, |f, i| if let Some(item) = f.items.get(i as usize).cloned() { f.open(item) });
    on!(on_open_found, |f, i| if let Some(item) = f.found.get(i as usize).cloned() { f.open(item) });
    on!(on_go, |f, i| {
        let up = f.depth().saturating_sub(i as usize);
        if let Some(to) = f.at.ancestors().nth(up).map(Path::to_path_buf) { f.go(to) }
    });
    on!(on_up, |f| {
        let app = f.ui();
        let app = app.global::<App>();
        match app.get_page() {
            100.. => {
                app.set_page(if [101, 103].contains(&app.get_page()) { f.behind } else { f.depth().min(99) as i32 });
            }
            0 if f.carried.take().is_some() => f.read(),
            0 => app.invoke_done(),
            _ => { let up = f.at.parent().map(Path::to_path_buf).unwrap_or(f.home.clone()); f.go(up) }
        }
    });
    on!(on_choose, |f, i| if let Some(p) = f.items.get(i as usize).map(|i| i.path.clone()) {
        if f.own(&p) { f.say(&tr("This folder belongs to the phone")) }
        else if let Some(at) = f.chosen.iter().position(|c| *c == p) { f.chosen.remove(at); }
        else { f.chosen.push(p) }
        // Only the row that changed, so the list stays where it is.
        let row = f.entry(&f.items[i as usize], false);
        slint::Model::set_row_data(&f.ui().get_entries(), i as usize, row);
        f.ui().set_chosen(f.chosen.len() as i32)
    });
    on!(on_choose_all, |f| { f.chosen = f.items.iter().map(|i| i.path.clone()).filter(|p| !f.own(p)).collect(); f.show() });
    on!(on_leave_choosing, |f| f.leave_choosing());
    on!(on_new_folder, |f| { let ui = f.ui(); ui.set_renaming(false); ui.set_typed("".into()); ui.set_typed_error("".into()); ui.global::<App>().set_page(102) });
    on!(on_rename, |f| if let Some(name) = f.chosen.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()) {
        let ui = f.ui();
        ui.set_renaming(true);
        ui.set_typed(name.into());
        ui.set_typed_error("".into());
        ui.global::<App>().set_page(102)
    });
    on!(on_set_name, |f| f.set_name());
    on!(on_take, |f, moves| { f.carried = Some((std::mem::take(&mut f.chosen), moves)); f.leave_choosing(); f.read() });
    on!(on_put, |f| if let Some((what, moves)) = f.carried.take() { f.start(if moves { Task::Move } else { Task::Copy }, what) });
    on!(on_drop, |f| { f.carried = None; f.read() });
    on!(on_details, |f| if let Some(i) = f.chosen.first().and_then(|c| f.items.iter().find(|i| i.path == *c)).cloned() { f.leave_choosing(); f.behind = f.depth().min(99) as i32; f.details(&i, "") });
    on!(on_sorted, |f, by| { if !f.storage.set("sort", &by) { f.say(&tr("The setting couldn't be saved")) } f.read(); f.ui().set_scrolled(0.) });
    on!(on_stop, |f| f.stop.store(true, Ordering::Relaxed));
    on!(on_ended, |f| f.ended());
    on!(on_searched, |f| f.search());
    on!(on_results, |f| {
        f.found = std::mem::take(&mut *f.results.lock().unwrap());
        let ui = f.ui();
        ui.set_searching(false);
        ui.set_found(azulejo::list(f.found.iter().map(|i| f.entry(i, true))))
    });
    let agreed = files.clone();
    ui.global::<App>().on_agreed(move || { let f = &mut *agreed.borrow_mut(); let all = f.chosen.clone(); f.start(Task::Delete, all) });
    Ok(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_and_kinds() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("a"), "Olá").unwrap();
        fs::write(d.path().join("b"), [1, 0, 2]).unwrap();
        assert_eq!(text(&d.path().join("a")).unwrap(), "Olá");
        assert!(text(&d.path().join("b")).is_err());
        assert_eq!((kind(Path::new("a.JPG")), kind(Path::new("x.tar.gz")), kind(Path::new("README"))), (Kind::Picture, Kind::Other, Kind::Other));
    }
}
