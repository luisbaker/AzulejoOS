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
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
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
    /// The box never says what is in it, as most apps' don't. Then nothing that
    /// was typed is replaced, and only what was typed here is known.
    pub blind: bool,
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
            blind: false,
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

    /// What the box says of itself: as it gets the focus (`fresh`), and again
    /// after each change. `text` is what it has around the cursor, if it says so.
    pub fn sync_input(&mut self, fresh: bool, text: Option<(String, usize)>, field: FieldMode, enter: EnterAction) {
        self.blind = text.is_none();
        if let Some((text, cursor)) = text {
            self.surrounding_text = text;
            self.cursor_byte = cursor.min(self.surrounding_text.len());
        } else if fresh {
            self.surrounding_text.clear();
            self.cursor_byte = 0;
        }
        // Not each time, or the page of signs would close after every sign.
        if fresh || (field, enter) != (self.layout.field, self.layout.enter) {
            self.layout.set_field(field, enter);
        }
        if fresh || !self.blind {
            self.auto_cap();
        }
        self.refresh_suggestions();
    }

    /// A capital where a sentence starts. A box that doesn't say what it has may
    /// have half a sentence in it, so there only after a full stop typed here.
    fn auto_cap(&mut self) {
        let before = self.text_before_cursor().to_string();
        if self.blind && before.is_empty() {
            if self.layout.shift == layout::ShiftState::Once {
                self.layout.shift = layout::ShiftState::Off;
            }
        } else {
            self.layout.update_auto_cap(&before);
        }
    }

    /// Recompute top suggestions for the current word before the cursor.
    pub fn refresh_suggestions(&mut self) {
        if !self.layout.field.allows_suggestions() {
            self.suggestions.clear();
            return;
        }
        let word = current_word_before_cursor(self.text_before_cursor()).to_string();
        self.suggestions = self.suggester.suggest(&word, 4);
        if self.blind {
            // Only those that go on from what is written.
            self.suggestions.retain(|s| !word.is_empty() && s.word.starts_with(&word));
            self.suggestions.iter_mut().for_each(|s| s.is_autocorrect = false);
        }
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
                self.auto_cap();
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
                if !current_word.is_empty() && !self.blind && self.layout.field.allows_suggestions() {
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
                        self.auto_cap();
                        self.suggestions.clear();
                        out.push(EngineOutput::CommitText(" ".into()));
                    }
                    SpaceOutcome::ReplaceWithPeriodSpace => {
                        self.replace_before_cursor_local(1, ". ");
                        self.suggestions.clear();
                        if self.blind {
                            // The space before was typed here a moment ago.
                            out.push(EngineOutput::Backspace);
                            out.push(EngineOutput::CommitText(". ".into()));
                        } else {
                            out.push(EngineOutput::ReplaceAndCommit {
                                delete_before: 1,
                                text: ". ".into(),
                            });
                        }
                    }
                }
            }
            KeyKind::Enter => {
                self.insert_local("\n");
                self.auto_cap();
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
        if self.blind {
            let rest = rep.commit_text.strip_prefix(&current)?.to_string();
            self.insert_local(&rest);
            self.suggestions.clear();
            self.auto_cap();
            return Some(EngineOutput::CommitText(rest));
        }
        self.replace_before_cursor_local(rep.delete_bytes, &rep.commit_text);
        if self.layout.field.allows_learning() {
            self.suggester.learn(&candidate);
        }
        self.suggestions.clear();
        self.auto_cap();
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

/// Changes a list where it is. A new one would make its keys anew, and the one
/// under a finger would never know that the finger left.
fn renew<T: Clone + PartialEq + 'static>(old: ModelRc<T>, items: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    if old.row_count() != items.len() {
        return set(ModelRc::new(VecModel::from(items)));
    }
    for (i, item) in items.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&item) {
            old.set_row_data(i, item);
        }
    }
}

fn to_key_items(keys: &[KeySpec]) -> Vec<KeyItem> {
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
        .collect()
}

