// SPDX-License-Identifier: MIT
//! The phone app: history, dial pad, people and the call itself.

use std::time::Duration;

use azulejo::{phone::{emergency, emergency_text, now_ms, same_number, Call, Logged}, tr, Event, Phone};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

fn carrier(phone: &Phone) -> String {
    let n = phone.network();
    if !n.modem { return tr("no modem") }
    match n.state.as_str() {
        "no-sim" => tr("no SIM"),
        "locked" => tr("SIM locked by a PIN"),
        "off" => tr("radio off"),
        "searching" => tr("looking for a network"),
        "failed" => tr("modem error"),
        _ => {
            let on = if n.tech.is_empty() { tr("connected") } else { tr("{} network").replace("{}", &n.tech) };
            if n.roaming { tr("{} (roaming)").replace("{}", &on) } else { on }
        }
    }
}

fn outcome(r: &Logged) -> String {
    match (r.incoming, r.outcome.as_str()) {
        (true, "missed") => tr("missed"),
        (true, "rejected") => tr("declined"),
        (true, "blocked") => tr("blocked"),
        (true, _) => tr("incoming"),
        (false, "answered") => tr("outgoing"),
        (false, _) => tr("no answer"),
    }
}

fn state(c: &Call) -> String {
    match c.state.as_str() {
        "active" if c.answered_ms > 0 => {
            let s = (now_ms() - c.answered_ms).max(0) / 1000;
            format!("{}:{:02}", s / 60, s % 60)
        }
        "dialing" => tr("dialling"),
        "ringing-out" => tr("ringing"),
        "ringing-in" => tr("incoming call"),
        "waiting" => tr("call waiting"),
        "held" => tr("on hold"),
        _ => tr("in a call"),
    }
}

fn or<'a>(a: &'a str, b: &'a str) -> &'a str { if a.is_empty() { b } else { a } }

/// The call on the screen: one that rings comes before one that is on.
fn current(phone: &Phone) -> Option<Call> {
    let mut calls = phone.calls();
    calls.sort_by_key(|c| if c.ringing() { 0 } else if c.state == "held" { 2 } else { 1 });
    calls.into_iter().next()
}

fn show_call(ui: &MainWindow, phone: &Phone) {
    ui.set_muted(phone.muted());
    ui.set_speaker(phone.speaker());
    ui.set_call(current(phone).map(|c| CallView {
        on: true, id: (&c.id).into(), ringing: c.ringing(), state: state(&c).into(),
        name: or(or(&c.name, &c.number), &tr("Private number")).into(),
        number: if c.name.is_empty() { "" } else { &c.number }.into(),
    }).unwrap_or_default());
}

fn row(r: &Logged) -> LogRow {
    LogRow {
        title: or(or(&r.name, &r.number), &tr("Private number")).into(), number: (&r.number).into(), outcome: outcome(r).into(),
        missed: r.incoming && r.outcome == "missed", at: azulejo::when(r.at).into(),
    }
}

/// The calls with the person of the detail page.
fn show_theirs(ui: &MainWindow, phone: &Phone) {
    let number = ui.get_person().number;
    let same = |r: &&Logged| if number.is_empty() { r.number.is_empty() } else { same_number(&r.number, &number) };
    ui.set_theirs(azulejo::list(phone.log().iter().filter(same).map(row)));
}

fn show_data(ui: &MainWindow, phone: &Phone) {
    ui.set_log(azulejo::list(phone.log().iter().map(row)));
    show_theirs(ui, phone);
    ui.set_people(azulejo::list(phone.contacts().iter().map(|c| Person { name: (&c.name).into(), number: (&c.number).into() })));
}

pub fn open(phone: Phone) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    ui.set_carrier(carrier(&phone).into());
    show_data(&ui, &phone);
    show_call(&ui, &phone);

    phone.listen({
        let (weak, phone) = (ui.as_weak(), std::sync::Mutex::new(phone.clone()));
        move |event| {
            let phone = phone.lock().unwrap().clone();
            let _ = weak.upgrade_in_event_loop(move |ui| match event {
                Event::Calls => show_call(&ui, &phone),
                Event::Network => ui.set_carrier(carrier(&phone).into()),
                Event::Data => show_data(&ui, &phone),
                Event::Failed(why) => ui.global::<App>().invoke_say(why.into()),
            });
        }
    });
    phone.missed_seen();

    // The time on the call screen.
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(500), {
        let (weak, phone) = (ui.as_weak(), phone.clone());
        move || if let Some(ui) = weak.upgrade() { if ui.get_call().on { show_call(&ui, &phone) } }
    });

    let p = phone.clone();
    ui.on_dial(move |n| { p.dial(&n); });
    let (p, weak) = (phone.clone(), ui.as_weak());
    ui.on_details(move |name, number| {
        let ui = weak.unwrap();
        ui.set_person(Person { name, number });
        show_theirs(&ui, &p);
        ui.global::<App>().set_page(1);
    });
    let (p, weak) = (phone.clone(), ui.as_weak());
    ui.on_dial_typed(move || {
        let ui = weak.unwrap();
        if p.dial(&ui.get_number()) { ui.set_number("".into()) }
    });
    let weak = ui.as_weak();
    ui.on_erase(move || {
        let ui = weak.unwrap();
        let mut n = ui.get_number().to_string();
        n.pop();
        ui.set_number(n.into());
    });
    let (p, weak) = (phone.clone(), ui.as_weak());
    ui.on_look_up(move |n| {
        let who = if n.len() < 9 { None } else { p.contacts().into_iter().find(|c| same_number(&c.number, &n)) };
        let ui = weak.unwrap();
        ui.set_known(who.map(|c| c.name).unwrap_or_default().into());
        // Said before the call is tried, and as long as the number is there.
        ui.set_warning(if emergency(&n) { emergency_text() } else { String::new() }.into());
    });
    let p = phone.clone();
    ui.on_answer(move || if let Some(c) = current(&p) { p.answer(&c.id) });
    let p = phone.clone();
    ui.on_end(move || if let Some(c) = current(&p) { if c.ringing() { p.decline(&c.id) } else { p.hangup(&c.id) } });
    let p = phone.clone();
    ui.on_tone(move |k| if let Some(c) = current(&p) { p.tones(&c.id, &k) });
    let p = phone.clone();
    ui.on_mute(move |on| p.set_muted(on));
    // Lives as long as the window does.
    ui.on_loud(move |on| { let _ = &timer; phone.set_speaker(on) });
    Ok(ui)
}
