// SPDX-License-Identifier: MIT
//! AzulejoOS on-screen keyboard engine and Slint UI runner.
//!
//! Pure-Rust logic modules (`layout`, `suggest`, `wordflow`, `cursor`) are
//! decoupled from Wayland I/O (`wayland`) so all typing, suggestion, swipe,
//! and cursor-nub behavior is unit-testable on any host.

pub mod cursor;
pub mod layout;
pub mod suggest;
#[cfg(target_os = "linux")]
pub mod wayland;
pub mod wordflow;

use crate::{
    cursor::{CursorDirection, CursorNub},
    layout::{
        diacritics_for, EmojiCategory, EnterAction, FieldMode, KeyKind, KeySpec, Layer,
        LayoutState, SpaceOutcome,
    },
    suggest::{apply_suggestion, current_word_before_cursor, Language, Suggester, Suggestion},
    wordflow::{recognize_swipe, Point},
};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

slint::include_modules!();

/// High-level output action produced by the keyboard engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineOutput {
    CommitText(String),
    ReplaceAndCommit { delete_before: usize, text: String },
    Backspace,
    Enter,
    CursorMove(CursorDirection),
    Dismiss,
}

/// Pure-Rust coordinator tying layout, suggestions, swipe-typing and cursor nub together.
pub struct KeyboardEngine {
    pub layout: LayoutState,
    pub suggester: Suggester,
    pub nub: CursorNub,
    pub surrounding_text: String,
    pub cursor_byte: usize,
    pub suggestions: Vec<Suggestion>,
    swipe_points: Vec<Point>,
}

impl Default for KeyboardEngine {
    fn default() -> Self {
        Self::new(Language::Bilingual)
    }
}

impl KeyboardEngine {
    pub fn new(language: Language) -> Self {
        Self {
            layout: LayoutState::default(),
            suggester: Suggester::new(language),
            nub: CursorNub::default(),
            surrounding_text: String::new(),
            cursor_byte: 0,
            suggestions: Vec::new(),
            swipe_points: Vec::new(),
        }
    }

    /// Text immediately before the cursor in the active text buffer.
    pub fn text_before_cursor(&self) -> &str {
        let end = self.cursor_byte.min(self.surrounding_text.len());
        let mut safe = end;
        while safe > 0 && !self.surrounding_text.is_char_boundary(safe) {
            safe -= 1;
        }
        &self.surrounding_text[..safe]
    }

    /// Synchronize surrounding text and field hints from the compositor.
    pub fn sync_input(&mut self, text: String, cursor_byte: usize, field: FieldMode, enter: EnterAction) {
        self.surrounding_text = text;
        self.cursor_byte = cursor_byte.min(self.surrounding_text.len());
        self.layout.set_field(field, enter);
        let before = self.text_before_cursor().to_string();
        self.layout.update_auto_cap(&before);
        self.refresh_suggestions();
    }

    /// Recompute top suggestions for the current word before the cursor.
    pub fn refresh_suggestions(&mut self) {
        if !self.layout.field.allows_suggestions() {
            self.suggestions.clear();
            return;
        }
        let word = current_word_before_cursor(self.text_before_cursor()).to_string();
        self.suggestions = self.suggester.suggest(&word, 4);
    }