fn sync_ui(ui: &KeyboardWindow, engine: &KeyboardEngine) {
    let rows = engine.layout.rows();
    let keys = |i: usize| rows.get(i).map(|r| to_key_items(r)).unwrap_or_default();
    ui.set_emoji_mode(engine.layout.layer == Layer::Emoji);
    ui.set_layout_code(engine.layout.alpha.code().into());
    ui.set_dock_mode(engine.layout.dock.as_index());
    renew(ui.get_row0(), keys(0), |m| ui.set_row0(m));
    renew(ui.get_row1(), keys(1), |m| ui.set_row1(m));
    renew(ui.get_row2(), keys(2), |m| ui.set_row2(m));
    renew(ui.get_row3(), keys(3), |m| ui.set_row3(m));

    let suggs = engine
        .suggestions
        .iter()
        .map(|s| SuggestionItem {
            word: s.word.clone().into(),
            autocorrect: s.is_autocorrect,
        })
        .collect::<Vec<_>>();
    renew(ui.get_suggestions(), suggs, |m| ui.set_suggestions(m));

    let tabs = EmojiCategory::ALL
        .iter()
        .enumerate()
        .map(|(idx, &cat)| EmojiTab {
            index: idx as i32,
            icon: cat.icon().into(),
            active: cat == engine.layout.emoji_category,
        })
        .collect::<Vec<_>>();
    renew(ui.get_emoji_tabs(), tabs, |m| ui.set_emoji_tabs(m));

    let emojis = engine
        .layout
        .emoji_category
        .items()
        .iter()
        .map(|&e| SharedString::from(e))
        .collect::<Vec<_>>();
    renew(ui.get_emoji_items(), emojis, |m| ui.set_emoji_items(m));

    let (ox, oy) = engine.nub.visual_offset();
    ui.set_nub_offset_x(ox);
    ui.set_nub_offset_y(oy);

    if ui.get_preview_mode() {
        ui.set_preview_text(engine.preview_text_with_caret().into());
    }
}

/// Whether there is a font with pictures: without one they are empty boxes.
#[cfg(target_os = "linux")]
fn has_emoji() -> bool {
    fn look(dir: &std::path::Path, deep: u8) -> bool {
        std::fs::read_dir(dir).into_iter().flatten().flatten().any(|f| {
            f.file_name().to_string_lossy().to_lowercase().contains("emoji") || (deep > 0 && look(&f.path(), deep - 1))
        })
    }
    look(std::path::Path::new("/usr/share/fonts"), 3)
}

/// The owner's colours, which may have changed since.
fn wear(ui: &KeyboardWindow) {
    let (theme, look) = (ui.global::<Theme>(), azulejo::look());
    theme.set_accent(look.accent);
    theme.set_light(look.light);
    theme.set_high_contrast(look.high_contrast);
}

