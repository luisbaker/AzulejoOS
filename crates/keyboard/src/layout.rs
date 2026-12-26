// SPDX-License-Identifier: MIT
//! Keyboard layouts, diacritic popups, shift state machine, double-space
//! punctuation and one-handed docking geometry.

/// Double-tap Shift window for Caps Lock (milliseconds).
pub const SHIFT_DOUBLE_TAP_MS: u64 = 350;
/// Double-tap Space window for inserting `". "` (milliseconds).
pub const DOUBLE_SPACE_MS: u64 = 400;

/// Primary alphabetic keyboard layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaLayout {
    Qwerty,
    Azerty,
    Qwertz,
}

impl AlphaLayout {
    pub fn next(self) -> Self {
        match self {
            Self::Qwerty => Self::Azerty,
            Self::Azerty => Self::Qwertz,
            Self::Qwertz => Self::Qwerty,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Qwerty => "QWERTY",
            Self::Azerty => "AZERTY",
            Self::Qwertz => "QWERTZ",
        }
    }

    /// The three alphabetic rows in lowercase for this layout.
    pub fn letter_rows(self) -> [&'static [&'static str]; 3] {
        match self {
            Self::Qwerty => [
                &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
                &["a", "s", "d", "f", "g", "h", "j", "k", "l"],
                &["z", "x", "c", "v", "b", "n", "m"],
            ],
            Self::Azerty => [
                &["a", "z", "e", "r", "t", "y", "u", "i", "o", "p"],
                &["q", "s", "d", "f", "g", "h", "j", "k", "l", "m"],
                &["w", "x", "c", "v", "b", "n", "'"],
            ],
            Self::Qwertz => [
                &["q", "w", "e", "r", "t", "z", "u", "i", "o", "p"],
                &["a", "s", "d", "f", "g", "h", "j", "k", "l"],
                &["y", "x", "c", "v", "b", "n", "m"],
            ],
        }
    }
}

/// Active key layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Alpha,
    Symbols1,
    Symbols2,
    Numpad,
    Emoji,
}

/// Shift state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftState {
    Off,
    Once,
    CapsLock,
}

impl ShiftState {
    pub fn is_upper(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// One-handed docking mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockMode {
    Full,
    Left,
    Right,
}

impl DockMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Full => Self::Right,
            Self::Right => Self::Left,
            Self::Left => Self::Full,
        }
    }

    pub fn as_index(self) -> i32 {
        match self {
            Self::Full => 0,
            Self::Left => 1,
            Self::Right => 2,
        }
    }

    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Left,
            2 => Self::Right,
            _ => Self::Full,
        }
    }

    /// Fraction of the screen width occupied by the key grid.
    pub fn width_fraction(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::Left | Self::Right => 0.82,
        }
    }
}

/// Field input purpose that tunes layout and auto-capitalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldMode {
    Normal,
    Email,
    Url,
    Number,
    Phone,
    Password,
    Name,
}

impl FieldMode {
    pub fn allows_suggestions(self) -> bool {
        !matches!(self, Self::Password | Self::Number | Self::Phone)
    }

    pub fn allows_learning(self) -> bool {
        !matches!(self, Self::Password | Self::Number | Self::Phone | Self::Email | Self::Url)
    }

    pub fn allows_auto_cap(self) -> bool {
        matches!(self, Self::Normal | Self::Name)
    }
}

/// Action label shown on the Enter key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterAction {
    NewLine,
    Next,
    Search,
    Send,
    Done,
    Go,
}

impl EnterAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::NewLine => "↵",
            Self::Next => "next",
            Self::Search => "search",
            Self::Send => "send",
            Self::Done => "done",
            Self::Go => "go",
        }
    }
}

/// Categorized emoji pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmojiCategory {
    Smileys,
    Hands,
    Hearts,
    Nature,
    Food,
    Objects,
}