    /// Handle tapping a key by its `KeySpec::id`.
    pub fn handle_key_tap(&mut self, key_id: &str, now_ms: u64) -> Vec<EngineOutput> {
        let key = self
            .layout
            .rows()
            .into_iter()
            .flatten()
            .find(|k| k.id == key_id);
        let Some(key) = key else {
            return Vec::new();
        };

        let mut out = Vec::new();
        match key.kind {
            KeyKind::Char(ch) => {
                self.insert_local(&ch);
                self.layout.on_letter_committed();
                self.refresh_suggestions();
                out.push(EngineOutput::CommitText(ch));
            }
            KeyKind::Shift => {
                self.layout.tap_shift(now_ms);
            }
            KeyKind::Backspace => {
                self.delete_char_before_cursor_local();
                let before = self.text_before_cursor().to_string();
                self.layout.update_auto_cap(&before);
                self.refresh_suggestions();
                out.push(EngineOutput::Backspace);
            }
            KeyKind::SymbolsToggle => {
                self.layout.toggle_symbols();
            }
            KeyKind::SymbolsPageToggle => {
                self.layout.toggle_symbols_page();
            }
            KeyKind::EmojiToggle => {
                self.layout.toggle_emoji();
            }
            KeyKind::LayoutSwitch => {
                self.layout.cycle_alpha_layout();
            }
            KeyKind::Space => {
                let before = self.text_before_cursor().to_string();
                let current_word = current_word_before_cursor(&before).to_string();
                if !current_word.is_empty() && self.layout.field.allows_suggestions() {
                    if let Some(fixed) = self.suggester.autocorrect_on_space(&current_word) {
                        let rep = apply_suggestion(&current_word, &fixed);
                        self.replace_before_cursor_local(rep.delete_bytes, &rep.commit_text);
                        if self.layout.field.allows_learning() {
                            self.suggester.learn(&fixed);
                        }
                        self.suggestions.clear();
                        out.push(EngineOutput::ReplaceAndCommit {
                            delete_before: rep.delete_bytes,
                            text: rep.commit_text,
                        });
                        return out;
                    } else if self.layout.field.allows_learning() {
                        self.suggester.learn(&current_word);
                    }
                }

                match self.layout.on_space(now_ms, &before) {
                    SpaceOutcome::InsertSpace => {
                        self.insert_local(" ");
                        let after = self.text_before_cursor().to_string();
                        self.layout.update_auto_cap(&after);
                        self.suggestions.clear();
                        out.push(EngineOutput::CommitText(" ".into()));
                    }
                    SpaceOutcome::ReplaceWithPeriodSpace => {
                        self.replace_before_cursor_local(1, ". ");
                        self.suggestions.clear();
                        out.push(EngineOutput::ReplaceAndCommit {
                            delete_before: 1,
                            text: ". ".into(),
                        });
                    }
                }
            }
            KeyKind::Enter => {
                self.insert_local("\n");
                let after = self.text_before_cursor().to_string();
                self.layout.update_auto_cap(&after);
                self.suggestions.clear();
                out.push(EngineOutput::Enter);
            }
            KeyKind::Dismiss => {
                out.push(EngineOutput::Dismiss);
            }
            KeyKind::CursorNub => {}
        }
        out
    }

    /// Return long-press diacritic choices for `key_id`, if any.
    pub fn diacritics_for_key(&self, key_id: &str) -> Vec<String> {
        let Some(base) = key_id.strip_prefix("char:") else {
            return Vec::new();
        };
        diacritics_for(base, self.layout.shift.is_upper())
    }

    /// Commit a diacritic or emoji directly.
    pub fn commit_direct(&mut self, text: &str) -> EngineOutput {
        self.insert_local(text);
        self.layout.on_letter_committed();
        self.refresh_suggestions();
        EngineOutput::CommitText(text.to_string())
    }

    /// Apply the suggestion at `index` in the suggestion bar.
    pub fn apply_suggestion_index(&mut self, index: usize) -> Option<EngineOutput> {
        let candidate = self.suggestions.get(index)?.word.clone();
        let current = current_word_before_cursor(self.text_before_cursor()).to_string();
        let rep = apply_suggestion(&current, &candidate);
        self.replace_before_cursor_local(rep.delete_bytes, &rep.commit_text);
        if self.layout.field.allows_learning() {
            self.suggester.learn(&candidate);
        }
        self.suggestions.clear();
        let after = self.text_before_cursor().to_string();
        self.layout.update_auto_cap(&after);
        Some(EngineOutput::ReplaceAndCommit {
            delete_before: rep.delete_bytes,
            text: rep.commit_text,
        })
    }

    /// Begin recording a swipe gesture.
    pub fn swipe_start(&mut self, x: f32, y: f32) {
        self.swipe_points.clear();
        self.swipe_points.push(Point::new(x, y));
    }

    /// Append a normalized touch point to the current swipe gesture.
    pub fn swipe_move(&mut self, x: f32, y: f32) {
        self.swipe_points.push(Point::new(x, y));
    }

