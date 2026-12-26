// SPDX-License-Identifier: MIT
//! Pictures: behind the lock and the tiles, on live tiles, and the ones to
//! choose from in the settings. Other threads read them.

use std::{cell::{Cell, RefCell}, collections::HashMap, path::PathBuf, sync::{Arc, Mutex}, thread};

use azulejo::{pictures::{self, Behind, Loader, Pixels, Want}, tr};
use slint::{ComponentHandle, Image, Model, VecModel, Weak};

use crate::{put, with, Device, MainWindow, PictureRow, Shell, Shot};

/// The longest side of what is behind something, and of what is on a tile.
const LARGE: u32 = 3120;
const ON_TILE: u32 = 906;
/// Small copies in the settings that stay in memory.
const MOST: usize = 240;

#[derive(Clone, PartialEq, Debug)]
enum Key { Behind(bool, (i64, u64)), Tile(PathBuf), Thumb(PathBuf) }

pub struct Album {
    loader: Loader<Key>,
    came: Arc<Mutex<Vec<(Key, Option<Pixels>)>>>,
    /// Which picture is behind the lock and behind Start.
    shown: RefCell<[Option<(i64, u64)>; 2]>,
    tiles: RefCell<HashMap<PathBuf, Option<Image>>>,
    /// How often each tile has gone on to its next picture.
    turns: RefCell<HashMap<String, usize>>,
    /// What there is to choose from.
    paths: RefCell<Vec<PathBuf>>,
    busy: Cell<bool>,
}

impl Album {
    pub fn new(ui: Weak<MainWindow>) -> Self {
        let came = Arc::<Mutex<Vec<_>>>::default();
        let to = came.clone();
        let loader = Loader::new(move |key, pixels| {
            to.lock().unwrap().push((key, pixels));
            let _ = ui.upgrade_in_event_loop(|ui| with(&ui, |s| s.pictures_came()));
        });
        Album { loader, came, shown: Default::default(), tiles: Default::default(), turns: Default::default(), paths: Default::default(), busy: Cell::new(false) }
    }
    /// The picture on a tile now, the one before, and how many went before.
    pub fn on_tile(&self, id: &str, of: &[PathBuf]) -> (Image, Image, i32) {
        let all = self.tiles.borrow();
        let ready: Vec<_> = of.iter().filter_map(|p| all.get(p)?.clone()).collect();
        if ready.is_empty() { return Default::default() }
        let n = self.turns.borrow().get(id).copied().unwrap_or(0);
        (ready[n % ready.len()].clone(), ready[(n + ready.len() - 1) % ready.len()].clone(), n as i32)
    }
    pub fn next(&self, id: &str) { *self.turns.borrow_mut().entry(id.into()).or_default() += 1 }
}

impl Shell {
    /// Reads what changed since the last look: an app may have set a picture.
    pub fn look_behind(&self) {
        let d = self.ui();
        let d = d.global::<Device>();
        for (i, which) in [Behind::Lock, Behind::Start].into_iter().enumerate() {
            let now = which.stamp();
            if self.album.shown.borrow()[i] == now { continue }
            self.album.shown.borrow_mut()[i] = now;
            match now {
                Some(stamp) => self.album.loader.ask(Key::Behind(i == 0, stamp), Want::Whole(which.file(), LARGE)),
                None if i == 0 => d.set_lock_picture(Default::default()),
                None => d.set_start_picture(Default::default()),
            }
        }
        let wanted: Vec<_> = self.apps.borrow().iter().flat_map(|a| a.pictures.clone()).collect();
        let mut tiles = self.album.tiles.borrow_mut();
        tiles.retain(|p, _| wanted.contains(p));
        for p in wanted {
            // Nothing until it has come, so it is asked for once.
            if !tiles.contains_key(&p) {
                tiles.insert(p.clone(), None);
                self.album.loader.ask(Key::Tile(p.clone()), Want::Whole(p, ON_TILE));
            }
        }
    }

