// SPDX-License-Identifier: MIT
//! Pure browser state: tabs, private mode, bookmarks, reading list, history,
//! URL normalization, and atomic disk persistence.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::html::PageBlock;

/// Privacy-respecting HTML search endpoint (no tracking, no JS required).
pub const SEARCH_ENDPOINT: &str = "https://html.duckduckgo.com/html/?q=";

/// Maximum persistent history entries retained on disk.
const MAX_HISTORY: usize = 200;

/// Normalizes user input from the address bar into a navigable URL.
///
/// - `https://...` and `http://...` are preserved.
/// - Bare domains (`example.org`, `azulejo.pt/docs`) get `https://`.
/// - `localhost` / `127.0.0.1` get `http://`.
/// - Anything else becomes a privacy-respecting DuckDuckGo HTML search.
pub fn normalize_input(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(trimmed.to_string());
    }
    if lower == "about:blank" || lower == "about:start" {
        return Some("about:start".to_string());
    }

    if !trimmed.chars().any(char::is_whitespace) {
        let host_part = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        let host_no_port = host_part.split(':').next().unwrap_or("");
        if host_no_port.eq_ignore_ascii_case("localhost") || host_no_port == "127.0.0.1" {
            return Some(format!("http://{trimmed}"));
        }
        if host_no_port.contains('.')
            && !host_no_port.starts_with('.')
            && !host_no_port.ends_with('.')
            && host_no_port
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        {
            return Some(format!("https://{trimmed}"));
        }
    }

    Some(format!("{SEARCH_ENDPOINT}{}", percent_encode(trimmed)))
}

/// Percent-encodes a query string component for UTF-8 URLs.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push(hex_digit(other >> 4));
                out.push(hex_digit(other & 0x0f));
            }
        }
    }
    out
}

fn hex_digit(v: u8) -> char {
    match v {
        0..=9 => (b'0' + v) as char,
        _ => (b'A' + (v - 10)) as char,
    }
}

/// True when the URL uses HTTPS.
pub fn is_secure_url(url: &str) -> bool {
    url.to_ascii_lowercase().starts_with("https://")
}

/// Short host name for tab cards and subtitles.
pub fn display_host(url: &str) -> String {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(url)
        .to_string()
}

/// A saved favourite / bookmark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added_at: i64,
}

/// A saved reading-list item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadingItem {
    pub url: String,
    pub title: String,
    pub saved_at: i64,
}

/// A visited-page history record (never populated by private tabs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: i64,
}

/// State of a single open browser tab.
#[derive(Clone, Debug)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub history_stack: Vec<String>,
    pub history_index: Option<usize>,
    pub private: bool,
    pub loading: bool,
    pub reader_mode: bool,
    pub error: Option<String>,
    pub blocks: Vec<PageBlock>,
    pub request_id: u64,
    /// The web engine has this tab: it keeps the pages gone back to.
    pub live: bool,
    pub live_back: bool,
    pub live_forward: bool,
}

impl Tab {
    pub fn new(id: u64, private: bool) -> Self {
        Self {
            id,
            title: String::new(),
            url: String::new(),
            history_stack: Vec::new(),
            history_index: None,
            private,
            loading: false,
            reader_mode: false,
            error: None,
            blocks: Vec::new(),
            request_id: 0,
            live: false,
            live_back: false,
            live_forward: false,
        }
    }

    pub fn is_start_page(&self) -> bool {
        self.url.is_empty() || self.url == "about:start"
    }

    pub fn can_go_back(&self) -> bool {
        if self.live { return self.live_back }
        self.history_index.is_some_and(|i| i > 0)
    }

    pub fn can_go_forward(&self) -> bool {
        if self.live { return self.live_forward }
        self.history_index
            .is_some_and(|i| i + 1 < self.history_stack.len())
    }

    /// Pushes a new URL onto the tab's session history, truncating forward entries.
    pub fn push_url(&mut self, url: String) {
        if let Some(idx) = self.history_index {
            if self.history_stack.get(idx).map(String::as_str) == Some(url.as_str()) {
                self.url = url;
                return;
            }
            self.history_stack.truncate(idx + 1);
        }
        self.history_stack.push(url.clone());
        self.history_index = Some(self.history_stack.len() - 1);
        self.url = url;
    }

    /// Steps back one entry in the tab's session history.
    pub fn go_back(&mut self) -> Option<String> {
        let idx = self.history_index?;
        if idx == 0 {
            return None;
        }
        let next = idx - 1;
        self.history_index = Some(next);
        let url = self.history_stack[next].clone();
        self.url = url.clone();
        Some(url)
    }

    /// Steps forward one entry in the tab's session history.
    pub fn go_forward(&mut self) -> Option<String> {
        let idx = self.history_index?;
        if idx + 1 >= self.history_stack.len() {
            return None;
        }
        let next = idx + 1;
        self.history_index = Some(next);
        let url = self.history_stack[next].clone();
        self.url = url.clone();
        Some(url)
    }

