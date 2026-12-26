// SPDX-License-Identifier: MIT
//! Pure calculation engine and local history persistence for Calculator.

use std::{fs, path::PathBuf};

use serde::{Deserialize, Serialize};

const MAX_INPUT_DIGITS: usize = 15;
const MAX_HISTORY: usize = 100;

/// Supported binary arithmetic operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

impl Op {
    pub fn symbol(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "−",
            Op::Mul => "×",
            Op::Div => "÷",
        }
    }
}

/// Reason a calculation could not produce a finite number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcError {
    DivideByZero,
    OutOfRange,
}

/// One completed calculation stored in local history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub expression: String,
    pub result: String,
}

/// Stateful pocket calculator engine.
#[derive(Clone, Debug)]
pub struct Calculator {
    entry: String,
    fresh_entry: bool,
    left: Option<f64>,
    pending_op: Option<Op>,
    last_op: Option<(Op, f64)>,
    last_expr: String,
    error: Option<CalcError>,
}

impl Default for Calculator {
    fn default() -> Self {
        Self::new()
    }
}

impl Calculator {
    pub fn new() -> Self {
        Self {
            entry: "0".into(),
            fresh_entry: true,
            left: None,
            pending_op: None,
            last_op: None,
            last_expr: String::new(),
            error: None,
        }
    }

    pub fn error(&self) -> Option<CalcError> {
        self.error
    }

    /// Current entry formatted with `.` or `,` as the decimal separator.
    pub fn display_value(&self, decimal_comma: bool) -> String {
        if decimal_comma {
            self.entry.replace('.', ",")
        } else {
            self.entry.clone()
        }
    }

    /// Expression line shown above the main readout.
    pub fn expression_line(&self, decimal_comma: bool) -> String {
        let raw = if let (Some(left), Some(op)) = (self.left, self.pending_op) {
            format!("{} {}", format_number(left), op.symbol())
        } else {
            self.last_expr.clone()
        };
        if decimal_comma { raw.replace('.', ",") } else { raw }
    }

    pub fn digit(&mut self, d: char) {
        if !d.is_ascii_digit() {
            return;
        }
        if self.error.is_some() {
            self.clear_all();
        }
        if self.fresh_entry {
            self.entry = d.to_string();
            self.fresh_entry = false;
            if self.pending_op.is_none() {
                self.last_expr.clear();
                self.last_op = None;
            }
            return;
        }
        if self.entry == "0" {
            self.entry = d.to_string();
            return;
        }
        if self.entry == "-0" {
            self.entry = format!("-{d}");
            return;
        }
        let digit_count = self.entry.chars().filter(|c| c.is_ascii_digit()).count();
        if digit_count < MAX_INPUT_DIGITS {
            self.entry.push(d);
        }
    }

    /// Inserts a decimal separator (`.`, also triggered by `,`).
    pub fn decimal(&mut self) {
        if self.error.is_some() {
            self.clear_all();
        }
        if self.fresh_entry {
            self.entry = "0.".into();
            self.fresh_entry = false;
            if self.pending_op.is_none() {
                self.last_expr.clear();
                self.last_op = None;
            }
            return;
        }
        if !self.entry.contains('.') {
            self.entry.push('.');
        }
    }

    pub fn operator(&mut self, op: Op) {
        if self.error.is_some() {
            self.clear_all();
        }
        if self.pending_op.is_some() && self.fresh_entry {
            self.pending_op = Some(op);
            return;
        }
        let current = self.current_value();
        if let (Some(left), Some(prev_op)) = (self.left, self.pending_op) {
            match apply(left, prev_op, current) {
                Ok(result) => {
                    self.left = Some(result);
                    self.entry = format_number(result);
                }
                Err(err) => {
                    self.set_error(err);
                    return;
                }
            }
        } else {
            self.left = Some(current);
        }
        self.pending_op = Some(op);
        self.fresh_entry = true;
        self.last_expr.clear();
        self.last_op = None;
    }

    /// Evaluates the pending (or repeated) operation and returns a history entry on success.
    pub fn equals(&mut self) -> Option<HistoryEntry> {
        if self.error.is_some() {
            self.clear_all();
            return None;
        }
        let (left, op, right) = if let (Some(left), Some(op)) = (self.left, self.pending_op) {
            let right = self.current_value();
            (left, op, right)
        } else if let Some((op, right)) = self.last_op {
            (self.current_value(), op, right)
        } else {
            return None;
        };

        let expression = format!("{} {} {}", format_number(left), op.symbol(), format_number(right));
        match apply(left, op, right) {
            Ok(result) => {
                let formatted = format_number(result);
                self.entry = formatted.clone();
                self.left = None;
                self.pending_op = None;
                self.last_op = Some((op, right));
                self.last_expr = format!("{expression} =");
                self.fresh_entry = true;
                Some(HistoryEntry { expression, result: formatted })
            }
            Err(err) => {
                self.set_error(err);
                None
            }
        }
    }

