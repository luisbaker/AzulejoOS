// SPDX-License-Identifier: MIT
//! Calculator app: arithmetic, percent, sign, backspace and persistent local history.

pub mod calc;

use std::{cell::RefCell, rc::Rc};

use azulejo::tr;
use slint::ComponentHandle;

use crate::calc::{CalcError, Calculator, HistoryStore, Op};

slint::include_modules!();

struct State {
    calc: Calculator,
    history: HistoryStore,
    decimal_comma: bool,
}

impl State {
    fn sync(&self, ui: &MainWindow) {
        let (display, is_error) = match self.calc.error() {
            Some(CalcError::DivideByZero) => (tr("Cannot divide by zero"), true),
            Some(CalcError::OutOfRange) => (tr("Result is out of range"), true),
            None => (self.calc.display_value(self.decimal_comma), false),
        };
        ui.set_display(display.into());
        ui.set_expression(self.calc.expression_line(self.decimal_comma).into());
        ui.set_has_error(is_error);
        ui.set_decimal_label(if self.decimal_comma { "," } else { "." }.into());
        ui.set_history(azulejo::list(self.history.entries().iter().map(|e| {
            let expr = if self.decimal_comma { e.expression.replace('.', ",") } else { e.expression.clone() };
            let res = if self.decimal_comma { e.result.replace('.', ",") } else { e.result.clone() };
            HistoryRow { expression: expr.into(), result: res.into() }
        })));
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let decimal_comma = azulejo::lang::locale().starts_with("pt");
    let state = Rc::new(RefCell::new(State {
        calc: Calculator::new(),
        history: HistoryStore::open(),
        decimal_comma,
    }));
    state.borrow().sync(&ui);

    ui.on_press_key({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |key| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            let saved = match key.as_str() {
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                    s.calc.digit(key.chars().next().unwrap());
                    true
                }
                "." | "," => {
                    s.calc.decimal();
                    true
                }
                "+" => {
                    s.calc.operator(Op::Add);
                    true
                }
                "-" | "−" => {
                    s.calc.operator(Op::Sub);
                    true
                }
                "*" | "×" => {
                    s.calc.operator(Op::Mul);
                    true
                }
                "/" | "÷" => {
                    s.calc.operator(Op::Div);
                    true
                }
                "%" => {
                    s.calc.percent();
                    true
                }
                "±" => {
                    s.calc.toggle_sign();
                    true
                }
                "backspace" => {
                    s.calc.backspace();
                    true
                }
                "CE" => {
                    s.calc.clear_entry();
                    true
                }
                "C" => {
                    s.calc.clear_all();
                    true
                }
                "=" => {
                    if let Some(entry) = s.calc.equals() {
                        s.history.push(entry)
                    } else {
                        true
                    }
                }
                _ => true,
            };
            if !saved {
                ui.global::<App>().invoke_say(tr("History couldn't be saved").into());
            }
            s.sync(&ui);
        }
    });

    ui.on_use_history({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if let Some(entry) = s.history.entries().get(index as usize).cloned() {
                s.calc.use_value(&entry.result);
                s.sync(&ui);
                ui.set_tab(0);
            }
        }
    });

    ui.on_clear_history({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if s.history.entries().is_empty() {
                return;
            }
            let saved = s.history.clear();
            s.sync(&ui);
            if saved {
                ui.global::<App>().invoke_offer(tr("History cleared").into(), tr("undo").into());
            } else {
                ui.global::<App>().invoke_say(tr("History couldn't be saved").into());
            }
        }
    });

    ui.global::<App>().on_acted({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut s = state.borrow_mut();
            if !s.history.undo_clear() {
                ui.global::<App>().invoke_say(tr("History couldn't be saved").into());
            }
            s.sync(&ui);
        }
    });

    Ok(ui)
}