impl EmojiCategory {
    pub const ALL: [Self; 6] = [
        Self::Smileys,
        Self::Hands,
        Self::Hearts,
        Self::Nature,
        Self::Food,
        Self::Objects,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Self::Smileys => "😀",
            Self::Hands => "👍",
            Self::Hearts => "❤️",
            Self::Nature => "🌿",
            Self::Food => "☕",
            Self::Objects => "📱",
        }
    }

    pub fn items(self) -> &'static [&'static str] {
        match self {
            Self::Smileys => &[
                "😀", "😁", "😂", "🤣", "😊", "😉", "😍", "😘",
                "😎", "🤔", "😐", "🙄", "😮", "😢", "😭", "😡",
                "🤯", "😴", "🥳", "🤗", "😬", "😇", "🙃", "🫠",
            ],
            Self::Hands => &[
                "👍", "👎", "👏", "🙌", "🙏", "🤝", "👋", "✌️",
                "🤞", "🤟", "👌", "🤙", "💪", "🫶", "☝️", "👉",
                "👈", "👆", "👇", "✋", "🖐️", "👊", "✊", "🫡",
            ],
            Self::Hearts => &[
                "❤️", "🧡", "💛", "💚", "💙", "💜", "🖤", "🤍",
                "💔", "❤️‍🔥", "💕", "💖", "✨", "⭐", "🌟", "🔥",
                "🎉", "🎊", "💯", "✅", "❌", "⚠️", "❓", "❗",
            ],
            Self::Nature => &[
                "☀️", "🌤️", "⛅", "🌧️", "⛈️", "❄️", "🌈", "🌙",
                "🌊", "🌿", "🌱", "🌳", "🌸", "🌻", "🌹", "🍀",
                "🐶", "🐱", "🐦", "🐟", "🦋", "🐝", "🌍", "⛰️",
            ],
            Self::Food => &[
                "☕", "🍵", "🍺", "🍷", "🥤", "💧", "🍞", "🥐",
                "🧀", "🍕", "🍔", "🍟", "🌮", "🍣", "🍜", "🥗",
                "🍎", "🍊", "🍋", "🍌", "🍇", "🍓", "🍰", "🍫",
            ],
            Self::Objects => &[
                "📱", "💻", "⌨️", "📷", "🎧", "🔋", "🔌", "💡",
                "📅", "⏰", "📌", "📎", "📝", "✉️", "📦", "🔑",
                "🔒", "🔓", "🏠", "🚗", "✈️", "🚆", "🗺️", "🎵",
            ],
        }
    }
}

/// Functional kind of a key on the grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyKind {
    Char(String),
    Shift,
    Backspace,
    SymbolsToggle,
    SymbolsPageToggle,
    EmojiToggle,
    LayoutSwitch,
    Space,
    Enter,
    CursorNub,
    Dismiss,
}

/// Visual and behavioral specification of a single key.
#[derive(Debug, Clone, PartialEq)]
pub struct KeySpec {
    pub id: String,
    pub label: String,
    pub kind: KeyKind,
    pub weight: f32,
    pub active: bool,
    pub accent: bool,
    pub has_diacritics: bool,
}

impl KeySpec {
    fn char_key(ch: &str, weight: f32) -> Self {
        let has_diacritics = !diacritics_for(ch, false).is_empty();
        Self {
            id: format!("char:{ch}"),
            label: ch.to_string(),
            kind: KeyKind::Char(ch.to_string()),
            weight,
            active: false,
            accent: false,
            has_diacritics,
        }
    }

    fn action(id: &str, label: &str, kind: KeyKind, weight: f32, active: bool, accent: bool) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            kind,
            weight,
            active,
            accent,
            has_diacritics: false,
        }
    }
}

/// Outcome of pressing the space key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceOutcome {
    InsertSpace,
    ReplaceWithPeriodSpace,
}

/// Mutable state of the keyboard layout engine.
#[derive(Debug, Clone)]
pub struct LayoutState {
    pub alpha: AlphaLayout,
    pub layer: Layer,
    pub shift: ShiftState,
    pub dock: DockMode,
    pub field: FieldMode,
    pub enter: EnterAction,
    pub emoji_category: EmojiCategory,
    /// Whether the phone has a font for them.
    pub emoji: bool,
    last_shift_ms: Option<u64>,
    last_space_ms: Option<u64>,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            alpha: AlphaLayout::Qwerty,
            layer: Layer::Alpha,
            shift: ShiftState::Once,
            dock: DockMode::Full,
            field: FieldMode::Normal,
            enter: EnterAction::NewLine,
            emoji_category: EmojiCategory::Smileys,
            emoji: true,
            last_shift_ms: None,
            last_space_ms: None,
        }
    }
}

