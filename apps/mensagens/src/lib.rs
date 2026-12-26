// SPDX-License-Identifier: MIT
//! The messages app: conversations, one of them, and a new message.

use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};

use azulejo::{phone::Message, tr, Event, Phone, Storage};
use slint::ComponentHandle;

slint::include_modules!();

fn stamp(m: &Message) -> String {
    let state = match m.state.as_str() { "sending" => tr("sending"), "failed" => tr("not sent"), _ => return azulejo::when(m.at) };
    format!("{state} · {}", azulejo::when(m.at))
}

/// What was written and not sent: by conversation, and "to", "chosen" and
/// "text" of a new message.
struct Drafts { storage: Storage, all: HashMap<String, String> }
impl Drafts {
    fn open() -> Self {
        let storage = Storage::open("azulejo.mensagens");
        let all = storage.get("drafts").and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
        Drafts { storage, all }
    }
    fn get(&self, key: &str) -> slint::SharedString { self.all.get(key).map(|t| t.into()).unwrap_or_default() }
    fn put(&mut self, texts: &[(&str, &str)]) {
        for (key, text) in texts {
            if text.is_empty() { self.all.remove(*key); } else { self.all.insert(key.to_string(), text.to_string()); }
        }
        if !self.storage.set("drafts", &serde_json::to_string(&self.all).unwrap()) { eprintln!("mensagens: the draft wasn't saved") }
    }
}

/// Everything on the screen again. `open` is the conversation shown.
fn show(ui: &MainWindow, phone: &Phone, open: i64) {
    let all = phone.conversations();
    if ui.global::<App>().get_page() == 1 {
        ui.set_bubbles(azulejo::list(phone.thread(open).iter().map(|m| Bubble {
            body: if m.body.is_empty() { tr("(attachment: open it in the base's app)") } else { m.body.clone() }.into(), at: stamp(m).into(), mine: m.outgoing,
        })));
        // Only what is on the screen counts as read.
        if ui.window().is_visible() && all.iter().any(|c| c.id == open && c.unread > 0) { phone.mark_read(open) }
    }
    ui.set_conversations(azulejo::list(all.into_iter().map(|c| Conversation {
        id: c.id.to_string().into(), name: c.name.into(), body: c.body.split_whitespace().collect::<Vec<_>>().join(" ").into(),
        at: azulejo::when(c.at).into(), unread: c.unread > 0,
    })));
}

fn show_network(ui: &MainWindow, phone: &Phone) {
    let n = phone.network();
    ui.set_notice(n.sms_problem().into());
    ui.set_sim_pin(n.wants_pin());
}

pub fn open(phone: Phone) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let current = Rc::new(Cell::new(0i64));
    let drafts = Rc::new(RefCell::new(Drafts::open()));
    show_network(&ui, &phone);
    show(&ui, &phone, 0);

    // The listener runs on other threads, so it only asks for a refresh.
    ui.global::<Bridge>().on_refresh({
        let (weak, phone, current) = (ui.as_weak(), phone.clone(), current.clone());
        move || {
            let ui = weak.unwrap();
            show_network(&ui, &phone);
            show(&ui, &phone, current.get());
        }
    });
    phone.listen({
        let weak = ui.as_weak();
        move |event| {
            let _ = weak.upgrade_in_event_loop(move |ui| match event {
                Event::Data | Event::Network => ui.global::<Bridge>().invoke_refresh(),
                Event::Failed(why) => ui.global::<App>().invoke_say(why.into()),
                _ => {}
            });
        }
    });
    ui.on_open_sim_pin(|| azulejo::open_sim_pin());

    ui.on_open({
        let (weak, phone, current, drafts) = (ui.as_weak(), phone.clone(), current.clone(), drafts.clone());
        move |id| {
            let Some(c) = phone.conversations().into_iter().find(|c| c.id.to_string() == id.as_str()) else { return };
            let ui = weak.unwrap();
            current.set(c.id);
            ui.set_draft(drafts.borrow().get(&id));
            ui.set_who(c.name.into());
            ui.set_group(c.people > 1);
            ui.global::<App>().set_page(1);
            show(&ui, &phone, c.id);
        }
    });
    ui.on_drafted({
        let (weak, current, drafts) = (ui.as_weak(), current.clone(), drafts.clone());
        move || {
            let ui = weak.unwrap();
            if ui.global::<App>().get_page() == 1 {
                drafts.borrow_mut().put(&[(&current.get().to_string(), &ui.get_draft())]);
            } else {
                drafts.borrow_mut().put(&[("to", &ui.get_to()), ("chosen", &ui.get_chosen()), ("text", &ui.get_text())]);
            }
        }
    });
    let (weak, p, d) = (ui.as_weak(), phone.clone(), drafts.clone());
    ui.on_reply(move || {
        let ui = weak.unwrap();
        if p.reply(current.get(), &ui.get_draft()) {
            ui.set_draft("".into());
            d.borrow_mut().put(&[(&current.get().to_string(), "")]);
        }
    });
    let (weak, d) = (ui.as_weak(), drafts.clone());
    ui.on_compose(move || {
        let ui = weak.unwrap();
        for (key, set) in [("to", MainWindow::set_to as fn(&MainWindow, _)), ("text", MainWindow::set_text), ("chosen", MainWindow::set_chosen)] { set(&ui, d.borrow().get(key)) }
        for clear in [MainWindow::set_to_error, MainWindow::set_text_error] { clear(&ui, "".into()) }
        ui.set_matches(Default::default());
        ui.global::<App>().set_page(2);
    });
    let (weak, p) = (ui.as_weak(), phone.clone());
    ui.on_search(move |q| {
        let q = q.trim().to_lowercase();
        let found = p.contacts().into_iter().filter(|c| !q.is_empty() && c.name.to_lowercase().contains(&q)).take(4);
        weak.unwrap().set_matches(azulejo::list(found.map(|c| Person { name: c.name.into(), number: c.number.into() })));
    });
    let weak = ui.as_weak();
    ui.on_send(move || {
        let ui = weak.unwrap();
        let (to, chosen) = (ui.get_to(), ui.get_chosen());
        let typed = to.chars().any(|c| c.is_ascii_digit()) && to.chars().all(|c| c.is_ascii_digit() || "+ ()-".contains(c));
        let number = if !chosen.is_empty() { chosen } else if typed { to } else { "".into() };
        if number.is_empty() {
            ui.set_to_error(tr("Write a number or choose a person").into());
        } else if ui.get_text().trim().is_empty() {
            ui.set_text_error(tr("The message is empty").into());
        } else if phone.send_text(&number, &ui.get_text()) {
            drafts.borrow_mut().put(&[("to", ""), ("chosen", ""), ("text", "")]);
            ui.global::<App>().set_page(0);
        }
    });
    Ok(ui)
}
