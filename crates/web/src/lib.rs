// SPDX-License-Identifier: MIT
//! What an app and `azulejo-web` tell each other: one JSON object per line,
//! the app on the program's standard input, the answers on its output. The
//! pictures go through a file in memory that both map (`Frame`).

use serde::{Deserialize, Serialize};

/// Where the web engine is, when the system has one.
pub const ENGINE: &str = "/usr/lib/libWPEWebKit-2.0.so.1";
/// The most a picture can hold: a screen of 1440 by 3120 points, 4 bytes each.
pub const SLOT: usize = 1440 * 3120 * 4;
/// The app draws one while the engine writes the other.
pub const SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finger { Down, Move, Up, Cancel }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Key { Backspace, Enter }

/// What the app asks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Ask {
    /// The page's place on the screen, in points of the interface, and how
    /// many of the screen's points each one is.
    Size { width: i32, height: i32, scale: f64 },
    /// Opens an address in a tab, which is made if it isn't there.
    Open { tab: u64, url: String, private: bool },
    /// The tab on the screen; the others stop drawing. 0: none.
    Show { tab: u64 },
    Close { tab: u64 },
    Back { tab: u64 },
    Forward { tab: u64 },
    Reload { tab: u64 },
    Stop { tab: u64 },
    /// Marks the words on the page; empty: no more marks.
    Find { tab: u64, words: String },
    Touch { finger: Finger, id: u32, x: f64, y: f64 },
    /// What was written on the keyboard.
    Text { text: String },
    Key { key: Key },
    /// The answer to `Tell::Choose`; nothing: none of them.
    Chosen { index: Option<u32> },
    /// The app has taken this picture: its slot can be written again.
    Taken { slot: usize },
    /// Forgets cookies, stored pages and everything sites kept.
    Forget,
}

/// What the engine tells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub enum Tell {
    Page { tab: u64, url: String, title: String, loading: bool, progress: f64, back: bool, forward: bool },
    /// The page couldn't be opened.
    Failed { tab: u64, url: String, why: Why },
    /// A picture of the page: red, green, blue and opacity, a byte each.
    Frame { tab: u64, slot: usize, width: u32, height: u32 },
    /// Whether the page waits for something to be written.
    Keyboard { on: bool },
    /// The page wants another tab.
    New { url: String, private: bool },
    Matches { tab: u64, count: u32 },
    /// A list the page wants one item of.
    Choose { items: Vec<Item> },
    Saved { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item { pub index: u32, pub text: String, pub enabled: bool, pub chosen: bool }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why { Offline, Certificate, Crashed, Other }

/// Blue, green, red, opacity (what the engine draws) to red, green, blue,
/// opacity (what the interface takes).
pub fn to_rgba(from: &[u8], to: &mut [u8]) {
    let len = from.len().min(to.len()) & !3;
    for (f, t) in from[..len].chunks_exact(4).zip(to[..len].chunks_exact_mut(4)) {
        t[0] = f[2];
        t[1] = f[1];
        t[2] = f[0];
        t[3] = 255;
    }
}

/// A file's name with nothing of a path in it, for what a site wants saved.
pub fn plain_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or("");
    let name: String = last.chars().filter(|c| !c.is_control()).take(120).collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() { "download".into() } else { name.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_change_places_and_are_never_see_through() {
        let mut out = [0; 8];
        to_rgba(&[1, 2, 3, 0, 10, 20, 30, 255], &mut out);
        assert_eq!(out, [3, 2, 1, 255, 30, 20, 10, 255]);
    }

    #[test]
    fn to_rgba_handles_aligned_and_odd_lengths() {
        // 16 pixels (64 bytes, vector-aligned)
        let from: Vec<u8> = (0u8..64).collect();
        let mut to = vec![0u8; 64];
        to_rgba(&from, &mut to);
        for px in 0..16 {
            let i = px * 4;
            assert_eq!(&to[i..i + 4], &[from[i + 2], from[i + 1], from[i], 255]);
        }

        // Odd length (11 bytes -> 2 full pixels converted, 3 trailing bytes untouched)
        let odd_from = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        let mut odd_to = [0xAA; 11];
        to_rgba(&odd_from, &mut odd_to);
        assert_eq!(odd_to, [3, 2, 1, 255, 7, 6, 5, 255, 0xAA, 0xAA, 0xAA]);

        // Short / empty buffers
        let mut empty = [];
        to_rgba(&[], &mut empty);
        let mut short = [0x55; 3];
        to_rgba(&[1, 2, 3], &mut short);
        assert_eq!(short, [0x55; 3]);
    }

    #[test]
    fn a_site_cannot_choose_the_folder() {
        assert_eq!(plain_name("../../.bashrc"), "bashrc");
        assert_eq!(plain_name("a\\b\\c.pdf"), "c.pdf");
        assert_eq!(plain_name(".."), "download");
        assert_eq!(plain_name("x/\u{7}"), "download");
    }

    #[test]
    fn a_line_each_way() {
        let ask = Ask::Touch { finger: Finger::Down, id: 0, x: 1.5, y: 2.0 };
        let line = serde_json::to_string(&ask).unwrap();
        assert_eq!(line, r#"{"do":"touch","finger":"down","id":0,"x":1.5,"y":2.0}"#);
        assert_eq!(serde_json::from_str::<Ask>(&line).unwrap(), ask);
        let tell = Tell::Failed { tab: 3, url: "https://a/".into(), why: Why::Offline };
        assert_eq!(serde_json::from_str::<Tell>(&serde_json::to_string(&tell).unwrap()).unwrap(), tell);
    }
}