impl LayoutState {
    /// Handle a tap on the Shift key.
    pub fn tap_shift(&mut self, now_ms: u64) -> ShiftState {
        self.shift = match self.shift {
            ShiftState::Off => {
                self.last_shift_ms = Some(now_ms);
                ShiftState::Once
            }
            ShiftState::Once => {
                let double_tap = self
                    .last_shift_ms
                    .is_some_and(|prev| now_ms.saturating_sub(prev) <= SHIFT_DOUBLE_TAP_MS);
                self.last_shift_ms = None;
                if double_tap {
                    ShiftState::CapsLock
                } else {
                    ShiftState::Off
                }
            }
            ShiftState::CapsLock => {
                self.last_shift_ms = None;
                ShiftState::Off
            }
        };
        self.shift
    }

    /// Called after a letter is inserted; releases single-shot shift.
    pub fn on_letter_committed(&mut self) {
        self.last_space_ms = None;
        if self.shift == ShiftState::Once {
            self.shift = ShiftState::Off;
        }
    }

    /// Update auto-capitalization from the text preceding the cursor.
    pub fn update_auto_cap(&mut self, text_before_cursor: &str) {
        if self.shift == ShiftState::CapsLock {
            return;
        }
        if !self.field.allows_auto_cap() {
            self.shift = ShiftState::Off;
            return;
        }
        let should_cap = if text_before_cursor.is_empty() {
            true
        } else if self.field == FieldMode::Name && text_before_cursor.ends_with(' ') {
            true
        } else {
            text_before_cursor.ends_with('\n')
                || text_before_cursor.ends_with(". ")
                || text_before_cursor.ends_with("! ")
                || text_before_cursor.ends_with("? ")
        };
        self.shift = if should_cap {
            ShiftState::Once
        } else {
            ShiftState::Off
        };
    }

    /// Handle Space tap, supporting double-space-to-period (`". "`).
    pub fn on_space(&mut self, now_ms: u64, text_before_cursor: &str) -> SpaceOutcome {
        let is_double = self
            .last_space_ms
            .is_some_and(|prev| now_ms.saturating_sub(prev) <= DOUBLE_SPACE_MS);
        if is_double && can_insert_period_after_space(text_before_cursor) {
            self.last_space_ms = None;
            if self.field.allows_auto_cap() && self.shift == ShiftState::Off {
                self.shift = ShiftState::Once;
            }
            return SpaceOutcome::ReplaceWithPeriodSpace;
        }
        self.last_space_ms = Some(now_ms);
        SpaceOutcome::InsertSpace
    }

    /// Configure the layout for a newly focused text field.
    pub fn set_field(&mut self, field: FieldMode, enter: EnterAction) {
        self.field = field;
        self.enter = enter;
        self.last_space_ms = None;
        self.layer = match field {
            FieldMode::Number | FieldMode::Phone => Layer::Numpad,
            _ => Layer::Alpha,
        };
        if !field.allows_auto_cap() {
            self.shift = ShiftState::Off;
        }
    }

    /// Toggle between Alpha and Symbols1.
    pub fn toggle_symbols(&mut self) {
        self.layer = match self.layer {
            Layer::Symbols1 | Layer::Symbols2 => Layer::Alpha,
            _ => Layer::Symbols1,
        };
    }

    /// Toggle between Symbols1 and Symbols2.
    pub fn toggle_symbols_page(&mut self) {
        self.layer = match self.layer {
            Layer::Symbols1 => Layer::Symbols2,
            _ => Layer::Symbols1,
        };
    }

    /// Toggle Emoji grid on or off.
    pub fn toggle_emoji(&mut self) {
        self.layer = if self.layer == Layer::Emoji {
            Layer::Alpha
        } else {
            Layer::Emoji
        };
    }

    /// Cycle primary alphabetic layout (QWERTY -> AZERTY -> QWERTZ).
    pub fn cycle_alpha_layout(&mut self) -> AlphaLayout {
        self.alpha = self.alpha.next();
        self.alpha
    }

    /// Build the 4 rows of keys for the active layer.
    pub fn rows(&self) -> Vec<Vec<KeySpec>> {
        match self.layer {
            Layer::Alpha => self.alpha_rows(),
            Layer::Symbols1 => self.symbols1_rows(),
            Layer::Symbols2 => self.symbols2_rows(),
            Layer::Numpad => self.numpad_rows(),
            Layer::Emoji => self.emoji_bottom_only(),
        }
    }

