// SPDX-License-Identifier: MIT
//! Pure sans-I/O notification store, quiet-hours policy, and atomic JSON persistence.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Default maximum number of notifications retained across reboots.
pub const DEFAULT_CAP: usize = 200;
/// The most one app may have, so that it can't push out all the others.
pub const MOST_OF_APP: usize = 50;
const MOST_NAME: usize = 128;
const MOST_TITLE: usize = 200;
const MOST_BODY: usize = 2000;
/// The year 2100. Later than that is a mistake.
const LAST_EPOCH_S: u64 = 4_102_444_800;

/// Logical notification category used for grouping and quiet-hours policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Message,
    Call,
    Alarm,
    System,
    #[default]
    App,
}

/// Notification urgency level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    #[default]
    Normal,
    High,
    Urgent,
}

/// A single stored notification record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub id: u64,
    pub app_id: String,
    /// What to call an app that isn't one of the phone's own kind.
    #[serde(default)]
    pub app_name: String,
    /// The app's own name for it: a later one with the same takes its place.
    #[serde(default)]
    pub tag: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub category: Category,
    #[serde(default)]
    pub priority: Priority,
    pub timestamp_s: u64,
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub private_on_lock: bool,
}

/// Input parameters for posting a new notification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewNotification {
    pub app_id: String,
    pub app_name: String,
    pub tag: String,
    pub title: String,
    pub body: String,
    pub category: Category,
    pub priority: Priority,
    pub timestamp_s: Option<u64>,
    pub private_on_lock: bool,
}

impl NewNotification {
    /// Refuses what makes no sense or would fill the memory.
    pub fn check(&self) -> Result<(), &'static str> {
        let name = |s: &str| s.len() <= MOST_NAME && !s.chars().any(char::is_control);
        if self.app_id.trim().is_empty() || self.title.trim().is_empty() {
            return Err("Notification app_id and title must not be empty");
        }
        if !name(&self.app_id) || !name(&self.app_name) || !name(&self.tag) {
            return Err("Notification app_id, app_name or tag is not valid");
        }
        if self.title.chars().count() > MOST_TITLE || self.body.chars().count() > MOST_BODY {
            return Err("Notification is too long");
        }
        if self.timestamp_s.is_some_and(|t| t > LAST_EPOCH_S) {
            return Err("Notification timestamp_s is too far away");
        }
        Ok(())
    }
}

/// Output of the alert policy for a newly posted notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertAction {
    pub sound: bool,
    pub vibrate: bool,
    pub suppressed_by_quiet_hours: bool,
}

/// Public state snapshot exposed via `state.json` and IPC `status`/`subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub quiet_hours: bool,
    pub unread_total: usize,
    pub unread_by_app: BTreeMap<String, usize>,
    pub notifications: Vec<Notification>,
}

/// On-disk persistence format for surviving reboots.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedStore {
    next_id: u64,
    #[serde(default)]
    quiet_hours: bool,
    #[serde(default)]
    notifications: Vec<Notification>,
}

/// Computes whether a notification should trigger audio and haptic feedback.
///
/// Quiet hours suppress sound and vibration except for `Urgent` priority or
/// breakthrough categories (`Alarm` and `Call`). `Low` priority notifications
/// are always silent.
pub fn alert_for(notification: &Notification, quiet_hours: bool) -> AlertAction {
    if notification.priority == Priority::Low {
        return AlertAction {
            sound: false,
            vibrate: false,
            suppressed_by_quiet_hours: false,
        };
    }

    let breakthrough = notification.priority == Priority::Urgent
        || matches!(notification.category, Category::Alarm | Category::Call);

    if quiet_hours && !breakthrough {
        return AlertAction {
            sound: false,
            vibrate: false,
            suppressed_by_quiet_hours: true,
        };
    }

    AlertAction {
        sound: true,
        vibrate: true,
        suppressed_by_quiet_hours: false,
    }
}

