// SPDX-License-Identifier: MIT
//! The messages app: conversations, one of them, and a new message.

use std::{cell::Cell, rc::Rc};

use azulejo::{phone::Message, tr, Event, Phone};
use slint::ComponentHandle;

slint::include_modules!();

fn stamp(m: &Message) -> String {
    let state = match m.state.as_str() { "sending" => tr("sending"), "failed" => tr("not sent"), _ => return azulejo::when(m.at) };
    format!("{state} · {}", azulejo::when(m.at))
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

pub fn open(phone: Phone) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let current = Rc::new(Cell::new(0i64));
    show(&ui, &phone, 0);

    // The listener runs on other threads, so it only asks for a refresh.
    ui.global::<Bridge>().on_refresh({
        let (weak, phone, current) = (ui.as_weak(), phone.clone(), current.clone());
        move || show(&weak.unwrap(), &phone, current.get())
    });
    phone.listen({
        let weak = ui.as_weak();
        move |event| {
            let _ = weak.upgrade_in_event_loop(move |ui| match event {
                Event::Data => ui.global::<Bridge>().invoke_refresh(),
                Event::Failed(why) => ui.global::<App>().invoke_say(why.into()),
                _ => {}
            });
        }
    });

    ui.on_open({
        let (weak, phone, current) = (ui.as_weak(), phone.clone(), current.clone());
        move |id| {
            let Some(c) = phone.conversations().into_iter().find(|c| c.id.to_string() == id.as_str()) else { return };
            let ui = weak.unwrap();
            if current.replace(c.id) != c.id { ui.set_draft("".into()) }
            ui.set_who(c.name.into());
            ui.set_group(c.people > 1);
            ui.global::<App>().set_page(1);
            show(&ui, &phone, c.id);
        }
    });
    let (weak, p) = (ui.as_weak(), phone.clone());
    ui.on_reply(move || {
        let ui = weak.unwrap();
        if p.reply(current.get(), &ui.get_draft()) { ui.set_draft("".into()) }
    });
    let weak = ui.as_weak();
    ui.on_compose(move || {
        let ui = weak.unwrap();
        for clear in [MainWindow::set_to, MainWindow::set_text, MainWindow::set_chosen] { clear(&ui, "".into()) }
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
            ui.global::<App>().invoke_say(tr("Write a number or choose a person").into());
        } else if ui.get_text().trim().is_empty() {
            ui.global::<App>().invoke_say(tr("The message is empty").into());
        } else if phone.send_text(&number, &ui.get_text()) {
            ui.global::<App>().set_page(0);
        }
    });
    Ok(ui)
}