    fn alpha_rows(&self) -> Vec<Vec<KeySpec>> {
        let upper = self.shift.is_upper();
        let letter_rows = self.alpha.letter_rows();
        let map_char = |s: &str| -> KeySpec {
            let label = if upper { s.to_uppercase() } else { s.to_string() };
            let mut key = KeySpec::char_key(&label, 1.0);
            key.has_diacritics = !diacritics_for(s, upper).is_empty();
            key
        };

        let row0: Vec<KeySpec> = letter_rows[0].iter().map(|s| map_char(s)).collect();
        let row1: Vec<KeySpec> = letter_rows[1].iter().map(|s| map_char(s)).collect();

        let shift_label = match self.shift {
            ShiftState::Off => "⇧",
            ShiftState::Once => "⬆",
            ShiftState::CapsLock => "⇪",
        };
        let mut row2 = Vec::with_capacity(letter_rows[2].len() + 2);
        row2.push(KeySpec::action(
            "shift",
            shift_label,
            KeyKind::Shift,
            1.45,
            self.shift != ShiftState::Off,
            self.shift == ShiftState::CapsLock,
        ));
        for s in letter_rows[2] {
            row2.push(map_char(s));
        }
        row2.push(KeySpec::action(
            "backspace",
            "⌫",
            KeyKind::Backspace,
            1.45,
            false,
            false,
        ));

        let extra_left = match self.field {
            FieldMode::Email => KeySpec::char_key("@", 1.0),
            FieldMode::Url => KeySpec::char_key("/", 1.0),
            _ if !self.emoji => KeySpec::char_key(",", 1.0),
            _ => KeySpec::action("emoji", "☺", KeyKind::EmojiToggle, 1.0, false, false),
        };

        let row3 = vec![
            KeySpec::action("symbols", "&123", KeyKind::SymbolsToggle, 1.45, false, false),
            extra_left,
            KeySpec::action("nub", "●", KeyKind::CursorNub, 0.9, false, true),
            KeySpec::action("space", self.alpha.code(), KeyKind::Space, 3.65, false, false),
            KeySpec::char_key(".", 1.0),
            KeySpec::action("enter", self.enter.label(), KeyKind::Enter, 1.6, false, true),
        ];

        vec![row0, row1, row2, row3]
    }

    fn symbols1_rows(&self) -> Vec<Vec<KeySpec>> {
        let row0 = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
            .into_iter()
            .map(|c| KeySpec::char_key(c, 1.0))
            .collect();
        let row1 = ["@", "#", "€", "_", "&", "-", "+", "(", ")", "/"]
            .into_iter()
            .map(|c| KeySpec::char_key(c, 1.0))
            .collect();
        let mut row2 = vec![KeySpec::action(
            "sym-page",
            "1/2",
            KeyKind::SymbolsPageToggle,
            1.45,
            false,
            false,
        )];
        for c in ["*", "\"", "'", ":", ";", "!", "?"] {
            row2.push(KeySpec::char_key(c, 1.0));
        }
        row2.push(KeySpec::action(
            "backspace",
            "⌫",
            KeyKind::Backspace,
            1.45,
            false,
            false,
        ));
        let row3 = vec![
            KeySpec::action("alpha", "abc", KeyKind::SymbolsToggle, 1.45, false, false),
            KeySpec::char_key(",", 1.0),
            KeySpec::action("nub", "●", KeyKind::CursorNub, 0.9, false, true),
            KeySpec::action("space", "space", KeyKind::Space, 3.65, false, false),
            KeySpec::char_key(".", 1.0),
            KeySpec::action("enter", self.enter.label(), KeyKind::Enter, 1.6, false, true),
        ];
        vec![row0, row1, row2, row3]
    }