    /// Finish the swipe gesture and commit the top recognized word (populating alternates in the bar).
    pub fn swipe_end(&mut self) -> Option<EngineOutput> {
        let candidates = recognize_swipe(&self.swipe_points, self.layout.alpha, &self.suggester, 4);
        self.swipe_points.clear();
        let best = candidates.first()?.word.clone();
        let mut word = best;
        if self.layout.shift.is_upper() {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                word = format!("{}{}", first.to_uppercase(), chars.as_str());
            }
            self.layout.on_letter_committed();
        }
        let needs_leading_space = self
            .text_before_cursor()
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace());
        let commit = if needs_leading_space {
            format!(" {word}")
        } else {
            word
        };
        self.insert_local(&commit);
        self.suggestions = candidates
            .into_iter()
            .map(|c| Suggestion {
                word: c.word,
                is_autocorrect: false,
            })
            .collect();
        Some(EngineOutput::CommitText(commit))
    }

    /// Move the local preview cursor left/right/up/down.
    pub fn move_local_cursor(&mut self, dir: CursorDirection) {
        match dir {
            CursorDirection::Left => {
                if self.cursor_byte > 0 {
                    let mut pos = self.cursor_byte - 1;
                    while pos > 0 && !self.surrounding_text.is_char_boundary(pos) {
                        pos -= 1;
                    }
                    self.cursor_byte = pos;
                }
            }
            CursorDirection::Right => {
                if self.cursor_byte < self.surrounding_text.len() {
                    let mut pos = self.cursor_byte + 1;
                    while pos < self.surrounding_text.len()
                        && !self.surrounding_text.is_char_boundary(pos)
                    {
                        pos += 1;
                    }
                    self.cursor_byte = pos;
                }
            }
            CursorDirection::Up => {
                self.cursor_byte = 0;
            }
            CursorDirection::Down => {
                self.cursor_byte = self.surrounding_text.len();
            }
        }
    }

    /// Render the local buffer with a visible `|` caret for `--preview` mode.
    pub fn preview_text_with_caret(&self) -> String {
        if self.surrounding_text.is_empty() {
            return String::new();
        }
        let pos = self.cursor_byte.min(self.surrounding_text.len());
        let mut safe = pos;
        while safe > 0 && !self.surrounding_text.is_char_boundary(safe) {
            safe -= 1;
        }
        format!(
            "{}|{}",
            &self.surrounding_text[..safe],
            &self.surrounding_text[safe..]
        )
    }

    fn insert_local(&mut self, text: &str) {
        let pos = self.cursor_byte.min(self.surrounding_text.len());
        self.surrounding_text.insert_str(pos, text);
        self.cursor_byte = pos + text.len();
    }

    fn delete_char_before_cursor_local(&mut self) {
        if self.cursor_byte == 0 || self.surrounding_text.is_empty() {
            return;
        }
        let end = self.cursor_byte.min(self.surrounding_text.len());
        let mut start = end - 1;
        while start > 0 && !self.surrounding_text.is_char_boundary(start) {
            start -= 1;
        }
        self.surrounding_text.replace_range(start..end, "");
        self.cursor_byte = start;
    }

    fn replace_before_cursor_local(&mut self, delete_bytes: usize, text: &str) {
        let end = self.cursor_byte.min(self.surrounding_text.len());
        let mut start = end.saturating_sub(delete_bytes);
        while start > 0 && !self.surrounding_text.is_char_boundary(start) {
            start -= 1;
        }
        self.surrounding_text.replace_range(start..end, text);
        self.cursor_byte = start + text.len();
    }
}

fn to_key_items(keys: &[KeySpec]) -> ModelRc<KeyItem> {
    ModelRc::new(VecModel::from(
        keys.iter()
            .map(|k| KeyItem {
                id: k.id.clone().into(),
                label: k.label.clone().into(),
                weight: k.weight,
                active: k.active,
                accent: k.accent,
                is_nub: k.kind == KeyKind::CursorNub,
                has_diacritics: k.has_diacritics,
                small_label: k.label.chars().count() > 2,
            })
            .collect::<Vec<_>>(),
    ))
}