    /// Converts the current entry to a percentage.
    /// With pending `+` or `−`, computes `left * current / 100`.
    /// Otherwise computes `current / 100`.
    pub fn percent(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        let current = self.current_value();
        let value = match (self.left, self.pending_op) {
            (Some(left), Some(Op::Add | Op::Sub)) => left * (current / 100.0),
            _ => current / 100.0,
        };
        let normalized = normalize(value);
        if !normalized.is_finite() {
            self.set_error(CalcError::OutOfRange);
            return;
        }
        self.entry = format_number(normalized);
        self.fresh_entry = false;
    }

    /// Toggles the sign (`±`) of the current entry.
    pub fn toggle_sign(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        if self.entry == "0" || self.entry == "0." {
            return;
        }
        if let Some(stripped) = self.entry.strip_prefix('-') {
            self.entry = stripped.to_string();
        } else {
            self.entry.insert(0, '-');
        }
        if self.pending_op.is_none() {
            self.last_expr.clear();
        }
    }

    /// Removes the last typed character from the current entry.
    pub fn backspace(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        if self.fresh_entry {
            if self.pending_op.is_none() {
                self.last_expr.clear();
            }
            return;
        }
        self.entry.pop();
        if self.entry.is_empty() || self.entry == "-" || self.entry == "-0" {
            self.entry = "0".into();
            self.fresh_entry = true;
        }
    }

    /// Clears only the current entry (`CE`), preserving any pending operator.
    pub fn clear_entry(&mut self) {
        if self.error.is_some() {
            self.clear_all();
            return;
        }
        self.entry = "0".into();
        self.fresh_entry = true;
    }

    /// Resets the entire calculator state (`C`).
    pub fn clear_all(&mut self) {
        self.entry = "0".into();
        self.fresh_entry = true;
        self.left = None;
        self.pending_op = None;
        self.last_op = None;
        self.last_expr.clear();
        self.error = None;
    }

    /// Loads a previously computed value (e.g. from history) into the current entry.
    pub fn use_value(&mut self, value: &str) {
        let cleaned = value.trim().replace(',', ".");
        if let Ok(parsed) = cleaned.parse::<f64>() {
            if parsed.is_finite() {
                self.error = None;
                self.entry = format_number(normalize(parsed));
                self.fresh_entry = false;
                if self.pending_op.is_none() {
                    self.last_expr.clear();
                    self.last_op = None;
                }
            }
        }
    }

    /// Routes a single key or character into the calculator engine.
    pub fn input_char(&mut self, c: char) -> Option<HistoryEntry> {
        match c {
            '0'..='9' => self.digit(c),
            '.' | ',' => self.decimal(),
            '+' => self.operator(Op::Add),
            '-' | '−' => self.operator(Op::Sub),
            '*' | '×' => self.operator(Op::Mul),
            '/' | '÷' => self.operator(Op::Div),
            '%' => self.percent(),
            '=' | '\r' | '\n' => return self.equals(),
            '\u{8}' => self.backspace(),
            'c' | 'C' => self.clear_all(),
            _ => {}
        }
        None
    }

    fn current_value(&self) -> f64 {
        self.entry.parse::<f64>().unwrap_or(0.0)
    }

    fn set_error(&mut self, err: CalcError) {
        self.entry = "0".into();
        self.fresh_entry = true;
        self.left = None;
        self.pending_op = None;
        self.last_op = None;
        self.last_expr.clear();
        self.error = Some(err);
    }
}

fn apply(left: f64, op: Op, right: f64) -> Result<f64, CalcError> {
    if op == Op::Div && right == 0.0 {
        return Err(CalcError::DivideByZero);
    }
    let raw = match op {
        Op::Add => left + right,
        Op::Sub => left - right,
        Op::Mul => left * right,
        Op::Div => left / right,
    };
    if !raw.is_finite() {
        return Err(CalcError::OutOfRange);
    }
    Ok(normalize(raw))
}

/// Rounds floating-point noise to 12 significant digits so `0.1 + 0.2 == 0.3`.
pub fn normalize(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { 0.0 } else { v };
    }
    let formatted = format!("{v:.11e}");
    let rounded = formatted.parse::<f64>().unwrap_or(v);
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// Formats a finite number cleanly without trailing zeros or `-0`.
pub fn format_number(v: f64) -> String {
    let v = normalize(v);
    if v == 0.0 {
        return "0".into();
    }
    let abs = v.abs();
    if !(1e-9..1e12).contains(&abs) {
        let s = format!("{v:.9e}");
        if let Some((mantissa, exp)) = s.split_once('e') {
            let trimmed = mantissa.trim_end_matches('0').trim_end_matches('.');
            return format!("{trimmed}e{exp}");
        }
        return s;
    }
    // Round to 12 significant digits in decimal representation.
    let exp = abs.log10().floor() as i32;
    let decimals = (11 - exp).clamp(0, 12) as usize;
    let mut s = format!("{v:.decimals$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".into() } else { s }
}