    fn symbols2_rows(&self) -> Vec<Vec<KeySpec>> {
        let row0 = ["~", "`", "|", "•", "√", "π", "÷", "×", "§", "∆"]
            .into_iter()
            .map(|c| KeySpec::char_key(c, 1.0))
            .collect();
        let row1 = ["£", "¢", "$", "¥", "^", "°", "=", "{", "}", "\\"]
            .into_iter()
            .map(|c| KeySpec::char_key(c, 1.0))
            .collect();
        let mut row2 = vec![KeySpec::action(
            "sym-page",
            "2/2",
            KeyKind::SymbolsPageToggle,
            1.45,
            true,
            false,
        )];
        for c in ["%", "©", "®", "™", "✓", "[", "]"] {
            row2.push(KeySpec::char_key(c, 1.0));
        }
        row2.push(KeySpec::action(
            "backspace",
            "⌫",
            KeyKind::Backspace,
            1.45,
            false,
            false,
        ));
        let row3 = vec![
            KeySpec::action("alpha", "abc", KeyKind::SymbolsToggle, 1.45, false, false),
            KeySpec::char_key("<", 1.0),
            KeySpec::action("nub", "●", KeyKind::CursorNub, 0.9, false, true),
            KeySpec::action("space", "space", KeyKind::Space, 3.65, false, false),
            KeySpec::char_key(">", 1.0),
            KeySpec::action("enter", self.enter.label(), KeyKind::Enter, 1.6, false, true),
        ];
        vec![row0, row1, row2, row3]
    }

    fn numpad_rows(&self) -> Vec<Vec<KeySpec>> {
        let row0 = vec![
            KeySpec::char_key("1", 1.0),
            KeySpec::char_key("2", 1.0),
            KeySpec::char_key("3", 1.0),
            KeySpec::char_key("-", 0.8),
        ];
        let row1 = vec![
            KeySpec::char_key("4", 1.0),
            KeySpec::char_key("5", 1.0),
            KeySpec::char_key("6", 1.0),
            KeySpec::char_key("+", 0.8),
        ];
        let row2 = vec![
            KeySpec::char_key("7", 1.0),
            KeySpec::char_key("8", 1.0),
            KeySpec::char_key("9", 1.0),
            KeySpec::action("backspace", "⌫", KeyKind::Backspace, 0.8, false, false),
        ];
        let row3 = vec![
            KeySpec::char_key("*", 1.0),
            KeySpec::char_key("0", 1.0),
            KeySpec::char_key("#", 1.0),
            KeySpec::action("enter", self.enter.label(), KeyKind::Enter, 0.8, false, true),
        ];
        vec![row0, row1, row2, row3]
    }

    fn emoji_bottom_only(&self) -> Vec<Vec<KeySpec>> {
        vec![vec![
            KeySpec::action("alpha", "abc", KeyKind::EmojiToggle, 1.5, false, false),
            KeySpec::action("space", "space", KeyKind::Space, 4.0, false, false),
            KeySpec::action("backspace", "⌫", KeyKind::Backspace, 1.5, false, false),
            KeySpec::action("enter", self.enter.label(), KeyKind::Enter, 1.5, false, true),
        ]]
    }
}

/// Long-press diacritic and punctuation alternatives for a base key.
pub fn diacritics_for(base: &str, uppercase: bool) -> Vec<String> {
    let lower = base.to_lowercase();
    let list: &[&str] = match lower.as_str() {
        "a" => &["á", "à", "ã", "â", "ä", "å", "æ"],
        "e" => &["é", "è", "ê", "ë"],
        "i" => &["í", "ì", "î", "ï"],
        "o" => &["ó", "ò", "õ", "ô", "ö", "ø"],
        "u" => &["ú", "ù", "û", "ü"],
        "c" => &["ç", "ć", "č"],
        "n" => &["ñ", "ń"],
        "s" => &["ß", "ś", "š"],
        "y" => &["ý", "ÿ"],
        "z" => &["ž", "ź"],
        "d" => &["ð"],
        "." => &[",", "?", "!", "@", ":", ";", "-", "/"],
        "-" => &["–", "—", "_"],
        "€" | "$" => &["€", "$", "£", "¥", "¢"],
        _ => &[],
    };
    list.iter()
        .map(|s| {
            if uppercase && *s != "ß" {
                s.to_uppercase()
            } else {
                (*s).to_string()
            }
        })
        .collect()
}

