// SPDX-License-Identifier: MIT
//! Task lists, due dates, priority, undo, atomic JSON persistence, and live tile state.

use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use azulejo::{paths, tr, Tile};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskList {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub list_id: String,
    pub title: String,
    pub due_date: Option<String>,
    pub priority: bool,
    pub completed: bool,
    pub notes: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoreData {
    lists: Vec<TaskList>,
    tasks: Vec<Task>,
    next_id: u64,
}

impl Default for StoreData {
    fn default() -> Self {
        Self {
            lists: default_lists(),
            tasks: Vec::new(),
            next_id: 1,
        }
    }
}

fn default_lists() -> Vec<TaskList> {
    vec![
        TaskList { id: "personal".into(), name: "Personal".into() },
        TaskList { id: "work".into(), name: "Work".into() },
        TaskList { id: "shopping".into(), name: "Shopping".into() },
    ]
}

/// Default JSON persistence path for tasks.
pub fn data_path() -> PathBuf {
    paths::app_data().join("azulejo.tasks").join("tasks.json")
}

/// Returns today's date as `YYYY-MM-DD` (UTC civil date).
pub fn today_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    days_to_iso(secs.div_euclid(86_400))
}

fn days_to_iso(days: i64) -> String {
    // Civil date from days since 1970-01-01.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

fn is_leap(year: u32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Validates an optional `YYYY-MM-DD` due date string.
pub fn validate_due_date(input: &str) -> Result<Option<String>, &'static str> {
    let s = input.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err("Use YYYY-MM-DD format.");
    }
    let year: u32 = s[0..4].parse().map_err(|_| "Use YYYY-MM-DD format.")?;
    let month: u32 = s[5..7].parse().map_err(|_| "Use YYYY-MM-DD format.")?;
    let day: u32 = s[8..10].parse().map_err(|_| "Use YYYY-MM-DD format.")?;
    if year == 0 || !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return Err("Use YYYY-MM-DD format.");
    }
    Ok(Some(s.to_string()))
}

pub struct TaskStore {
    data: StoreData,
    path: PathBuf,
    tile: Tile,
    deleted: Option<(usize, Task)>,
}

impl TaskStore {
    pub fn open() -> Self {
        Self::open_at(data_path(), Tile::new("azulejo.tasks"))
    }

    pub fn open_at(path: PathBuf, tile: Tile) -> Self {
        let mut data: StoreData = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if data.lists.is_empty() {
            data.lists = default_lists();
        }
        if data.next_id == 0 {
            data.next_id = 1;
        }
        let store = Self { data, path, tile, deleted: None };
        store.sync_tile();
        store
    }

    pub fn lists(&self) -> &[TaskList] {
        &self.data.lists
    }

    pub fn default_list_id(&self) -> &str {
        self.data.lists.first().map_or("personal", |l| l.id.as_str())
    }

    pub fn list_name(&self, list_id: &str) -> String {
        self.data
            .lists
            .iter()
            .find(|l| l.id == list_id)
            .map(|l| tr(&l.name))
            .unwrap_or_else(|| tr("Personal"))
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.data.tasks.iter().find(|t| t.id == id)
    }

    pub fn has_undo(&self) -> bool {
        self.deleted.is_some()
    }