    /// Counts how many blocks match a case-insensitive find query.
    pub fn count_matches(&self, query: &str) -> usize {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return 0;
        }
        self.blocks
            .iter()
            .filter(|b| b.text().to_lowercase().contains(&q))
            .count()
    }
}

/// Complete browser state including tabs and atomic JSON stores.
pub struct BrowserState {
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    next_tab_id: u64,
    pub bookmarks: Vec<Bookmark>,
    pub reading_list: Vec<ReadingItem>,
    pub history: Vec<HistoryEntry>,
    data_dir: PathBuf,
    cache_dir: PathBuf,
}

impl BrowserState {
    /// Opens persistent state in the standard AzulejoOS app data/cache paths.
    pub fn open_default() -> Self {
        let data_dir = azulejo::paths::app_data().join("azulejo.browser");
        let cache_dir = azulejo::paths::cache().join("azulejo.browser");
        Self::new(data_dir, cache_dir)
    }

    /// Opens persistent state under explicit directories (handy for tests).
    pub fn new(data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        let bookmarks = load_json(&data_dir.join("bookmarks.json"));
        let reading_list = load_json(&data_dir.join("reading.json"));
        let history = load_json(&data_dir.join("history.json"));
        Self {
            tabs: vec![Tab::new(1, false)],
            active_tab: 0,
            next_tab_id: 2,
            bookmarks,
            reading_list,
            history,
            data_dir,
            cache_dir,
        }
    }

    pub fn active(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active_tab]
    }

    pub fn tab_by_id_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Opens a new tab (regular or private) and makes it active.
    pub fn new_tab(&mut self, private: bool) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(Tab::new(id, private));
        self.active_tab = self.tabs.len() - 1;
        id
    }

    /// Switches to the tab with the given ID.
    pub fn switch_tab(&mut self, id: u64) -> bool {
        if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
            self.active_tab = pos;
            true
        } else {
            false
        }
    }

    /// Closes a tab by ID. If it was the last open tab, opens a fresh regular tab.
    pub fn close_tab(&mut self, id: u64) {
        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.tabs.remove(pos);
        if self.tabs.is_empty() {
            let new_id = self.next_tab_id;
            self.next_tab_id += 1;
            self.tabs.push(Tab::new(new_id, false));
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if pos < self.active_tab {
            self.active_tab -= 1;
        }
    }

    /// Records a page visit in persistent history unless the tab is private.
    pub fn record_visit(&mut self, tab_id: u64, url: &str, title: &str, visited_at: i64) -> bool {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return false;
        };
        if tab.private || url.is_empty() || url == "about:start" {
            return true;
        }
        let clean_title = if title.trim().is_empty() {
            display_host(url)
        } else {
            title.trim().to_string()
        };
        self.history.retain(|h| h.url != url);
        self.history.insert(
            0,
            HistoryEntry {
                url: url.to_string(),
                title: clean_title,
                visited_at,
            },
        );
        self.history.truncate(MAX_HISTORY);
        save_json(&self.data_dir.join("history.json"), &self.history)
    }

    pub fn is_bookmarked(&self, url: &str) -> bool {
        !url.is_empty() && self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn add_bookmark(&mut self, url: &str, title: &str, added_at: i64) -> bool {
        if url.is_empty() || url == "about:start" {
            return false;
        }
        let clean_title = if title.trim().is_empty() {
            display_host(url)
        } else {
            title.trim().to_string()
        };
        self.bookmarks.retain(|b| b.url != url);
        self.bookmarks.insert(
            0,
            Bookmark {
                url: url.to_string(),
                title: clean_title,
                added_at,
            },
        );
        save_json(&self.data_dir.join("bookmarks.json"), &self.bookmarks)
    }

    pub fn remove_bookmark(&mut self, url: &str) -> bool {
        self.bookmarks.retain(|b| b.url != url);
        save_json(&self.data_dir.join("bookmarks.json"), &self.bookmarks)
    }

    pub fn is_in_reading_list(&self, url: &str) -> bool {
        !url.is_empty() && self.reading_list.iter().any(|r| r.url == url)
    }

    pub fn add_reading_item(&mut self, url: &str, title: &str, saved_at: i64) -> bool {
        if url.is_empty() || url == "about:start" {
            return false;
        }
        let clean_title = if title.trim().is_empty() {
            display_host(url)
        } else {
            title.trim().to_string()
        };
        self.reading_list.retain(|r| r.url != url);
        self.reading_list.insert(
            0,
            ReadingItem {
                url: url.to_string(),
                title: clean_title,
                saved_at,
            },
        );
        save_json(&self.data_dir.join("reading.json"), &self.reading_list)
    }

    pub fn remove_reading_item(&mut self, url: &str) -> bool {
        self.reading_list.retain(|r| r.url != url);
        save_json(&self.data_dir.join("reading.json"), &self.reading_list)
    }

    /// Clears browsing history and cache files atomically.
    pub fn clear_browsing_data(&mut self) -> bool {
        self.history.clear();
        let saved = save_json(&self.data_dir.join("history.json"), &self.history);
        if self.cache_dir.exists() {
            let _ = fs::remove_dir_all(&self.cache_dir);
        }
        saved
    }
}

