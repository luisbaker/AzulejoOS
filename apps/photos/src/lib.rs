// SPDX-License-Identifier: MIT
//! The photos app: every picture by day, the folders as albums, and one large.

use std::{cell::RefCell, collections::{HashMap, VecDeque}, fs, path::{Path, PathBuf}, rc::Rc, sync::{Arc, Mutex}, thread};

use azulejo::{bytes, dates, paths, pictures::{self, Behind, Loader, Picture, Pixels, Want}, tr, Tile};
use chrono::{Local, NaiveDate, TimeZone};
use slint::{ComponentHandle, Image, Model, VecModel};

slint::include_modules!();

/// Small copies that stay in memory: some screens of them.
const MOST_THUMBS: usize = 240;
/// The longest side of a picture on the screen, which can be made larger.
const SIDE: u32 = 3120;
const ON_TILE: usize = 5;

#[derive(Clone, PartialEq)]
enum Key { Thumb(PathBuf), Whole(PathBuf) }
type Came = Arc<Mutex<Vec<(Key, Option<Pixels>)>>>;

struct Photos {
    ui: slint::Weak<MainWindow>, all: Vec<Picture>, shots: Rc<VecModel<Shot>>,
    chosen: Vec<PathBuf>,
    /// The folders, the one with the newest picture first.
    albums: Vec<PathBuf>, album: Option<PathBuf>,
    /// What a swipe goes through, and where it is.
    viewing: Vec<PathBuf>, at: usize,
    /// The page the picture was opened from; none when another app did.
    behind: Option<i32>,
    thumbs: HashMap<PathBuf, Option<Image>>, order: VecDeque<PathBuf>,
    whole: HashMap<PathBuf, Option<Image>>,
    loader: Loader<Key>, came: Came, scan: Arc<Mutex<Option<Vec<Picture>>>>, set: Arc<Mutex<Option<(bool, bool)>>>,
}

fn day(at: i64) -> NaiveDate { Local.timestamp_millis_opt(at).single().map_or(NaiveDate::MIN, |t| t.date_naive()) }
fn day_name(d: NaiveDate) -> String {
    use chrono::Datelike;
    let today = Local::now().date_naive();
    match (today - d).num_days() {
        0 => tr("Today"), 1 => tr("Yesterday"),
        _ if d.year() == today.year() => dates::long(d),
        _ => tr("{day} {year}").replace("{day}", &dates::long(d)).replace("{year}", &d.year().to_string()),
    }
}
fn album_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match &*name {
        "Pictures" => tr("Pictures"), "Downloads" => tr("Downloads"), "DCIM" | "Camera" => tr("Camera"), "Screenshots" => tr("Screenshots"),
        _ => name.into(),
    }
}
fn name(path: &Path) -> String { path.file_name().unwrap_or_default().to_string_lossy().into_owned() }

/// Under each day its pictures, four in a line.
fn lines(shots: impl Iterator<Item = (usize, i64)>) -> slint::ModelRc<Line> {
    let mut days: Vec<(NaiveDate, Vec<i32>)> = Vec::new();
    for (i, at) in shots {
        let d = day(at);
        match days.last_mut() { Some((last, all)) if *last == d => all.push(i as i32), _ => days.push((d, vec![i as i32])) }
    }
    azulejo::list(days.into_iter().flat_map(|(d, all)| {
        let head = Line { day: day_name(d).into(), shots: Default::default() };
        let four: Vec<_> = all.chunks(4).map(|c| Line { day: "".into(), shots: azulejo::list(c.iter().copied()) }).collect();
        std::iter::once(head).chain(four)
    }).collect::<Vec<_>>())
}

impl Photos {
    fn ui(&self) -> MainWindow { self.ui.unwrap() }
    fn say(&self, text: &str) { self.ui().global::<App>().invoke_say(text.into()) }
    fn page(&self, page: i32) { self.ui().global::<App>().set_page(page) }