/// Launch the keyboard UI. In `preview_mode`, runs standalone with a live text
/// buffer; otherwise it is the phone's keyboard, and fails if it can't be.
pub fn run(preview_mode: bool) -> Result<(), slint::PlatformError> {
    // First of all: it takes the place of Slint's own windows.
    #[cfg(target_os = "linux")]
    let board = if preview_mode { None } else { Some(wayland::Board::start().map_err(|e| slint::PlatformError::Other(e.to_string()))?) };
    #[cfg(not(target_os = "linux"))]
    let preview_mode = { let _ = preview_mode; true };   // the only one there is elsewhere
    if preview_mode {
        azulejo::set_app_id("azulejo.keyboard");
    }
    let ui = KeyboardWindow::new()?;
    azulejo::prepare!(ui);
    ui.set_preview_mode(preview_mode);

    let engine = Rc::new(RefCell::new(KeyboardEngine::default()));
    let clock_start = Instant::now();
    let now_ms = move || clock_start.elapsed().as_millis() as u64;

    #[cfg(target_os = "linux")]
    if let Some(board) = &board {
        engine.borrow_mut().layout.emoji = has_emoji();
        let (eng, weak) = (Rc::clone(&engine), ui.as_weak());
        board.listen(move |input| {
            let Some(ui) = weak.upgrade() else { return };
            if input.fresh {
                wear(&ui);
                ui.set_diacritic_visible(false);
                ui.set_preview_key_visible(false);
            }
            eng.borrow_mut().sync_input(input.fresh, input.text, input.field, input.enter);
            sync_ui(&ui, &eng.borrow());
        });
    }
    #[cfg(not(target_os = "linux"))]
    wear(&ui);

    let dispatch_outputs = {
        #[cfg(target_os = "linux")]
        let board = board.clone();
        move |outputs: Vec<EngineOutput>| {
            #[cfg(target_os = "linux")]
            if let Some(b) = &board {
                use wayland::{Command, SpecialKey};
                for out in outputs {
                    b.send(match out {
                        EngineOutput::CommitText(text) => Command::Text(text),
                        EngineOutput::ReplaceAndCommit { delete_before, text } => Command::Replace { delete_before: delete_before as u32, text },
                        EngineOutput::Backspace => Command::Key(SpecialKey::BackSpace),
                        EngineOutput::Enter => Command::Key(SpecialKey::Return),
                        EngineOutput::CursorMove(dir) => Command::Key(match dir {
                            CursorDirection::Left => SpecialKey::Left,
                            CursorDirection::Right => SpecialKey::Right,
                            CursorDirection::Up => SpecialKey::Up,
                            CursorDirection::Down => SpecialKey::Down,
                        }),
                        EngineOutput::Dismiss => Command::Hide,
                    });
                }
            }
            // In the preview the text is only here.
            #[cfg(not(target_os = "linux"))]
            let _ = outputs;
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
    let nub_timer = Rc::new(Timer::default());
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
    // Only while a finger is on it: the phone sleeps in between.
    nub_timer.stop();
    {
        let eng = Rc::clone(&engine);
        let timer = Rc::clone(&nub_timer);
        ui.on_nub_press(move |x, y| {
            timer.restart();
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
        let timer = Rc::clone(&nub_timer);
        ui.on_nub_release(move || {
            timer.stop();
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

    /// Types into a box that never says what it has, and gives what it then holds.
    fn typed(eng: &mut KeyboardEngine, keys: &[&str]) -> String {
        let mut there = String::new();
        for (i, key) in keys.iter().enumerate() {
            for out in eng.handle_key_tap(key, 10 + i as u64 * 100) {
                match out {
                    EngineOutput::CommitText(t) => there.push_str(&t),
                    EngineOutput::Backspace => { there.pop(); }
                    EngineOutput::Enter => there.push('\n'),
                    other => panic!("it doesn't listen to {other:?}"),
                }
                eng.sync_input(false, None, FieldMode::Normal, EnterAction::NewLine);
            }
        }
        there
    }

    #[test]
    fn a_box_that_says_nothing_of_its_text() {
        let mut eng = KeyboardEngine::new(Language::Bilingual);
        eng.sync_input(true, None, FieldMode::Normal, EnterAction::NewLine);
        // No word is written twice, and no capital comes by itself.
        assert_eq!(typed(&mut eng, &["char:n", "char:a", "char:o", "space", "char:o"]), "nao o");
        // Two spaces are a full stop, and a capital follows.
        eng.sync_input(true, None, FieldMode::Normal, EnterAction::NewLine);
        assert_eq!(typed(&mut eng, &["char:o", "char:k", "space", "space", "char:N", "char:o"]), "ok. No");
        // The page of signs stays open until it's closed.
        assert_eq!(typed(&mut eng, &["symbols", "char:1", "char:2", "alpha", "char:x"]), "12x");
        // A suggestion only adds the rest of the word.
        eng.sync_input(true, None, FieldMode::Normal, EnterAction::NewLine);
        typed(&mut eng, &["char:h", "char:e", "char:l"]);
        assert!(eng.suggestions.iter().all(|s| s.word.starts_with("hel")), "{:?}", eng.suggestions);
        let i = eng.suggestions.iter().position(|s| s.word == "hello").unwrap();
        assert_eq!(eng.apply_suggestion_index(i), Some(EngineOutput::CommitText("lo ".into())));
        // Another box starts with nothing of this one.
        eng.sync_input(true, None, FieldMode::Password, EnterAction::Done);
        assert!(eng.surrounding_text.is_empty() && eng.suggestions.is_empty());
    }

    #[test]
    fn a_box_that_says_its_text() {
        let mut eng = KeyboardEngine::new(Language::Bilingual);
        eng.sync_input(true, Some(("Ja nao".into(), 6)), FieldMode::Normal, EnterAction::NewLine);
        assert_eq!(eng.handle_key_tap("space", 10), [EngineOutput::ReplaceAndCommit { delete_before: 3, text: "não ".into() }]);
        eng.sync_input(true, Some((String::new(), 9)), FieldMode::Normal, EnterAction::NewLine);
        assert!(eng.layout.shift.is_upper());
    }

    #[test]
    fn lists_change_where_they_are() {
        let old = ModelRc::new(VecModel::from(vec![1, 2, 3]));
        renew(old.clone(), vec![1, 5, 3], |_| panic!("a new list for the same number of keys"));
        assert_eq!(old.iter().collect::<Vec<_>>(), [1, 5, 3]);
        let mut new = None;
        renew(old, vec![7], |m| new = Some(m));
        assert_eq!(new.unwrap().iter().collect::<Vec<_>>(), [7]);
    }
}
