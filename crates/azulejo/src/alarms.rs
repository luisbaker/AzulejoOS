// SPDX-License-Identifier: MIT
//! Alarms that ring with the app closed, and wake the phone for it. The
//! system keeps them, shows them over everything, and offers to snooze.
//!
//! ```no_run
//! use azulejo::alarms::{Alarm, Alarms};
//! let alarms = Alarms::open("org.example.tea", |_| {});
//! let when = azulejo::alarms::local(2027, 1, 1, 7, 30).unwrap();
//! alarms.set(vec![Alarm { id: "tea".into(), at: when, label: "Tea".into(), ..Default::default() }]);
//! ```

use std::{sync::mpsc, thread, time::Duration};

use chrono::{Local, LocalResult, NaiveDate, TimeZone};
use serde_json::{json, Value};

use crate::service::{self, NO_SERVICE};

/// The most one app may have at a time.
pub const MOST: usize = 128;
const MOST_LABEL: usize = 200;

/// The same time on some days of the week, for as long as the alarm is set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeat {
    pub hour: u8,
    pub minute: u8,
    /// Monday first.
    pub days: [bool; 7],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    /// The app's own name for it.
    pub id: String,
    /// Seconds since 1970. With `repeat`, not before this.
    pub at: u64,
    pub label: String,
    /// Whether a sleeping phone wakes for it.
    pub wakes: bool,
    pub snooze_minutes: u32,
    pub repeat: Option<Repeat>,
}
impl Default for Alarm {
    fn default() -> Self { Alarm { id: String::new(), at: 0, label: String::new(), wakes: true, snooze_minutes: 10, repeat: None } }
}

/// What the system says about the app's alarms, on another thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// They are kept. True: the phone also wakes for them.
    Kept(bool),
    /// They can't be kept now, and will not ring. It is tried again.
    Failed,
    /// Each that was put off, and until when in seconds since 1970.
    Snoozed(Vec<(String, u64)>),
}

enum Job { Set(Vec<Alarm>), Cancel(String) }

/// The alarms of one app. Dropping this changes nothing: they stay set.
pub struct Alarms(mpsc::Sender<Job>);

impl Alarms {
    /// `app`: the app's id. `heard` is told how it goes.
    pub fn open(app: &str, heard: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let (jobs, todo) = mpsc::channel();
        // On a PC nothing rings, unless a test has a service of its own.
        if !crate::simulated() || std::env::var_os("AZULEJO_ALARMS_DIR").is_some() {
            let (app, heard, mut last) = (app.to_string(), std::sync::Arc::new(heard), Vec::new());
            thread::spawn({ let (app, heard) = (app.clone(), heard.clone()); move || work(&app, &todo, &*heard) });
            service::follow("alarms", move |state| {
                let now = snoozed(&state.unwrap_or_default(), &app);
                if now != last { last = now.clone(); heard(Event::Snoozed(now)) }
                true
            });
        }
        Alarms(jobs)
    }

    /// These are all the app's alarms now: any other it had is gone. One that
    /// rings or was snoozed goes on; `cancel` ends it.
    pub fn set(&self, alarms: Vec<Alarm>) { let _ = self.0.send(Job::Set(alarms)); }

    /// Ends one, also while it rings or is snoozed.
    pub fn cancel(&self, id: &str) { let _ = self.0.send(Job::Cancel(id.into())); }
}

/// Every app has names of its own, so none can touch another's by mistake.
fn full(app: &str, id: &str) -> String { format!("{app}/{id}") }

fn snoozed(state: &Value, app: &str) -> Vec<(String, u64)> {
    let mine = |a: &Value| {
        let id = a["id"].as_str()?.strip_prefix(app)?.strip_prefix('/')?;
        (a["snoozed"] == true).then_some((id.to_string(), a["trigger_epoch_s"].as_u64()?))
    };
    state["alarms"].as_array().into_iter().flatten().filter_map(mine).collect()
}

fn line(app: &str, a: &Alarm) -> Value {
    let label: String = a.label.chars().filter(|c| !c.is_control()).take(MOST_LABEL).collect();
    let mut v = json!({
        "id": full(app, &a.id), "trigger_epoch_s": a.at, "label": label, "wake_device": a.wakes, "snooze_s": u64::from(a.snooze_minutes) * 60,
    });
    if let Some(r) = &a.repeat { v["repeat"] = json!({ "hour": r.hour, "minute": r.minute, "days": r.days, "from_epoch_s": a.at }) }
    v
}

fn work(app: &str, todo: &mpsc::Receiver<Job>, heard: &dyn Fn(Event)) {
    let (mut set, mut ended): (Option<Vec<Alarm>>, Vec<String>) = (None, Vec::new());
    loop {
        // What didn't go through is tried again, in the order it was asked.
        let job = if set.is_none() && ended.is_empty() { todo.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) }
            else { todo.recv_timeout(Duration::from_secs(5)) };
        match job {
            Ok(Job::Set(all)) => set = Some(all),
            Ok(Job::Cancel(id)) => ended.push(id),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        // Those that are asked for together go together.
        for job in todo.try_iter() { match job { Job::Set(all) => set = Some(all), Job::Cancel(id) => ended.push(id) } }
        ended.retain(|id| matches!(service::ask("alarms", &json!({ "action": "cancel", "id": full(app, id) }), 5), Err(e) if e == NO_SERVICE));
        let Some(all) = &set else { continue };
        let alarms: Vec<_> = all.iter().take(MOST).map(|a| line(app, a)).collect();
        match service::ask("alarms", &json!({ "action": "replace", "owner": app, "alarms": alarms }), 5) {
            Ok(_) => {
                set = None;
                let wakes = service::ask("alarms", &json!({ "action": "status" }), 5).is_ok_and(|s| s["rtc_available"] == true);
                heard(Event::Kept(wakes));
            }
            Err(e) => {
                if e != NO_SERVICE { eprintln!("azulejo: alarms: {e}"); set = None }
                heard(Event::Failed);
            }
        }
    }
}

/// A time on the phone's clock, in seconds since 1970. In the hour that
/// summer time skips, it is the hour after.
pub fn local(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<u64> {
    let t = NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(hour, minute, 0)?;
    let at = match Local.from_local_datetime(&t) {
        LocalResult::Single(t) | LocalResult::Ambiguous(t, _) => t,
        LocalResult::None => Local.from_local_datetime(&(t + chrono::Duration::hours(1))).earliest()?,
    };
    u64::try_from(at.timestamp()).ok()
}