fn load_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Vec<T> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_json<T: Serialize>(path: &Path, items: &[T]) -> bool {
    let Ok(json) = serde_json::to_string_pretty(items) else {
        return false;
    };
    azulejo::paths::write_atomic(path, &json).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_urls_domains_and_search_queries() {
        assert_eq!(normalize_input("   "), None);
        assert_eq!(
            normalize_input("https://azulejo.org").as_deref(),
            Some("https://azulejo.org")
        );
        assert_eq!(
            normalize_input("http://example.org/test").as_deref(),
            Some("http://example.org/test")
        );
        assert_eq!(
            normalize_input("example.org").as_deref(),
            Some("https://example.org")
        );
        assert_eq!(
            normalize_input("docs.example.org/start").as_deref(),
            Some("https://docs.example.org/start")
        );
        assert_eq!(
            normalize_input("localhost:8080/health").as_deref(),
            Some("http://localhost:8080/health")
        );
        assert_eq!(
            normalize_input("azulejo phone os").as_deref(),
            Some("https://html.duckduckgo.com/html/?q=azulejo+phone+os")
        );
        assert!(is_secure_url("https://example.org"));
        assert!(!is_secure_url("http://example.org"));
    }

    #[test]
    fn tab_back_and_forward_navigation() {
        let mut tab = Tab::new(1, false);
        assert!(!tab.can_go_back());
        assert!(!tab.can_go_forward());

        tab.push_url("https://a.example".into());
        tab.push_url("https://b.example".into());
        tab.push_url("https://c.example".into());
        assert!(tab.can_go_back());
        assert!(!tab.can_go_forward());

        assert_eq!(tab.go_back().as_deref(), Some("https://b.example"));
        assert!(tab.can_go_back());
        assert!(tab.can_go_forward());

        assert_eq!(tab.go_back().as_deref(), Some("https://a.example"));
        assert!(!tab.can_go_back());
        assert!(tab.can_go_forward());

        assert_eq!(tab.go_forward().as_deref(), Some("https://b.example"));
        // Navigating to a new page drops the forward entry (c.example).
        tab.push_url("https://d.example".into());
        assert!(!tab.can_go_forward());
        assert_eq!(tab.history_stack, vec!["https://a.example", "https://b.example", "https://d.example"]);
    }

    #[test]
    fn private_tab_never_writes_to_history() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let cache = tmp.path().join("cache");
        let mut state = BrowserState::new(data.clone(), cache.clone());

        let reg_id = state.active().id;
        assert!(state.record_visit(reg_id, "https://public.example", "Public", 100));
        assert_eq!(state.history.len(), 1);

        let priv_id = state.new_tab(true);
        assert!(state.record_visit(priv_id, "https://secret.example", "Secret", 200));
        assert_eq!(state.history.len(), 1);
        assert!(state.history.iter().all(|h| h.url != "https://secret.example"));

        // Reloading from disk also never contains the private visit.
        let reloaded = BrowserState::new(data, cache);
        assert_eq!(reloaded.history.len(), 1);
        assert_eq!(reloaded.history[0].url, "https://public.example");
    }

    #[test]
    fn bookmarks_reading_list_and_clear_browsing_data_persist() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let cache = tmp.path().join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("page.cache"), b"cached").unwrap();

        let mut state = BrowserState::new(data.clone(), cache.clone());
        let tab_id = state.active().id;

        assert!(state.add_bookmark("https://one.example", "One", 10));
        assert!(state.add_reading_item("https://read.example", "Read Later", 20));
        assert!(state.record_visit(tab_id, "https://visited.example", "Visited", 30));
        assert!(state.is_bookmarked("https://one.example"));
        assert!(state.is_in_reading_list("https://read.example"));

        // Reload and verify persistence.
        let mut reloaded = BrowserState::new(data.clone(), cache.clone());
        assert_eq!(reloaded.bookmarks.len(), 1);
        assert_eq!(reloaded.reading_list.len(), 1);
        assert_eq!(reloaded.history.len(), 1);

        // Clear browsing data removes history and cache, keeping bookmarks and reading list.
        assert!(reloaded.clear_browsing_data());
        assert!(reloaded.history.is_empty());
        assert!(!cache.exists());

        let after_clear = BrowserState::new(data, cache);
        assert!(after_clear.history.is_empty());
        assert_eq!(after_clear.bookmarks.len(), 1);
        assert_eq!(after_clear.reading_list.len(), 1);
    }

    #[test]
    fn closing_last_tab_opens_fresh_regular_tab() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = BrowserState::new(tmp.path().join("d"), tmp.path().join("c"));
        let first_id = state.active().id;
        state.close_tab(first_id);
        assert_eq!(state.tabs.len(), 1);
        assert_ne!(state.active().id, first_id);
        assert!(!state.active().private);
    }
}
