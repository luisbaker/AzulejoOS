// SPDX-License-Identifier: MIT
//! The notes app: the newest one is the live tile.

use std::{cell::RefCell, rc::Rc, time::Duration};

use azulejo::{phone::now_ms, tr, Storage, Tile};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

#[derive(Clone, Serialize, Deserialize)]
struct Note { id: String, text: String, at: i64 }
impl Note {
    fn title(&self) -> &str { self.text.trim().lines().next().unwrap_or("") }
    fn body(&self) -> String { self.text.trim().lines().skip(1).collect::<Vec<_>>().join(" ") }
}

struct Notes { storage: Storage, tile: Tile, list: Vec<Note>, open: String, deleted: Option<(usize, Note)> }
impl Notes {
    /// Keeps the open note, the newest edit first; an empty one is dropped.
    fn put(&mut self, text: &str) -> bool {
        match self.list.iter().find(|n| n.id == self.open) {
            Some(n) if n.text == text => return true,
            None if text.trim().is_empty() => return true,
            _ => {}
        }
        self.list.retain(|n| n.id != self.open);
        if !text.trim().is_empty() {
            self.list.insert(0, Note { id: self.open.clone(), text: text.into(), at: now_ms() });
        }
        self.save()
    }
    fn save(&mut self) -> bool {
        match self.list.first() {
            Some(n) => self.tile.update(0, n.title(), &n.body()),
            None => self.tile.clear(),
        }
        self.storage.set("notes", &serde_json::to_string(&self.list).unwrap())
    }
    /// Takes the open note away, for `undo` to bring back.
    fn remove(&mut self) -> bool {
        self.deleted = self.list.iter().position(|n| n.id == self.open).map(|i| (i, self.list.remove(i)));
        self.save()
    }
    fn undo(&mut self) -> bool {
        if let Some((i, note)) = self.deleted.take() { self.list.insert(i.min(self.list.len()), note) }
        self.save()
    }
    fn rows(&self) -> slint::ModelRc<Row> {
        azulejo::list(self.list.iter().map(|n| Row { id: (&n.id).into(), title: n.title().into(), body: n.body().into(), day: azulejo::when(n.at).into() }))
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let storage = Storage::open("azulejo.notas");
    let list = storage.get("notes").and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let notes = Rc::new(RefCell::new(Notes { storage, tile: Tile::new("azulejo.notas"), list, open: String::new(), deleted: None }));
    ui.set_notes(notes.borrow().rows());

    // Changes the notes and shows them; says so when they couldn't be saved.
    let change = {
        let (weak, notes) = (ui.as_weak(), notes.clone());
        move |how: &dyn Fn(&mut Notes) -> bool| {
            let ui = weak.unwrap();
            let saved = how(&mut notes.borrow_mut());
            if !saved { ui.global::<App>().invoke_say(tr("The note couldn't be saved").into()) }
            ui.set_notes(notes.borrow().rows());
            saved
        }
    };
    // Kept while typing, so a closed window loses nothing.
    let timer = Rc::new(Timer::default());
    ui.on_open({
        let (weak, notes, change, timer) = (ui.as_weak(), notes.clone(), change.clone(), timer.clone());
        move |id| {
            let ui = weak.unwrap();
            let text = notes.borrow().list.iter().find(|n| n.id == id.as_str()).map(|n| n.text.clone()).unwrap_or_default();
            notes.borrow_mut().open = if id.is_empty() { now_ms().to_string() } else { id.into() };
            ui.set_text(text.into());
            ui.global::<App>().set_page(1);
            let (weak, change) = (weak.clone(), change.clone());
            timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
                let text = weak.unwrap().get_text();
                change(&|n| n.put(&text));
            });
        }
    });
    ui.on_done({
        let (weak, change, timer) = (ui.as_weak(), change.clone(), timer.clone());
        move || {
            timer.stop();
            let text = weak.unwrap().get_text();
            change(&|n| n.put(&text));
            weak.unwrap().global::<App>().set_page(0);
        }
    });
    ui.on_remove({
        let (weak, notes, change) = (ui.as_weak(), notes.clone(), change.clone());
        move || {
            timer.stop();
            let ui = weak.unwrap();
            let text = ui.get_text();
            // What was typed since the last save comes back too.
            let gone = change(&|n| n.put(&text) && n.remove());
            ui.global::<App>().set_page(0);
            if gone && notes.borrow().deleted.is_some() { ui.global::<App>().invoke_offer(tr("Note deleted").into(), tr("undo").into()) }
        }
    });
    ui.global::<App>().on_acted({
        let change = change.clone();
        move || { change(&Notes::undo); }
    });
    ui.global::<App>().on_agreed(move || {
        change(&|n| {
            n.list.clear();
            n.save()
        });
    });
    Ok(ui)
}