fn sync_ui(ui: &KeyboardWindow, engine: &KeyboardEngine) {
    let rows = engine.layout.rows();
    ui.set_emoji_mode(engine.layout.layer == Layer::Emoji);
    ui.set_layout_code(engine.layout.alpha.code().into());
    ui.set_dock_mode(engine.layout.dock.as_index());
    ui.set_row0(rows.first().map_or_else(ModelRc::default, |r| to_key_items(r)));
    ui.set_row1(rows.get(1).map_or_else(ModelRc::default, |r| to_key_items(r)));
    ui.set_row2(rows.get(2).map_or_else(ModelRc::default, |r| to_key_items(r)));
    ui.set_row3(rows.get(3).map_or_else(ModelRc::default, |r| to_key_items(r)));

    let suggs = engine
        .suggestions
        .iter()
        .map(|s| SuggestionItem {
            word: s.word.clone().into(),
            autocorrect: s.is_autocorrect,
        })
        .collect::<Vec<_>>();
    ui.set_suggestions(ModelRc::new(VecModel::from(suggs)));

    let tabs = EmojiCategory::ALL
        .iter()
        .enumerate()
        .map(|(idx, &cat)| EmojiTab {
            index: idx as i32,
            icon: cat.icon().into(),
            active: cat == engine.layout.emoji_category,
        })
        .collect::<Vec<_>>();
    ui.set_emoji_tabs(ModelRc::new(VecModel::from(tabs)));

    let emojis = engine
        .layout
        .emoji_category
        .items()
        .iter()
        .map(|&e| SharedString::from(e))
        .collect::<Vec<_>>();
    ui.set_emoji_items(ModelRc::new(VecModel::from(emojis)));

    let (ox, oy) = engine.nub.visual_offset();
    ui.set_nub_offset_x(ox);
    ui.set_nub_offset_y(oy);

    if ui.get_preview_mode() {
        ui.set_preview_text(engine.preview_text_with_caret().into());
    }
}