fn can_insert_period_after_space(text_before_cursor: &str) -> bool {
    let Some(stripped) = text_before_cursor.strip_suffix(' ') else {
        return false;
    };
    stripped
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_state_machine_and_caps_lock() {
        let mut st = LayoutState {
            shift: ShiftState::Off,
            ..LayoutState::default()
        };
        // Off -> Once
        assert_eq!(st.tap_shift(100), ShiftState::Once);
        // Single-shot releases after committing a letter
        st.on_letter_committed();
        assert_eq!(st.shift, ShiftState::Off);

        // Double-tap within 350 ms -> CapsLock
        assert_eq!(st.tap_shift(1000), ShiftState::Once);
        assert_eq!(st.tap_shift(1200), ShiftState::CapsLock);
        // CapsLock stays active after committing a letter
        st.on_letter_committed();
        assert_eq!(st.shift, ShiftState::CapsLock);
        // Tap again -> Off
        assert_eq!(st.tap_shift(1500), ShiftState::Off);

        // Slow second tap (> 350 ms) turns Shift off instead of CapsLock
        assert_eq!(st.tap_shift(2000), ShiftState::Once);
        assert_eq!(st.tap_shift(2600), ShiftState::Off);
    }

    #[test]
    fn auto_capitalize_rules() {
        let mut st = LayoutState::default();
        st.update_auto_cap("");
        assert_eq!(st.shift, ShiftState::Once);

        st.update_auto_cap("Hello ");
        assert_eq!(st.shift, ShiftState::Off);

        st.update_auto_cap("Hello. ");
        assert_eq!(st.shift, ShiftState::Once);

        st.update_auto_cap("Really? ");
        assert_eq!(st.shift, ShiftState::Once);

        st.set_field(FieldMode::Password, EnterAction::Done);
        st.update_auto_cap("");
        assert_eq!(st.shift, ShiftState::Off);

        st.set_field(FieldMode::Name, EnterAction::Next);
        st.update_auto_cap("Maria ");
        assert_eq!(st.shift, ShiftState::Once);
    }

    #[test]
    fn double_space_inserts_period_and_capitalizes() {
        let mut st = LayoutState {
            shift: ShiftState::Off,
            ..LayoutState::default()
        };
        assert_eq!(st.on_space(100, "hello"), SpaceOutcome::InsertSpace);
        assert_eq!(
            st.on_space(300, "hello "),
            SpaceOutcome::ReplaceWithPeriodSpace
        );
        assert_eq!(st.shift, ShiftState::Once);

        // Not triggered if text already ends with punctuation + space
        assert_eq!(st.on_space(500, "hello."), SpaceOutcome::InsertSpace);
        assert_eq!(st.on_space(600, "hello. "), SpaceOutcome::InsertSpace);
    }

    #[test]
    fn diacritics_cover_portuguese_french_spanish() {
        let a = diacritics_for("a", false);
        assert!(a.contains(&"á".to_string()));
        assert!(a.contains(&"à".to_string()));
        assert!(a.contains(&"ã".to_string()));
        assert!(a.contains(&"â".to_string()));
        assert!(a.contains(&"ä".to_string()));

        let c_upper = diacritics_for("c", true);
        assert!(c_upper.contains(&"Ç".to_string()));

        let n = diacritics_for("n", false);
        assert!(n.contains(&"ñ".to_string()));

        assert!(diacritics_for("k", false).is_empty());
    }

    #[test]
    fn layouts_and_one_handed_docking() {
        let mut st = LayoutState::default();
        assert_eq!(st.alpha, AlphaLayout::Qwerty);
        assert_eq!(st.rows()[0][0].label, "Q"); // auto-cap Once by default

        st.cycle_alpha_layout();
        assert_eq!(st.alpha, AlphaLayout::Azerty);
        assert_eq!(st.rows()[0][0].label, "A");

        st.cycle_alpha_layout();
        assert_eq!(st.alpha, AlphaLayout::Qwertz);
        assert_eq!(st.rows()[0][5].label, "Z");

        st.toggle_symbols();
        assert_eq!(st.layer, Layer::Symbols1);
        assert_eq!(st.rows()[0][0].label, "1");

        st.toggle_symbols_page();
        assert_eq!(st.layer, Layer::Symbols2);
        assert_eq!(st.rows()[0][0].label, "~");

        st.set_field(FieldMode::Phone, EnterAction::Done);
        assert_eq!(st.layer, Layer::Numpad);
        assert_eq!(st.rows().len(), 4);

        assert_eq!(st.dock.width_fraction(), 1.0);
        st.dock = st.dock.cycle();
        assert_eq!(st.dock, DockMode::Right);
        assert!(st.dock.width_fraction() < 0.9);
        st.dock = st.dock.cycle();
        assert_eq!(st.dock, DockMode::Left);
        st.dock = st.dock.cycle();
        assert_eq!(st.dock, DockMode::Full);
    }
}
