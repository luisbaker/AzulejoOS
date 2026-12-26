// SPDX-License-Identifier: MIT
use azulejo::{contacts::{self, Card}, phone::Contact, tr};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

slint::include_modules!();

#[derive(Default)]
struct Book {
    cards: Vec<Card>,
    selected: Option<usize>,
    deleted: Option<Contact>,
}

fn digits(s: &str) -> String { s.chars().filter(char::is_ascii_digit).collect() }

impl Book {
    fn filter(&self, ui: &MainWindow) {
        let q = ui.get_query().trim().to_lowercase();
        let number = digits(&q);
        ui.set_people(azulejo::list(self.cards.iter().enumerate().filter_map(|(i, card)| {
            let c = card.contact();
            let matches = c.name.to_lowercase().contains(&q)
                || (!number.is_empty() && digits(&c.number).contains(&number));
            matches.then(|| Person { index: i as i32, name: c.name.as_str().into(), number: c.number.as_str().into() })
        })));
    }

    fn refresh(&mut self, ui: &MainWindow) {
        self.cards = contacts::list();
        self.selected = None;
        ui.set_query("".into());
        self.filter(ui);
        ui.global::<App>().set_page(0);
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let book = Rc::new(RefCell::new(Book::default()));
    book.borrow_mut().refresh(&ui);
    ui.on_filter({
        let (weak, book) = (ui.as_weak(), book.clone());
        move || book.borrow().filter(&weak.unwrap())
    });
    ui.on_open({
        let (weak, book) = (ui.as_weak(), book.clone());
        move |index| {
            let ui = weak.unwrap();
            let mut book = book.borrow_mut();
            book.selected = usize::try_from(index).ok().filter(|&i| i < book.cards.len());
            let card = book.selected.map(|i| &book.cards[i]);
            ui.set_existing(card.is_some());
            ui.set_full_name(card.map_or("", |c| c.contact().name.as_str()).into());
            ui.set_number(card.map_or("", |c| c.contact().number.as_str()).into());
            ui.set_name_error("".into());
            ui.set_number_error("".into());
            ui.global::<App>().set_page(if card.is_some_and(|c| !c.editable()) { 2 } else { 1 });
        }
    });
    ui.on_save({
        let (weak, book) = (ui.as_weak(), book.clone());
        move || {
            let ui = weak.unwrap();
            let (name, number) = (ui.get_full_name(), ui.get_number());
            let mut book = book.borrow_mut();
            if !contacts::valid_name(&name) {
                ui.set_name_error(tr("Enter a name.").into());
                return;
            }
            if !contacts::valid_number(&number) {
                ui.set_number_error(tr("Enter a valid phone number.").into());
                return;
            }
            let saved = match book.selected {
                None => contacts::add(&name, &number),
                Some(i) => book.cards[i].update(&name, &number),
            };
            if saved.is_ok() { book.refresh(&ui); }
            else { ui.global::<App>().invoke_say(tr("Couldn't save the contact").into()); }
        }
    });
    ui.on_remove({
        let (weak, book) = (ui.as_weak(), book.clone());
        move || {
            let ui = weak.unwrap();
            let mut book = book.borrow_mut();
            let Some(i) = book.selected else { return };
            if book.cards[i].remove().is_err() {
                ui.global::<App>().invoke_say(tr("Couldn't delete the contact").into());
                return;
            }
            book.deleted = Some(book.cards[i].contact().clone());
            book.refresh(&ui);
            ui.global::<App>().invoke_offer(tr("Contact deleted").into(), tr("undo").into());
        }
    });
    ui.global::<App>().on_acted({
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            let mut book = book.borrow_mut();
            if let Some(c) = &book.deleted {
                if contacts::add(&c.name, &c.number).is_ok() {
                    book.deleted = None;
                    book.refresh(&ui);
                } else { ui.global::<App>().invoke_say(tr("Couldn't save the contact").into()); }
            }
        }
    });
    Ok(ui)
}