    fn look(&self) {
        let (weak, scan) = (self.ui.clone(), self.scan.clone());
        thread::spawn(move || {
            pictures::tidy();
            *scan.lock().unwrap() = Some(pictures::find());
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_scanned());
        });
    }
    fn scanned(&mut self) {
        let Some(all) = self.scan.lock().unwrap().take() else { return };
        self.ui().set_searching(false);
        if all != self.all { self.take(all) }
    }

    /// Other pictures than before: all that is shown follows.
    fn take(&mut self, all: Vec<Picture>) {
        let ui = self.ui();
        self.all = all;
        self.chosen.retain(|c| self.all.iter().any(|p| p.path == *c));
        self.shots.set_vec(self.all.iter().map(|p| Shot {
            picture: self.thumbs.get(&p.path).cloned().flatten().unwrap_or_default(), broken: matches!(self.thumbs.get(&p.path), Some(None)),
            name: name(&p.path).into(), chosen: self.chosen.contains(&p.path),
        }).collect::<Vec<_>>());
        ui.set_chosen(self.chosen.len() as i32);
        ui.set_lines(lines(self.all.iter().map(|p| p.at).enumerate()));
        self.albums.clear();
        for p in &self.all { if !self.albums.iter().any(|a| a == p.album()) { self.albums.push(p.album().into()) } }
        ui.set_albums(azulejo::list(self.albums.iter().map(|a| {
            let count = self.all.iter().filter(|p| p.album() == a).count();
            Album {
                name: album_name(a).into(), cover: self.all.iter().position(|p| p.album() == a).unwrap_or(0) as i32,
                count: if count == 1 { tr("1 picture") } else { tr("{} pictures").replace("{}", &count.to_string()) }.into(),
            }
        })));
        ui.set_album_lines(azulejo::list((0..self.albums.len() as i32).step_by(2)));
        self.show_album();
        self.tile();
    }
    fn show_album(&self) {
        let Some(album) = &self.album else { return };
        let ui = self.ui();
        ui.set_album(album_name(album).into());
        ui.set_album_shots(lines(self.all.iter().enumerate().filter(|(_, p)| p.album() == album).map(|(i, p)| (i, p.at))));
    }

    /// The newest ones on the tile, in small copies of their own.
    fn tile(&self) {
        let newest: Vec<_> = self.all.iter().take(ON_TILE).map(|p| p.path.clone()).collect();
        thread::spawn(move || {
            let dir = paths::cache().join("photos-tile");
            // One at a time: a later one has the last word.
            static ONE: Mutex<()> = Mutex::new(());
            let _one = ONE.lock();
            let copies: Vec<_> = newest.iter().filter_map(|p| {
                let to = pictures::copy_name(p, &dir)?;
                (to.is_file() || pictures::for_tile(p, &to)).then_some(to)
            }).collect();
            let tile = Tile::new("azulejo.photos");
            if copies.is_empty() { tile.clear() } else { tile.pictures(&copies) }
            for old in fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| !copies.contains(p)) { let _ = fs::remove_file(old); }
        });
    }

    // ------------------------------------------------------ small copies
    fn want(&self, i: usize) {
        let Some(p) = self.all.get(i) else { return };
        if !self.thumbs.contains_key(&p.path) { self.loader.ask(Key::Thumb(p.path.clone()), Want::Thumb(p.path.clone())) }
    }
    fn loaded(&mut self) {
        let came = std::mem::take(&mut *self.came.lock().unwrap());
        for (key, pixels) in came {
            let image = pixels.map(Image::from_rgb8);
            match key {
                Key::Thumb(path) => {
                    self.put(&path, image.clone().unwrap_or_default(), image.is_none());
                    if self.thumbs.insert(path.clone(), image).is_none() { self.order.push_back(path) }
                    if self.order.len() > MOST_THUMBS {
                        let old = self.order.pop_front().unwrap();
                        self.thumbs.remove(&old);
                        self.put(&old, Image::default(), false);
                    }
                }
                Key::Whole(path) => if self.near().contains(&path) { self.whole.insert(path, image); self.show() }
            }
        }
    }
    fn put(&self, path: &Path, picture: Image, broken: bool) {
        if let Some(i) = self.all.iter().position(|p| p.path == path) {
            if let Some(s) = self.shots.row_data(i) { self.shots.set_row_data(i, Shot { picture, broken, ..s }) }
        }
    }

    // --------------------------------------------------------- choosing
    fn choose(&mut self, i: usize) {
        let Some(p) = self.all.get(i).map(|p| p.path.clone()) else { return };
        let on = !self.chosen.contains(&p);
        if on { self.chosen.push(p) } else { self.chosen.retain(|c| *c != p) }
        if let Some(s) = self.shots.row_data(i) { self.shots.set_row_data(i, Shot { chosen: on, ..s }) }
        self.ui().set_chosen(self.chosen.len() as i32);
    }
    fn leave_choosing(&mut self) {
        for i in 0..self.shots.row_count() { if let Some(s) = self.shots.row_data(i).filter(|s| s.chosen) { self.shots.set_row_data(i, Shot { chosen: false, ..s }) } }
        self.chosen.clear();
        self.ui().set_chosen(0);
        self.ui().set_choosing(false);
    }

    // ------------------------------------------------------ one of them
    fn open(&mut self, i: usize) {
        let Some(path) = self.all.get(i).map(|p| p.path.clone()) else { return };
        let page = self.ui().global::<App>().get_page();
        let album = self.album.clone().filter(|_| page == 1);
        self.viewing = self.all.iter().filter(|p| album.as_deref().is_none_or(|a| p.album() == a)).map(|p| p.path.clone()).collect();
        self.at = self.viewing.iter().position(|p| *p == path).unwrap_or(0);
        self.behind = Some(page);
        self.view();
    }
    fn view(&mut self) {
        self.ui().set_bars(true);
        self.near_ones();
        self.page(2);
    }
    /// This one and those beside it.
    fn near(&self) -> Vec<PathBuf> { self.viewing.iter().skip(self.at.saturating_sub(1)).take(if self.at == 0 { 2 } else { 3 }).cloned().collect() }
    fn near_ones(&mut self) {
        let near = self.near();
        self.whole.retain(|p, _| near.contains(p));
        self.loader.forget(|k| matches!(k, Key::Whole(_)));
        let here = self.viewing.get(self.at).cloned();
        // The last asked is read first.
        for p in near.iter().filter(|p| Some(*p) != here.as_ref()).chain(&here) {
            if !self.whole.contains_key(p) { self.loader.ask(Key::Whole(p.clone()), Want::Whole(p.clone(), SIDE)) }
        }
        self.show();
    }
    fn show(&self) {
        let ui = self.ui();
        let Some(path) = self.viewing.get(self.at) else { return };
        let get = |i: Option<usize>| i.and_then(|i| self.viewing.get(i)).and_then(|p| self.whole.get(p)).cloned().flatten().unwrap_or_default();
        ui.set_before(get(self.at.checked_sub(1)));
        ui.set_now(get(Some(self.at)));
        ui.set_after(get(Some(self.at + 1)));
        ui.set_has_before(self.at > 0);
        ui.set_has_after(self.at + 1 < self.viewing.len());
        ui.set_trouble(if matches!(self.whole.get(path), Some(None)) { tr("This picture can't be shown").into() } else { Default::default() });
        ui.set_name(name(path).into());
        ui.set_day(self.time(path).map_or(String::new(), |t| format!("{}, {}", day_name(t.date_naive()), t.format("%H:%M"))).into());
        ui.set_place(tr("{n} of {all}").replace("{n}", &(self.at + 1).to_string()).replace("{all}", &self.viewing.len().to_string()).into());
    }
    fn time(&self, path: &Path) -> Option<chrono::DateTime<Local>> { Local.timestamp_millis_opt(self.all.iter().find(|p| p.path == path)?.at).single() }

    fn turned(&mut self, by: i32) {
        self.at = self.at.saturating_add_signed(by as isize).min(self.viewing.len().saturating_sub(1));
        self.near_ones();
    }
    /// Back from a page that isn't the first.
    fn close(&mut self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        match (app.get_page(), self.behind) {
            (3, _) => return app.set_page(2),
            (2, None) => return app.invoke_done(),
            (2, Some(page)) => {
                self.whole.clear();
                ui.set_now(Default::default());
                ui.set_before(Default::default());
                ui.set_after(Default::default());
                // The album may have gone with its last picture.
                app.set_page(if page == 1 && !self.album.as_ref().is_some_and(|a| self.albums.contains(a)) { 0 } else { page });
            }
            _ => { self.album = None; app.set_page(0) }
        }
    }

    fn details(&self) {
        let ui = self.ui();
        let Some(path) = self.viewing.get(self.at) else { return };
        let mut facts = vec![(tr("Name"), name(path)), (tr("Folder"), path.parent().map_or(String::new(), album_name))];
        if let Some(t) = self.time(path) { facts.push((tr("Date"), format!("{}, {}", dates::short(t.date_naive()), t.format("%H:%M")))) }
        if let Some((w, h)) = pictures::size(path) { facts.push((tr("Pixels"), format!("{w} × {h}"))) }
        if let Ok(m) = fs::metadata(path) { facts.push((tr("Size"), bytes(m.len()))) }
        ui.set_facts(azulejo::list(facts.into_iter().map(|(name, value)| Fact { name: name.into(), value: value.into() })));
        self.page(3);
    }

    fn delete(&mut self) {
        let page = self.ui().global::<App>().get_page();
        let gone = if page == 2 { self.viewing.get(self.at).cloned().into_iter().collect() } else { std::mem::take(&mut self.chosen) };
        let failed = gone.iter().filter(|p| fs::remove_file(p).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)).count();
        let there: Vec<_> = self.all.iter().filter(|p| !gone.contains(&p.path) || p.path.exists()).cloned().collect();
        self.leave_choosing();
        self.take(there);
        if failed > 0 { self.say(&tr("The phone couldn't delete that")) }
        if page == 2 {
            self.viewing.retain(|p| p.exists());
            if self.viewing.is_empty() { return self.close() }
            self.at = self.at.min(self.viewing.len() - 1);
            self.near_ones();
        } else if page == 1 && !self.album.as_ref().is_some_and(|a| self.albums.contains(a)) {
            self.close()
        }
    }

    fn set_behind(&self, lock: bool) {
        let Some(path) = self.viewing.get(self.at).cloned() else { return };
        self.ui().set_working(true);
        let (weak, set) = (self.ui.clone(), self.set.clone());
        thread::spawn(move || {
            let done = if lock { Behind::Lock } else { Behind::Start }.set(&path);
            *set.lock().unwrap() = Some((lock, done));
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_set_done());
        });
    }
}