/// Persistent calculation history stored under the app's data folder.
pub struct HistoryStore {
    file: PathBuf,
    entries: Vec<HistoryEntry>,
    cleared: Option<Vec<HistoryEntry>>,
}

impl HistoryStore {
    pub fn open() -> Self {
        Self::at(azulejo::paths::app_data().join("azulejo.calculator").join("history.json"))
    }

    pub fn at(file: PathBuf) -> Self {
        let entries = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<HistoryEntry>>(&text).ok())
            .unwrap_or_default();
        Self { file, entries, cleared: None }
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn push(&mut self, entry: HistoryEntry) -> bool {
        self.cleared = None;
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_HISTORY);
        self.save()
    }

    pub fn clear(&mut self) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        self.cleared = Some(std::mem::take(&mut self.entries));
        self.save()
    }

    pub fn undo_clear(&mut self) -> bool {
        if let Some(prev) = self.cleared.take() {
            self.entries = prev;
            return self.save();
        }
        true
    }

    fn save(&self) -> bool {
        let Ok(json) = serde_json::to_string_pretty(&self.entries) else {
            return false;
        };
        azulejo::paths::write_atomic(&self.file, &json).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_seq(calc: &mut Calculator, seq: &str) -> Option<HistoryEntry> {
        let mut last = None;
        for c in seq.chars() {
            if let Some(h) = calc.input_char(c) {
                last = Some(h);
            }
        }
        last
    }

    #[test]
    fn basic_arithmetic_and_chaining() {
        let mut c = Calculator::new();
        let entry = type_seq(&mut c, "12+8=").unwrap();
        assert_eq!(c.display_value(false), "20");
        assert_eq!(entry.expression, "12 + 8");
        assert_eq!(entry.result, "20");

        // Chained operation: 20 - 5 * 3 = 45
        type_seq(&mut c, "-5*3=");
        assert_eq!(c.display_value(false), "45");

        // Division
        type_seq(&mut c, "/9=");
        assert_eq!(c.display_value(false), "5");
    }

    #[test]
    fn floating_point_precision_clean() {
        let mut c = Calculator::new();
        type_seq(&mut c, "0.1+0.2=");
        assert_eq!(c.display_value(false), "0.3");
        assert_eq!(c.display_value(true), "0,3");

        type_seq(&mut c, "-0.3=");
        assert_eq!(c.display_value(false), "0");
    }

    #[test]
    fn decimal_point_and_decimal_comma_input() {
        let mut c = Calculator::new();
        type_seq(&mut c, "1,5+2.25=");
        assert_eq!(c.display_value(false), "3.75");
        assert_eq!(c.display_value(true), "3,75");
    }

    #[test]
    fn divide_by_zero_sets_error_and_recovers() {
        let mut c = Calculator::new();
        assert!(type_seq(&mut c, "9/0=").is_none());
        assert_eq!(c.error(), Some(CalcError::DivideByZero));
        // Typing a digit clears the error cleanly.
        c.digit('4');
        assert_eq!(c.error(), None);
        assert_eq!(c.display_value(false), "4");
    }

    #[test]
    fn percent_sign_backspace_clear_entry() {
        let mut c = Calculator::new();
        // 200 + 10% = 220
        type_seq(&mut c, "200+10%=");
        assert_eq!(c.display_value(false), "220");

        // Standalone percent: 50% = 0.5
        c.clear_all();
        type_seq(&mut c, "50%");
        assert_eq!(c.display_value(false), "0.5");

        // Sign toggle and backspace
        c.clear_all();
        type_seq(&mut c, "123");
        c.toggle_sign();
        assert_eq!(c.display_value(false), "-123");
        c.backspace();
        assert_eq!(c.display_value(false), "-12");
        c.toggle_sign();
        assert_eq!(c.display_value(false), "12");

        // Clear entry keeps pending operator
        c.operator(Op::Add);
        type_seq(&mut c, "99");
        c.clear_entry();
        assert_eq!(c.display_value(false), "0");
        type_seq(&mut c, "8=");
        assert_eq!(c.display_value(false), "20");
    }

    #[test]
    fn history_persists_and_clears_with_undo() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.json");
        {
            let mut store = HistoryStore::at(file.clone());
            assert!(store.push(HistoryEntry { expression: "2 + 3".into(), result: "5".into() }));
            assert!(store.push(HistoryEntry { expression: "6 × 7".into(), result: "42".into() }));
        }
        let mut reloaded = HistoryStore::at(file);
        assert_eq!(reloaded.entries().len(), 2);
        assert_eq!(reloaded.entries()[0].result, "42");
        assert!(reloaded.clear());
        assert!(reloaded.entries().is_empty());
        assert!(reloaded.undo_clear());
        assert_eq!(reloaded.entries().len(), 2);
    }
}