    fn pictures_came(&self) {
        let (ui, mut place) = (self.ui(), false);
        let d = ui.global::<Device>();
        for (key, pixels) in std::mem::take(&mut *self.album.came.lock().unwrap()) {
            let image = pixels.map(Image::from_rgb8);
            match key {
                Key::Behind(lock, stamp) if self.album.shown.borrow()[!lock as usize] == Some(stamp) => {
                    let image = image.unwrap_or_default();
                    if lock { d.set_lock_picture(image) } else { d.set_start_picture(image) }
                }
                Key::Behind(..) => {}
                Key::Tile(path) => if let Some(t) = self.album.tiles.borrow_mut().get_mut(&path) { *t = image; place = true }
                Key::Thumb(path) => if let Some(i) = self.album.paths.borrow().iter().position(|p| *p == path) {
                    let shots = d.get_shots();
                    if let Some(s) = shots.row_data(i) { shots.set_row_data(i, Shot { broken: image.is_none(), picture: image.unwrap_or_default(), ..s }) }
                }
            }
        }
        if place { self.place() }
    }

    // ------------------------------------------------------ choosing one
    /// The page with all of them is open.
    pub fn find_pictures(&self) {
        let d = self.ui();
        let d = d.global::<Device>();
        d.set_finding(true);
        let weak = self.ui().as_weak();
        thread::spawn(move || {
            let all: Vec<_> = pictures::find().into_iter().map(|p| p.path).collect();
            let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| s.found_pictures(all)));
        });
    }
    fn found_pictures(&self, all: Vec<PathBuf>) {
        let ui = self.ui();
        let d = ui.global::<Device>();
        d.set_finding(false);
        let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        d.set_shots(slint::ModelRc::new(VecModel::from_iter(all.iter().map(|p| Shot { name: name(p).into(), ..Default::default() }))));
        let rows = (0..all.len() as i32).step_by(4).map(|first| PictureRow { first, count: (all.len() as i32 - first).min(4) }).collect();
        *self.album.paths.borrow_mut() = all;
        put(d.get_picture_rows(), rows, |r| d.set_picture_rows(r));
    }
    pub fn want_picture(&self, i: i32) {
        let ui = self.ui();
        let shots = ui.global::<Device>().get_shots();
        let Some(path) = self.album.paths.borrow().get(i as usize).cloned() else { return };
        if shots.row_data(i as usize).is_none_or(|s| s.broken || s.picture.size().width > 0) { return }
        // Far from this one they go, or a long list would fill the memory.
        for far in (0..shots.row_count()).filter(|n| n.abs_diff(i as usize) > MOST / 2) {
            if let Some(s) = shots.row_data(far).filter(|s| s.picture.size().width > 0) { shots.set_row_data(far, Shot { picture: Image::default(), ..s }) }
        }
        self.album.loader.ask(Key::Thumb(path.clone()), Want::Thumb(path));
    }
    /// Puts picture `i` behind the lock or the tiles.
    pub fn use_picture(&self, lock: bool, i: i32) {
        let Some(path) = self.album.paths.borrow().get(i as usize).cloned() else { return };
        if self.album.busy.replace(true) { return }
        let weak = self.ui().as_weak();
        thread::spawn(move || {
            let done = if lock { Behind::Lock } else { Behind::Start }.set(&path);
            let _ = weak.upgrade_in_event_loop(move |ui| with(&ui, |s| {
                s.album.busy.set(false);
                s.look_behind();
                s.say(&if done { tr("That's the new picture") } else { tr("The phone couldn't use this picture") }, false)
            }));
        });
    }
    pub fn no_picture(&self, lock: bool) {
        if !if lock { Behind::Lock } else { Behind::Start }.clear() { self.say(&tr("The setting couldn't be saved"), false) }
        self.look_behind();
    }
}