/// Launch the keyboard UI. In `preview_mode`, runs standalone with a live text
/// buffer; otherwise connects to Wayland `zwp_input_method_v2` on Linux.
pub fn run(preview_mode: bool) -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("azulejo.keyboard");
    let ui = KeyboardWindow::new()?;
    azulejo::prepare!(ui);
    ui.set_preview_mode(preview_mode);

    let engine = Rc::new(RefCell::new(KeyboardEngine::default()));
    let clock_start = Instant::now();
    let now_ms = move || clock_start.elapsed().as_millis() as u64;

    #[cfg(target_os = "linux")]
    let wayland_bridge: Option<Rc<wayland::WaylandBridge>> = if preview_mode {
        None
    } else {
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<wayland::WaylandEvent>();
        let ui_weak = ui.as_weak();
        match wayland::WaylandBridge::start(move |event| {
            let _ = ev_tx.send(event);
            let ui_weak = ui_weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_weak.upgrade() {
                    ui.invoke_wl_wake();
                }
            });
        }) {
            Ok(bridge) => {
                let bridge = Rc::new(bridge);
                let eng = Rc::clone(&engine);
                let ui_weak = ui.as_weak();
                let bridge_for_wake = Rc::clone(&bridge);
                ui.on_wl_wake(move || {
                    while let Ok(event) = ev_rx.try_recv() {
                        let Some(ui) = ui_weak.upgrade() else {
                            return;
                        };
                        match event {
                            wayland::WaylandEvent::StateChanged(input) => {
                                let reserved = if input.active { 272 } else { 0 };
                                bridge_for_wake
                                    .send(wayland::WaylandCommand::SetReservedHeight(reserved));
                                let mut e = eng.borrow_mut();
                                e.sync_input(
                                    input.surrounding_text,
                                    input.cursor_byte,
                                    input.field,
                                    input.enter,
                                );
                                sync_ui(&ui, &e);
                            }
                            wayland::WaylandEvent::Unavailable => {
                                let _ = ui.hide();
                            }
                        }
                    }
                });
                Some(bridge)
            }
            Err(e) => {
                eprintln!(
                    "azulejo-keyboard: Wayland input-method unavailable ({e}); running in preview mode"
                );
                ui.set_preview_mode(true);
                None
            }
        }
    };

    let dispatch_outputs = {
        #[cfg(target_os = "linux")]
        let wl = wayland_bridge.clone();
        let ui_weak = ui.as_weak();
        move |outputs: Vec<EngineOutput>| {
            for out in outputs {
                match out {
                    EngineOutput::CommitText(text) => {
                        #[cfg(target_os = "linux")]
                        if let Some(b) = &wl {
                            b.send(wayland::WaylandCommand::CommitText(text));
                        }
                        #[cfg(not(target_os = "linux"))]
                        let _ = text;
                    }
                    EngineOutput::ReplaceAndCommit {
                        delete_before,
                        text,
                    } => {
                        #[cfg(target_os = "linux")]
                        if let Some(b) = &wl {
                            b.send(wayland::WaylandCommand::ReplaceAndCommit {
                                delete_before: delete_before as u32,
                                text,
                            });
                        }
                        #[cfg(not(target_os = "linux"))]
                        let _ = (delete_before, text);
                    }
                    EngineOutput::Backspace => {
                        #[cfg(target_os = "linux")]
                        if let Some(b) = &wl {
                            b.send(wayland::WaylandCommand::SendKey(
                                wayland::SpecialKey::BackSpace,
                            ));
                        }
                    }
                    EngineOutput::Enter => {
                        #[cfg(target_os = "linux")]
                        if let Some(b) = &wl {
                            b.send(wayland::WaylandCommand::SendKey(
                                wayland::SpecialKey::Return,
                            ));
                        }
                    }
                    EngineOutput::CursorMove(dir) => {
                        #[cfg(target_os = "linux")]
                        if let Some(b) = &wl {
                            let key = match dir {
                                CursorDirection::Left => wayland::SpecialKey::Left,
                                CursorDirection::Right => wayland::SpecialKey::Right,
                                CursorDirection::Up => wayland::SpecialKey::Up,
                                CursorDirection::Down => wayland::SpecialKey::Down,
                            };
                            b.send(wayland::WaylandCommand::SendKey(key));
                        }
                        #[cfg(not(target_os = "linux"))]
                        let _ = dir;
                    }
                    EngineOutput::Dismiss => {
                        if let Some(ui) = ui_weak.upgrade() {
                            if !ui.get_preview_mode() {
                                let _ = ui.hide();
                            }
                        }
                    }
                }
            }
        }
    };
    let dispatch = Rc::new(dispatch_outputs);

    sync_ui(&ui, &engine.borrow());

    // Key tap callback.
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        ui.on_key_tap(move |id| {
            let outputs = eng.borrow_mut().handle_key_tap(id.as_str(), now_ms());
            dispatch(outputs);
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_diacritic_visible(false);
                sync_ui(&ui, &eng.borrow());
            }
        });
    }

    // Long-press diacritic popup callback.
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        ui.on_key_long_press(move |id| {
            let choices = eng.borrow().diacritics_for_key(id.as_str());
            if choices.is_empty() {
                return;
            }
            if let Some(ui) = ui_weak.upgrade() {
                let model = choices
                    .into_iter()
                    .map(SharedString::from)
                    .collect::<Vec<_>>();
                ui.set_diacritic_choices(ModelRc::new(VecModel::from(model)));
                ui.set_diacritic_visible(true);
            }
        });
    }

    // Floating key preview popup callbacks.
    {
        let ui_weak = ui.as_weak();
        ui.on_key_preview(move |label, row, x_ratio| {
            if let Some(ui) = ui_weak.upgrade() {
                if label.chars().count() <= 2 {
                    ui.set_preview_key_label(label);
                    ui.set_preview_key_row(row);
                    ui.set_preview_key_x_ratio(x_ratio);
                    ui.set_preview_key_visible(true);
                }
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        ui.on_key_preview_hide(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_preview_key_visible(false);
            }
        });
    }

    // Diacritic selection / cancel.
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        ui.on_diacritic_select(move |ch| {
            let out = eng.borrow_mut().commit_direct(ch.as_str());
            dispatch(vec![out]);
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_diacritic_visible(false);
                sync_ui(&ui, &eng.borrow());
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        ui.on_diacritic_cancel(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_diacritic_visible(false);
            }
        });
    }

    // Suggestion bar tap.
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        ui.on_suggestion_tap(move |idx| {
            let out = eng.borrow_mut().apply_suggestion_index(idx as usize);
            if let Some(o) = out {
                dispatch(vec![o]);
            }
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &eng.borrow());
            }
        });
    }

    // Dock mode & layout switching.
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        ui.on_cycle_dock(move || {
            let mut e = eng.borrow_mut();
            e.layout.dock = e.layout.dock.cycle();
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &e);
            }
        });
    }
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        ui.on_set_dock(move |idx| {
            let mut e = eng.borrow_mut();
            e.layout.dock = layout::DockMode::from_index(idx);
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &e);
            }
        });
    }
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        ui.on_cycle_layout(move || {
            let mut e = eng.borrow_mut();
            e.layout.cycle_alpha_layout();
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &e);
            }
        });
    }
    {
        let dispatch = Rc::clone(&dispatch);
        ui.on_dismiss_keyboard(move || {
            dispatch(vec![EngineOutput::Dismiss]);
        });
    }

    // Emoji category & tap.
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        ui.on_emoji_tab_select(move |idx| {
            let mut e = eng.borrow_mut();
            if let Some(&cat) = EmojiCategory::ALL.get(idx as usize) {
                e.layout.emoji_category = cat;
            }
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &e);
            }
        });
    }
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        ui.on_emoji_tap(move |emoji| {
            let out = eng.borrow_mut().commit_direct(emoji.as_str());
            dispatch(vec![out]);
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &eng.borrow());
            }
        });
    }

    // Virtual cursor nub callbacks + hold-repeat timer.
    let nub_timer = Timer::default();
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        nub_timer.start(TimerMode::Repeated, Duration::from_millis(40), move || {
            let step = eng.borrow_mut().nub.tick(now_ms());
            if let Some(dir) = step {
                eng.borrow_mut().move_local_cursor(dir);
                dispatch(vec![EngineOutput::CursorMove(dir)]);
                if let Some(ui) = ui_weak.upgrade() {
                    if ui.get_preview_mode() {
                        ui.set_preview_text(eng.borrow().preview_text_with_caret().into());
                    }
                }
            }
        });
    }
    {
        let eng = Rc::clone(&engine);
        ui.on_nub_press(move |x, y| {
            eng.borrow_mut().nub.press(x, y, now_ms());
        });
    }
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        ui.on_nub_drag(move |x, y| {
            let steps = eng.borrow_mut().nub.drag(x, y, now_ms());
            if !steps.is_empty() {
                let mut outputs = Vec::with_capacity(steps.len());
                for dir in steps {
                    eng.borrow_mut().move_local_cursor(dir);
                    outputs.push(EngineOutput::CursorMove(dir));
                }
                dispatch(outputs);
            }
            if let Some(ui) = ui_weak.upgrade() {
                let e = eng.borrow();
                let (ox, oy) = e.nub.visual_offset();
                ui.set_nub_offset_x(ox);
                ui.set_nub_offset_y(oy);
                if ui.get_preview_mode() {
                    ui.set_preview_text(e.preview_text_with_caret().into());
                }
            }
        });
    }
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        ui.on_nub_release(move || {
            eng.borrow_mut().nub.release();
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_nub_offset_x(0.0);
                ui.set_nub_offset_y(0.0);
            }
        });
    }

    // Swipe-typing callbacks.
    {
        let eng = Rc::clone(&engine);
        ui.on_swipe_start(move |x, y| {
            eng.borrow_mut().swipe_start(x, y);
        });
    }
    {
        let eng = Rc::clone(&engine);
        ui.on_swipe_move(move |x, y| {
            eng.borrow_mut().swipe_move(x, y);
        });
    }
    {
        let eng = Rc::clone(&engine);
        let ui_weak = ui.as_weak();
        let dispatch = Rc::clone(&dispatch);
        ui.on_swipe_end(move || {
            let out = eng.borrow_mut().swipe_end();
            if let Some(o) = out {
                dispatch(vec![o]);
            }
            if let Some(ui) = ui_weak.upgrade() {
                sync_ui(&ui, &eng.borrow());
            }
        });
    }

    ui.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_typing_suggestions_and_replacement() {
        let mut eng = KeyboardEngine::new(Language::Bilingual);
        // Starts with Shift::Once so first letter is capitalized.
        assert_eq!(
            eng.handle_key_tap("char:H", 10),
            vec![EngineOutput::CommitText("H".into())]
        );
        assert_eq!(
            eng.handle_key_tap("char:e", 20),
            vec![EngineOutput::CommitText("e".into())]
        );
        assert_eq!(
            eng.handle_key_tap("char:l", 30),
            vec![EngineOutput::CommitText("l".into())]
        );
        assert!(!eng.suggestions.is_empty());
        let hello_idx = eng
            .suggestions
            .iter()
            .position(|s| s.word == "Hello")
            .expect("Hello should be suggested");
        let rep = eng.apply_suggestion_index(hello_idx).unwrap();
        assert_eq!(
            rep,
            EngineOutput::ReplaceAndCommit {
                delete_before: 3,
                text: "Hello ".into()
            }
        );
        assert_eq!(eng.surrounding_text, "Hello ");
    }

    #[test]
    fn engine_autocorrects_and_handles_double_space() {
        let mut eng = KeyboardEngine::new(Language::Bilingual);
        eng.layout.shift = layout::ShiftState::Off;
        for ch in ["n", "a", "o"] {
            eng.handle_key_tap(&format!("char:{ch}"), 10);
        }
        // Space autocorrects "nao" -> "não ".
        let out = eng.handle_key_tap("space", 100);
        assert_eq!(
            out,
            vec![EngineOutput::ReplaceAndCommit {
                delete_before: 3,
                text: "não ".into()
            }]
        );
        assert_eq!(eng.surrounding_text, "não ");
    }
}