/// Returns the current UNIX timestamp in seconds.
pub fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// In-memory notification store with bounded history and atomic JSON persistence.
#[derive(Debug, Clone)]
pub struct NotificationStore {
    next_id: u64,
    quiet_hours: bool,
    cap: usize,
    notifications: Vec<Notification>,
}

impl Default for NotificationStore {
    fn default() -> Self {
        Self::new(DEFAULT_CAP)
    }
}

impl NotificationStore {
    /// Creates an empty store with the given maximum notification capacity.
    pub fn new(cap: usize) -> Self {
        Self {
            next_id: 1,
            quiet_hours: false,
            cap: cap.max(1),
            notifications: Vec::new(),
        }
    }

    /// Loads a persisted store from disk. Returns an empty store if the file does not exist.
    pub fn load_from_path(path: &Path, cap: usize) -> io::Result<Self> {
        let cap = cap.max(1);
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::new(cap)),
            Err(err) => return Err(err),
        };
        let mut persisted: PersistedStore = serde_json::from_slice(&bytes)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        persisted.notifications.truncate(cap);
        let max_id = persisted
            .notifications
            .iter()
            .map(|n| n.id)
            .max()
            .unwrap_or(0);
        let next_id = persisted.next_id.max(max_id.saturating_add(1)).max(1);
        Ok(Self {
            next_id,
            quiet_hours: persisted.quiet_hours,
            cap,
            notifications: persisted.notifications,
        })
    }

    /// Persists the full store atomically to `path`.
    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        let persisted = PersistedStore {
            next_id: self.next_id,
            quiet_hours: self.quiet_hours,
            notifications: self.notifications.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&persisted)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        write_atomic(path, &bytes, 0o600)
    }

    /// Writes the public `state.json` atomically to `path`: anyone on the phone
    /// can read it, so it says how many wait and never what they say.
    pub fn write_snapshot_atomic(&self, path: &Path) -> io::Result<()> {
        let mut public = self.snapshot();
        for n in &mut public.notifications {
            n.title.clear();
            n.body.clear();
            n.tag.clear();
        }
        let bytes = serde_json::to_vec_pretty(&public)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        write_atomic(path, &bytes, 0o644)
    }

    /// Adds a new notification in the place of one with the same tag, enforces the capacity cap, and returns the stored
    /// record along with the computed alert action.
    pub fn post(&mut self, input: NewNotification) -> (Notification, AlertAction) {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let notification = Notification {
            id,
            app_id: input.app_id,
            app_name: input.app_name,
            tag: input.tag,
            title: input.title,
            body: input.body,
            category: input.category,
            priority: input.priority,
            timestamp_s: input.timestamp_s.unwrap_or_else(now_seconds),
            read: false,
            private_on_lock: input.private_on_lock,
        };
        let alert = alert_for(&notification, self.quiet_hours);
        self.notifications
            .retain(|n| n.tag.is_empty() || n.tag != notification.tag || n.app_id != notification.app_id);
        self.notifications.insert(0, notification.clone());
        let mut of_app = 0;
        self.notifications.retain(|n| {
            of_app += usize::from(n.app_id == notification.app_id);
            n.app_id != notification.app_id || of_app <= MOST_OF_APP
        });
        if self.notifications.len() > self.cap {
            self.notifications.truncate(self.cap);
        }
        (notification, alert)
    }

    /// Removes a single notification by ID. Returns `true` if it was present.
    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.notifications.len();
        self.notifications.retain(|n| n.id != id);
        self.notifications.len() != before
    }

    /// Removes those of `ids`. Returns how many were there.
    pub fn dismiss_all(&mut self, ids: &[u64]) -> usize {
        let before = self.notifications.len();
        self.notifications.retain(|n| !ids.contains(&n.id));
        before - self.notifications.len()
    }

    /// Removes those of an app that have one of its `tags`.
    pub fn dismiss_tags(&mut self, app_id: &str, tags: &[String]) -> usize {
        let before = self.notifications.len();
        self.notifications
            .retain(|n| n.app_id != app_id || n.tag.is_empty() || !tags.contains(&n.tag));
        before - self.notifications.len()
    }

    /// Clears all notifications, or only those belonging to `app_id` when specified.
    /// Returns the number of removed notifications.
    pub fn clear(&mut self, app_id: Option<&str>) -> usize {
        let before = self.notifications.len();
        match app_id {
            Some(app) => self.notifications.retain(|n| n.app_id != app),
            None => self.notifications.clear(),
        }
        before - self.notifications.len()
    }

    /// Marks notifications as read.
    ///
    /// - If `id` is `Some(id)`, marks that notification as read.
    /// - Else if `app_id` is `Some(app)`, marks all unread notifications for `app` as read.
    /// - Else marks all unread notifications as read.
    ///
    /// Returns the number of notifications whose read flag changed from `false` to `true`.
    pub fn mark_read(&mut self, id: Option<u64>, app_id: Option<&str>) -> usize {
        let mut marked = 0;
        for item in &mut self.notifications {
            let matches = match (id, app_id) {
                (Some(target_id), _) => item.id == target_id,
                (None, Some(target_app)) => item.app_id == target_app,
                (None, None) => true,
            };
            if matches && !item.read {
                item.read = true;
                marked += 1;
            }
        }
        marked
    }

    /// Enables or disables quiet hours. Returns `true` if the setting changed.
    pub fn set_quiet_hours(&mut self, enabled: bool) -> bool {
        let changed = self.quiet_hours != enabled;
        self.quiet_hours = enabled;
        changed
    }

    /// Returns whether quiet hours are currently active.
    pub fn quiet_hours(&self) -> bool {
        self.quiet_hours
    }

    /// Returns the current notifications slice, ordered newest first.
    pub fn notifications(&self) -> &[Notification] {
        &self.notifications
    }

    /// Computes per-app unread counts for lock screen badges and live tiles.
    pub fn unread_by_app(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for item in &self.notifications {
            if !item.read {
                *counts.entry(item.app_id.clone()).or_insert(0) += 1;
            }
        }
        counts
    }

    /// Returns the total number of unread notifications across all apps.
    pub fn unread_total(&self) -> usize {
        self.notifications.iter().filter(|n| !n.read).count()
    }

    /// Builds a self-contained state snapshot.
    pub fn snapshot(&self) -> StateSnapshot {
        StateSnapshot {
            quiet_hours: self.quiet_hours,
            unread_total: self.unread_total(),
            unread_by_app: self.unread_by_app(),
            notifications: self.notifications.clone(),
        }
    }
}