/// With `show`, that picture, for the app that asked.
pub fn open(show: Option<String>) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let came = Came::default();
    let (weak, to) = (ui.as_weak(), came.clone());
    let loader = Loader::new(move |key, pixels| {
        to.lock().unwrap().push((key, pixels));
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_loaded());
    });
    let shots = Rc::new(VecModel::default());
    ui.set_shots(shots.clone().into());
    let photos = Rc::new(RefCell::new(Photos {
        ui: ui.as_weak(), all: vec![], shots, chosen: vec![], albums: vec![], album: None, viewing: vec![], at: 0, behind: Some(0),
        thumbs: HashMap::new(), order: VecDeque::new(), whole: HashMap::new(), loader, came, scan: Arc::default(), set: Arc::default(),
    }));
    photos.borrow().look();
    if let Some(path) = show.map(PathBuf::from) {
        let mut p = photos.borrow_mut();
        p.viewing = vec![path];
        p.behind = None;
        ui.global::<App>().set_guest(true);
        p.view();
    }

    /// A callback that has the photos to change.
    macro_rules! on {
        ($on:expr, $name:ident, |$p:ident $(, $arg:ident)*| $body:expr) => {{
            let photos = photos.clone();
            $on.$name(move |$($arg),*| { let $p = &mut *photos.borrow_mut(); $body; });
        }};
    }
    let wanted = photos.clone();
    ui.on_want(move |i| match wanted.try_borrow() {
        Ok(p) => p.want(i as usize),
        // Asked while something else is being done.
        Err(_) => { let later = wanted.clone(); slint::Timer::single_shot(std::time::Duration::ZERO, move || later.borrow().want(i as usize)) }
    });
    on!(ui, on_scanned, |p| p.scanned());
    on!(ui, on_loaded, |p| p.loaded());
    on!(ui, on_open, |p, i| p.open(i as usize));
    on!(ui, on_open_album, |p, i| if let Some(a) = p.albums.get(i as usize).cloned() { p.album = Some(a); p.show_album(); p.page(1) });
    on!(ui, on_choose, |p, i| p.choose(i as usize));
    on!(ui, on_leave_choosing, |p| p.leave_choosing());
    on!(ui, on_turned, |p, by| p.turned(by));
    on!(ui, on_go_up, |p| p.close());
    on!(ui, on_details, |p| p.details());
    on!(ui, on_set_behind, |p, lock| p.set_behind(lock));
    on!(ui, on_set_done, |p| {
        p.ui().set_working(false);
        let done = p.set.lock().unwrap().take();
        p.say(&match done {
            Some((true, true)) => tr("This picture is on the lock screen now"),
            Some((false, true)) => tr("This picture is behind the tiles now"),
            _ => tr("The phone couldn't use this picture"),
        })
    });
    on!(ui.global::<App>(), on_returned, |p| p.look());
    on!(ui.global::<App>(), on_agreed, |p| p.delete());
    Ok(ui)
}
