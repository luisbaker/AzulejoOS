// SPDX-License-Identifier: MIT
//! Notifications: on the panel, counted on the lock and on the app's tile,
//! and kept after a restart. A tap opens the app.
//!
//! ```no_run
//! use azulejo::notifications::{Notification, Notifications};
//! let news = Notifications::open("org.example.tea");
//! news.post(Notification { tag: "tea".into(), title: "Tea".into(), text: "It's ready".into(), ..Default::default() });
//! news.dismiss("tea");
//! ```

use std::{collections::VecDeque, sync::{mpsc, OnceLock}, thread, time::Duration};

use serde_json::{json, Value};

use crate::service::{self, NO_SERVICE};

/// The most one app may have at a time; an older one makes way.
pub const MOST: usize = 50;
const MOST_TITLE: usize = 200;
const MOST_TEXT: usize = 2000;
/// How many wait while the service isn't there.
const MOST_WAITING: usize = 100;

/// Calls and alarms are told in quiet hours too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind { Message, Call, Alarm, System, #[default] App }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Priority {
    /// On the panel only: nothing shows or sounds as it comes.
    Low,
    #[default]
    Normal,
    High,
    /// Also in quiet hours.
    Urgent,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notification {
    /// The app's own name for it. Another with the same takes its place;
    /// empty: it always is one more.
    pub tag: String,
    pub title: String,
    pub text: String,
    pub kind: Kind,
    pub priority: Priority,
    /// Never on the lock, even if the owner has the others' text there.
    pub private: bool,
}

/// The notifications of one app. Dropping this takes none away.
#[derive(Clone, Debug)]
pub struct Notifications { app: String, name: String }

impl Notifications {
    /// `app`: the app's id.
    pub fn open(app: &str) -> Self { Notifications { app: app.into(), name: String::new() } }
    /// For a program that isn't one of the phone's apps, which have a name there.
    pub fn named(app: &str, name: &str) -> Self { Notifications { app: app.into(), name: name.into() } }

    /// Shows one, or puts it in the place of the one with its tag. Never waits:
    /// it is sent from another thread, and again when the service is back.
    pub fn post(&self, n: Notification) { send(line(self, &n, crate::phone::now_ms().max(0) as u64 / 1000)) }

    /// Takes one away.
    pub fn dismiss(&self, tag: &str) { self.dismiss_all([tag.to_string()]) }
    pub fn dismiss_all(&self, tags: impl IntoIterator<Item = String>) {
        let tags: Vec<_> = tags.into_iter().filter(|t| !t.is_empty()).collect();
        if !tags.is_empty() { send(json!({ "action": "dismiss", "app_id": self.app, "tags": tags })) }
    }

    /// Takes all of the app's away.
    pub fn clear(&self) { send(json!({ "action": "clear", "app_id": self.app })) }
}

/// What the service takes: no control characters, and not too long.
fn short(text: &str, most: usize) -> String {
    text.chars().filter(|c| !c.is_control() || *c == '\n').take(most).collect::<String>().trim().into()
}

fn line(from: &Notifications, n: &Notification, now_s: u64) -> Value {
    let category = match n.kind { Kind::Message => "message", Kind::Call => "call", Kind::Alarm => "alarm", Kind::System => "system", Kind::App => "app" };
    let priority = match n.priority { Priority::Low => "low", Priority::Normal => "normal", Priority::High => "high", Priority::Urgent => "urgent" };
    let (mut title, mut text) = (short(&n.title, MOST_TITLE).replace('\n', " "), short(&n.text, MOST_TEXT));
    // One line at least.
    if title.is_empty() { (title, text) = (short(&text, MOST_TITLE).replace('\n', " "), String::new()) }
    json!({
        "action": "post", "app_id": from.app, "app_name": from.name, "tag": n.tag, "title": title, "body": text, "category": category, "priority": priority,
        "timestamp_s": now_s, "private_on_lock": n.private,
    })
}

/// One thread for the whole program, so that all go in the order they were asked.
fn send(request: Value) {
    // On a PC there is no service, unless a test has one of its own.
    if crate::simulated() && std::env::var_os("AZULEJO_NOTIFICATIONS_DIR").is_none() { return }
    static QUEUE: OnceLock<mpsc::Sender<Value>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (queue, todo) = mpsc::channel();
        thread::spawn(move || work(&todo));
        queue
    });
    let _ = queue.send(request);
}

/// An installed app reaches only the permission service, which knows by itself
/// which app asks, and can only post.
fn deliver(request: &Value) -> Result<(), String> {
    if !crate::broker::sandboxed() { return service::ask("notifications", request, 5).map(drop) }
    if request["action"] != "post" { return Ok(()) }
    let text = |k: &str| request[k].as_str().unwrap_or("");
    crate::broker::notify(text("title"), text("body")).map_err(|e| e.to_string())
}

fn work(todo: &mpsc::Receiver<Value>) {
    let mut waiting = VecDeque::new();
    loop {
        let next = if waiting.is_empty() { todo.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) } else { todo.recv_timeout(Duration::from_secs(5)) };
        match next {
            Ok(request) => waiting.push_back(request),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        waiting.extend(todo.try_iter());
        while waiting.len() > MOST_WAITING { waiting.pop_front(); }
        while let Some(request) = waiting.front() {
            match deliver(request) {
                Err(e) if e == NO_SERVICE => break,
                Err(e) => eprintln!("azulejo: notifications: {e}"),
                Ok(_) => {}
            }
            waiting.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_service_gets() {
        let v = line(&Notifications::open("org.example.tea"), &Notification { title: " Tea\n\u{7}ready ".into(), text: "x".repeat(5000), kind: Kind::Message, ..Default::default() }, 9);
        assert_eq!((&v["title"], &v["category"], &v["priority"], &v["timestamp_s"]), (&"Tea ready".into(), &"message".into(), &"normal".into(), &9.into()));
        assert_eq!(v["body"].as_str().unwrap().len(), MOST_TEXT);
        let v = line(&Notifications::open("org.example.tea"), &Notification { text: "Only this".into(), ..Default::default() }, 9);
        assert_eq!((&v["title"], &v["body"]), (&"Only this".into(), &"".into()), "a title is needed");
    }
}