/// Atomically writes `bytes` to `path` via a sibling temporary file and rename.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state");
    let tmp_name = format!(".{file_name}.tmp.{}", std::process::id());
    let tmp_path = path.with_file_name(tmp_name);
    let _ = fs::remove_file(&tmp_path);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(&tmp_path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp_path, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(app_id: &str, title: &str, category: Category, priority: Priority) -> NewNotification {
        NewNotification {
            app_id: app_id.to_string(),
            title: title.to_string(),
            body: format!("Body for {title}"),
            category,
            priority,
            timestamp_s: Some(1_700_000_000),
            private_on_lock: false,
            ..Default::default()
        }
    }

    #[test]
    fn post_assigns_monotonic_ids_and_orders_newest_first() {
        let mut store = NotificationStore::default();
        let (first, alert1) = store.post(sample("messages", "First", Category::Message, Priority::Normal));
        let (second, alert2) = store.post(sample("mail", "Second", Category::App, Priority::High));

        assert_eq!(first.id, 1);
        assert_eq!(second.id, 2);
        assert!(alert1.sound && alert1.vibrate && !alert1.suppressed_by_quiet_hours);
        assert!(alert2.sound && alert2.vibrate && !alert2.suppressed_by_quiet_hours);
        assert_eq!(store.notifications()[0].id, 2);
        assert_eq!(store.notifications()[1].id, 1);
    }

    #[test]
    fn cap_keeps_only_latest_notifications() {
        let mut store = NotificationStore::new(3);
        for idx in 1..=5 {
            store.post(NewNotification {
                app_id: "notes".into(),
                title: format!("Item {idx}"),
                body: String::new(),
                category: Category::App,
                priority: Priority::Normal,
                timestamp_s: Some(100 + idx),
                private_on_lock: false,
            ..Default::default()
            });
        }
        let ids: Vec<u64> = store.notifications().iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![5, 4, 3]);
    }

    #[test]
    fn quiet_hours_suppresses_non_breakthrough_alerts() {
        let mut store = NotificationStore::default();
        assert!(store.set_quiet_hours(true));
        assert!(!store.set_quiet_hours(true));

        let (_, normal_msg) = store.post(sample("chat", "Hello", Category::Message, Priority::Normal));
        assert_eq!(
            normal_msg,
            AlertAction {
                sound: false,
                vibrate: false,
                suppressed_by_quiet_hours: true,
            }
        );

        let (_, high_app) = store.post(sample("calendar", "Meeting", Category::App, Priority::High));
        assert!(high_app.suppressed_by_quiet_hours);
        assert!(!high_app.sound && !high_app.vibrate);

        let (_, low_sys) = store.post(sample("system", "Sync", Category::System, Priority::Low));
        assert!(!low_sys.suppressed_by_quiet_hours);
        assert!(!low_sys.sound && !low_sys.vibrate);

        let (_, urgent) = store.post(sample("system", "Battery 1%", Category::System, Priority::Urgent));
        assert!(urgent.sound && urgent.vibrate && !urgent.suppressed_by_quiet_hours);

        let (_, alarm) = store.post(sample("clock", "Wake up", Category::Alarm, Priority::Normal));
        assert!(alarm.sound && alarm.vibrate && !alarm.suppressed_by_quiet_hours);

        let (_, call) = store.post(sample("phone", "Incoming", Category::Call, Priority::High));
        assert!(call.sound && call.vibrate && !call.suppressed_by_quiet_hours);
    }

    #[test]
    fn unread_counts_and_mark_read_work_per_id_app_and_all() {
        let mut store = NotificationStore::default();
        let (n1, _) = store.post(sample("messages", "One", Category::Message, Priority::Normal));
        let (_n2, _) = store.post(sample("messages", "Two", Category::Message, Priority::Normal));
        let (_n3, _) = store.post(sample("mail", "Three", Category::App, Priority::Normal));

        assert_eq!(store.unread_total(), 3);
        let snap = store.snapshot();
        assert_eq!(snap.unread_by_app.get("messages"), Some(&2));
        assert_eq!(snap.unread_by_app.get("mail"), Some(&1));

        assert_eq!(store.mark_read(Some(n1.id), None), 1);
        assert_eq!(store.mark_read(Some(n1.id), None), 0);
        assert_eq!(store.unread_total(), 2);
        assert_eq!(store.unread_by_app().get("messages"), Some(&1));

        assert_eq!(store.mark_read(None, Some("messages")), 1);
        assert_eq!(store.unread_by_app().get("messages"), None);
        assert_eq!(store.unread_total(), 1);

        assert_eq!(store.mark_read(None, None), 1);
        assert_eq!(store.unread_total(), 0);
        assert!(store.unread_by_app().is_empty());
    }

    #[test]
    fn a_tag_takes_the_place_of_the_same_apps_earlier_one() {
        let mut store = NotificationStore::default();
        let tagged = |app: &str, tag: &str, title: &str| NewNotification {
            tag: tag.into(),
            ..sample(app, title, Category::App, Priority::Normal)
        };
        store.post(tagged("mail", "sync", "1 of 2"));
        store.post(tagged("files", "sync", "Copied"));
        let (second, _) = store.post(tagged("mail", "sync", "2 of 2"));
        let titles: Vec<_> = store.notifications().iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles, ["2 of 2", "Copied"]);
        assert_eq!(second.id, 3, "a new number, so that it is seen as new");
        assert_eq!(store.dismiss_tags("mail", &["other".into()]), 0);
        assert_eq!(store.dismiss_tags("mail", &["sync".into()]), 1);
        assert_eq!(store.dismiss_all(&[2, 99]), 1);
        assert!(store.notifications().is_empty());
    }

    #[test]
    fn one_app_cannot_push_out_the_others_and_bad_ones_are_refused() {
        let mut store = NotificationStore::default();
        store.post(sample("mail", "Keep me", Category::App, Priority::Normal));
        for i in 0..MOST_OF_APP + 5 {
            store.post(sample("noisy", &i.to_string(), Category::App, Priority::Normal));
        }
        assert_eq!(store.unread_by_app(), BTreeMap::from([("mail".into(), 1), ("noisy".into(), MOST_OF_APP)]));

        let good = sample("a", "b", Category::App, Priority::Normal);
        assert!(good.check().is_ok());
        for bad in [
            NewNotification { app_id: " ".into(), ..good.clone() },
            NewNotification { title: String::new(), ..good.clone() },
            NewNotification { app_id: "a\nb".into(), ..good.clone() },
            NewNotification { tag: "x".repeat(MOST_NAME + 1), ..good.clone() },
            NewNotification { title: "x".repeat(MOST_TITLE + 1), ..good.clone() },
            NewNotification { body: "x".repeat(MOST_BODY + 1), ..good.clone() },
            NewNotification { timestamp_s: Some(u64::MAX), ..good.clone() },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn dismiss_and_clear_update_store() {
        let mut store = NotificationStore::default();
        let (n1, _) = store.post(sample("messages", "A", Category::Message, Priority::Normal));
        let (_n2, _) = store.post(sample("messages", "B", Category::Message, Priority::Normal));
        let (_n3, _) = store.post(sample("mail", "C", Category::App, Priority::Normal));

        assert!(store.dismiss(n1.id));
        assert!(!store.dismiss(n1.id));
        assert_eq!(store.notifications().len(), 2);

        assert_eq!(store.clear(Some("messages")), 1);
        assert_eq!(store.notifications().len(), 1);
        assert_eq!(store.notifications()[0].app_id, "mail");

        assert_eq!(store.clear(None), 1);
        assert!(store.notifications().is_empty());
    }

    #[test]
    fn atomic_persistence_survives_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("notifications.json");
        let state_path = dir.path().join("state.json");

        let mut store = NotificationStore::default();
        store.set_quiet_hours(true);
        let (posted, _) = store.post(NewNotification {
            app_id: "messages".into(),
            title: "Ana".into(),
            body: "See you at 7".into(),
            category: Category::Message,
            priority: Priority::High,
            timestamp_s: Some(1_700_000_123),
            private_on_lock: true,
            ..Default::default()
        });
        store.save_atomic(&store_path).unwrap();
        store.write_snapshot_atomic(&state_path).unwrap();

        let mut reloaded = NotificationStore::load_from_path(&store_path, DEFAULT_CAP).unwrap();
        assert!(reloaded.quiet_hours());
        assert_eq!(reloaded.notifications(), &[posted]);

        // Next ID continues monotonically after reload.
        let (next, _) = reloaded.post(sample("mail", "After reboot", Category::App, Priority::Normal));
        assert_eq!(next.id, 2);

        let snap: StateSnapshot =
            serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        assert!(snap.quiet_hours);
        assert_eq!(snap.unread_total, 1);
        assert_eq!(snap.unread_by_app.get("messages"), Some(&1));
        assert!(snap.notifications[0].private_on_lock);
        assert!(snap.notifications[0].title.is_empty() && snap.notifications[0].body.is_empty(), "never what it says");
    }
}