    pub fn add_task(
        &mut self,
        list_id: &str,
        title: &str,
        due_date: &str,
        priority: bool,
        notes: &str,
        created_at: i64,
    ) -> Result<String, &'static str> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err("Enter a task title.");
        }
        let due = validate_due_date(due_date)?;
        let target_list = if self.data.lists.iter().any(|l| l.id == list_id) {
            list_id.to_string()
        } else {
            self.default_list_id().to_string()
        };
        let id = format!("task-{}", self.data.next_id);
        self.data.next_id += 1;
        self.data.tasks.push(Task {
            id: id.clone(),
            list_id: target_list,
            title: clean_title.to_string(),
            due_date: due,
            priority,
            completed: false,
            notes: notes.trim().to_string(),
            created_at,
        });
        if !self.save() {
            return Err("Couldn't save tasks");
        }
        Ok(id)
    }

    pub fn update_task(
        &mut self,
        id: &str,
        list_id: &str,
        title: &str,
        due_date: &str,
        priority: bool,
        notes: &str,
    ) -> Result<(), &'static str> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err("Enter a task title.");
        }
        let due = validate_due_date(due_date)?;
        let valid_list = self.data.lists.iter().any(|l| l.id == list_id);
        let fallback_list = self.default_list_id().to_string();
        let Some(task) = self.data.tasks.iter_mut().find(|t| t.id == id) else {
            return Err("Task not found");
        };
        task.title = clean_title.to_string();
        task.list_id = if valid_list { list_id.to_string() } else { fallback_list };
        task.due_date = due;
        task.priority = priority;
        task.notes = notes.trim().to_string();
        if !self.save() {
            return Err("Couldn't save tasks");
        }
        Ok(())
    }

    pub fn toggle_complete(&mut self, id: &str) -> bool {
        let Some(task) = self.data.tasks.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        task.completed = !task.completed;
        self.save()
    }

    pub fn delete_task(&mut self, id: &str) -> bool {
        let Some(pos) = self.data.tasks.iter().position(|t| t.id == id) else {
            return false;
        };
        let removed = self.data.tasks.remove(pos);
        self.deleted = Some((pos, removed));
        self.save()
    }

    pub fn undo_delete(&mut self) -> bool {
        let Some((pos, task)) = self.deleted.take() else {
            return false;
        };
        let index = pos.min(self.data.tasks.len());
        self.data.tasks.insert(index, task);
        self.save()
    }

    pub fn clear_completed(&mut self) -> usize {
        let before = self.data.tasks.len();
        self.data.tasks.retain(|t| !t.completed);
        let removed = before - self.data.tasks.len();
        if removed > 0 {
            let _ = self.save();
        }
        removed
    }

    pub fn add_list(&mut self, name: &str) -> Result<String, &'static str> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err("Enter a list name.");
        }
        let id = format!("list-{}", self.data.next_id);
        self.data.next_id += 1;
        self.data.lists.push(TaskList { id: id.clone(), name: clean.to_string() });
        if !self.save() {
            return Err("Couldn't save tasks");
        }
        Ok(id)
    }

    pub fn delete_list(&mut self, id: &str) -> bool {
        if self.data.lists.len() <= 1 {
            return false;
        }
        let before = self.data.lists.len();
        self.data.lists.retain(|l| l.id != id);
        if self.data.lists.len() == before {
            return false;
        }
        let fallback = self.default_list_id().to_string();
        for task in &mut self.data.tasks {
            if task.list_id == id {
                task.list_id = fallback.clone();
            }
        }
        self.save()
    }

    /// Open tasks due today or overdue (`due_date <= today`).
    pub fn today_tasks(&self, today: &str) -> Vec<&Task> {
        let mut out: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| !t.completed && t.due_date.as_deref().is_some_and(|d| d <= today))
            .collect();
        out.sort_by(|a, b| {
            (a.due_date.as_deref(), !a.priority, a.created_at)
                .cmp(&(b.due_date.as_deref(), !b.priority, b.created_at))
        });
        out
    }

    /// All open tasks, sorted by due date (soonest first), then priority, then creation time.
    pub fn all_open_tasks(&self) -> Vec<&Task> {
        let mut out: Vec<&Task> = self.data.tasks.iter().filter(|t| !t.completed).collect();
        out.sort_by(|a, b| {
            let a_due = a.due_date.as_deref().unwrap_or("9999-99-99");
            let b_due = b.due_date.as_deref().unwrap_or("9999-99-99");
            (a_due, !a.priority, a.created_at).cmp(&(b_due, !b.priority, b.created_at))
        });
        out
    }

    /// All completed tasks, newest first.
    pub fn done_tasks(&self) -> Vec<&Task> {
        let mut out: Vec<&Task> = self.data.tasks.iter().filter(|t| t.completed).collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        out
    }

    /// Tasks belonging to a specific list, open first then completed.
    pub fn tasks_in_list(&self, list_id: &str) -> Vec<&Task> {
        let mut out: Vec<&Task> = self
            .data
            .tasks
            .iter()
            .filter(|t| t.list_id == list_id)
            .collect();
        out.sort_by(|a, b| {
            let a_due = a.due_date.as_deref().unwrap_or("9999-99-99");
            let b_due = b.due_date.as_deref().unwrap_or("9999-99-99");
            (a.completed, a_due, !a.priority, a.created_at)
                .cmp(&(b.completed, b_due, !b.priority, b.created_at))
        });
        out
    }

    pub fn list_open_count(&self, list_id: &str) -> usize {
        self.data
            .tasks
            .iter()
            .filter(|t| !t.completed && t.list_id == list_id)
            .count()
    }

    /// Updates the live tile with the open task count and next task due.
    pub fn sync_tile(&self) {
        let open = self.all_open_tasks();
        let count = open.len() as u32;
        if let Some(next) = open.first() {
            let body = next
                .due_date
                .clone()
                .unwrap_or_else(|| self.list_name(&next.list_id));
            self.tile.update(count, &next.title, &body);
        } else {
            self.tile.clear();
        }
    }

    fn save(&self) -> bool {
        self.sync_tile();
        let Ok(json) = serde_json::to_string_pretty(&self.data) else {
            return false;
        };
        paths::write_atomic(&self.path, &json).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_due_dates() {
        assert_eq!(validate_due_date(""), Ok(None));
        assert_eq!(validate_due_date("2026-12-26"), Ok(Some("2026-12-26".into())));
        assert_eq!(validate_due_date("2024-02-29"), Ok(Some("2024-02-29".into())));
        assert!(validate_due_date("2026-02-29").is_err());
        assert!(validate_due_date("2026-13-01").is_err());
        assert!(validate_due_date("26-12-2026").is_err());
    }

    #[test]
    fn tasks_filters_undo_persistence_and_live_tile() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_STATE_HOME", dir.path().join("state"));
        let path = dir.path().join("data/azulejo.tasks/tasks.json");
        let tile = Tile::new("azulejo.tasks");

        let mut store = TaskStore::open_at(path.clone(), tile.clone());
        assert_eq!(store.lists().len(), 3);
        assert!(!tile.path().exists());

        let t1 = store.add_task("personal", "Buy coffee", "2026-12-26", false, "", 1).unwrap();
        let t2 = store.add_task("work", "Ship release", "2026-12-25", true, "Check CI", 2).unwrap();
        let t3 = store.add_task("shopping", "Bread", "", false, "", 3).unwrap();

        assert_eq!(store.today_tasks("2026-12-26").len(), 2);
        assert_eq!(store.today_tasks("2026-12-26")[0].id, t2);
        assert_eq!(store.all_open_tasks().len(), 3);

        // Live tile reflects open count (3) and earliest due task (Ship release).
        let v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(tile.path()).unwrap()).unwrap();
        assert_eq!(v["count"].as_u64(), Some(3));
        assert_eq!(v["title"].as_str(), Some("Ship release"));
        assert_eq!(v["body"].as_str(), Some("2026-12-25"));

        // Complete t2 -> tile count drops to 2 and next due becomes Buy coffee.
        assert!(store.toggle_complete(&t2));
        assert_eq!(store.done_tasks().len(), 1);
        let v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(tile.path()).unwrap()).unwrap();
        assert_eq!(v["count"].as_u64(), Some(2));
        assert_eq!(v["title"].as_str(), Some("Buy coffee"));

        // Delete with undo.
        assert!(store.delete_task(&t1));
        assert_eq!(store.all_open_tasks().len(), 1);
        assert!(store.undo_delete());
        assert_eq!(store.all_open_tasks().len(), 2);

        // Custom list creation and persistence across reload.
        let list_id = store.add_list("Travel").unwrap();
        store.update_task(&t3, &list_id, "Passport", "2026-12-30", true, "Drawer").unwrap();

        let reloaded = TaskStore::open_at(path, tile);
        assert_eq!(reloaded.lists().len(), 4);
        assert_eq!(reloaded.tasks_in_list(&list_id).len(), 1);
        assert_eq!(reloaded.task(&t3).unwrap().title, "Passport");
    }
}
