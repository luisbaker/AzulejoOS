// SPDX-License-Identifier: MIT
//! Which tiles there are, how big and in what order; where that puts each
//! one; and the app list. No window here.

use std::{collections::HashSet, fs, io, path::Path};

use azulejo::paths;
use serde_json::{json, Value};

pub const CLOCK: &str = "live:clock";
pub const SETTINGS: &str = "azulejo.settings";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size { Small, Medium, Wide }
impl Size {
    fn name(self) -> &'static str { match self { Size::Small => "small", Size::Medium => "medium", Size::Wide => "wide" } }
    fn from(name: &str) -> Size { match name { "small" => Size::Small, "wide" => Size::Wide, _ => Size::Medium } }
    pub fn next(self) -> Size { match self { Size::Small => Size::Medium, Size::Medium => Size::Wide, Size::Wide => Size::Small } }
    fn cells(self) -> (usize, usize) { match self { Size::Small => (1, 1), Size::Medium => (2, 2), Size::Wide => (4, 2) } }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    pub app: String,
    pub size: Size,
    pub folder_name: String,
    pub children: Vec<String>,
}
impl Pinned {
    pub fn is_folder(&self) -> bool { !self.children.is_empty() }
}
fn pinned(app: &str, size: Size) -> Pinned { Pinned { app: app.into(), size, folder_name: String::new(), children: Vec::new() } }
pub fn folder(id: &str, name: &str, children: Vec<String>) -> Pinned {
    Pinned { app: id.into(), size: Size::Medium, folder_name: name.into(), children }
}

// ---------------------------------------------------------------- the file

/// The start screen's settings, as they are on the disk. Nothing when the
/// file isn't there; an error when it can't be read as settings.
fn read(file: &Path) -> io::Result<Value> {
    match fs::read_to_string(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e),
        Ok(t) => serde_json::from_str(&t).ok().filter(Value::is_object).ok_or_else(|| io::ErrorKind::InvalidData.into()),
    }
}

/// Changes one setting and leaves the others. A broken file is kept beside
/// the new one, with `.bad` at the end.
pub fn save(key: &str, value: Value) -> io::Result<()> {
    let file = paths::start_settings();
    let mut all = match read(&file) {
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            fs::rename(&file, file.with_extension("json.bad"))?;
            json!({})
        }
        all => all?,
    };
    all["version"] = json!(1);
    all[key] = value;
    paths::write_atomic(&file, &format!("{:#}\n", all))
}

pub fn setting(key: &str) -> Value { read(&paths::start_settings()).ok().map(|v| v[key].clone()).unwrap_or_default() }

pub fn save_tiles(tiles: &[Pinned]) -> io::Result<()> {
    save("tiles", tiles.iter().map(|t| {
        if t.is_folder() {
            json!({ "app": t.app, "size": t.size.name(), "name": t.folder_name, "children": t.children })
        } else {
            json!({ "app": t.app, "size": t.size.name() })
        }
    }).collect())
}

/// The tiles the user left, or the first ones. Odd entries are left out.
pub fn load(apps: &[String]) -> Vec<Pinned> {
    let saved = setting("tiles");
    let Some(list) = saved.as_array() else { return defaults(apps) };
    let mut seen = HashSet::new();
    fn canon(raw: &str) -> &str {
        match raw {
            "azulejo.pessoas" => "azulejo.contacts",
            "azulejo.relogio" => "azulejo.clock",
            "azulejo.calendario" => "azulejo.calendar",
            "azulejo.calculadora" => "azulejo.calculator",
            id => azulejo::packages::canonical_id(id),
        }
    }
    let tiles: Vec<_> = list.iter().filter_map(|t| {
        let app = t["app"].as_str().filter(|a| !a.is_empty())?;
        if let Some(kids) = t["children"].as_array() {
            let children: Vec<String> = kids.iter().filter_map(|c| c.as_str().filter(|s| !s.is_empty()).map(|s| canon(s).to_string())).collect();
            if children.len() == 1 {
                let only = children[0].clone();
                return seen.insert(only.clone()).then(|| pinned(&only, Size::from(t["size"].as_str().unwrap_or(""))));
            }
            if children.len() >= 2 && seen.insert(app.to_string()) {
                return Some(Pinned {
                    app: app.to_string(),
                    size: Size::from(t["size"].as_str().unwrap_or("")),
                    folder_name: t["name"].as_str().unwrap_or("").to_string(),
                    children,
                });
            }
            return None;
        }
        let app = canon(app);
        seen.insert(app.to_string()).then(|| pinned(app, Size::from(t["size"].as_str().unwrap_or(""))))
    }).collect();
    // An empty list is a choice; a list of nonsense isn't.
    if tiles.is_empty() && !list.is_empty() { defaults(apps) } else { tiles }
}

fn defaults(apps: &[String]) -> Vec<Pinned> {
    let first = [
        (CLOCK, Size::Wide), ("azulejo.phone", Size::Medium), ("azulejo.messages", Size::Wide), ("azulejo.notes", Size::Medium),
        ("azulejo.photos", Size::Wide), ("azulejo.calendar", Size::Medium), ("azulejo.contacts", Size::Medium),
        ("azulejo.clock", Size::Small), ("azulejo.calculator", Size::Small), ("azulejo.files", Size::Small),
        ("azulejo.camera", Size::Medium), ("azulejo.browser", Size::Medium),
    ];
    let there = |id: &str| id == CLOCK || apps.iter().any(|a| a == id);
    let mut tiles: Vec<_> = first.iter().filter(|(id, _)| there(id)).map(|(id, s)| pinned(id, *s)).collect();
    // The system's other apps are in the list, one swipe away, so that the way
    // to it stays on the first screen. The owner's own apps are here.
    tiles.extend(apps.iter().filter(|a| *a != SETTINGS && !a.starts_with("azulejo.")).map(|a| pinned(a, Size::Medium)));
    tiles.push(pinned(SETTINGS, Size::Small));
    tiles
}

// --------------------------------------------------------------- the board

/// Side margin, a small tile and the gap, on a screen 480 wide.
#[derive(Clone, Copy, Debug)]
pub struct Grid { pub columns: usize, pub margin: f32, pub cell: f32, pub gap: f32 }
impl Grid {
    pub fn new(large: bool, width: f32) -> Grid { Self::with_density(large, false, width) }
    pub fn with_density(large: bool, more: bool, width: f32) -> Grid {
        let (columns, gap) = if large { (4, 8.) } else if more { (8, 6.) } else { (6, 6.) };
        let cell = ((width - 24. - gap * (columns - 1) as f32) / columns as f32).max(24.);
        Grid { columns, margin: 12., cell, gap }
    }
    fn length(&self, cells: usize) -> f32 { cells as f32 * (self.cell + self.gap) - self.gap }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

/// Each tile goes to the first place it fits in, in order. Also says where
/// the last one ends.
pub fn places(sizes: &[Size], g: &Grid) -> (Vec<Place>, f32) {
    let (mut used, mut rows) = (HashSet::new(), 0);
    let at = sizes.iter().map(|s| {
        let (w, h) = s.cells();
        let cells = |x: usize, y: usize| (y..y + h).flat_map(move |j| (x..x + w).map(move |i| (i, j)));
        let (x, y) = (0..).flat_map(|y| (0..=g.columns - w).map(move |x| (x, y))).find(|&(x, y)| cells(x, y).all(|c| !used.contains(&c))).unwrap();
        used.extend(cells(x, y));
        rows = rows.max(y + h);
        let step = g.cell + g.gap;
        Place { x: g.margin + x as f32 * step, y: 12. + y as f32 * step, w: g.length(w), h: g.length(h) }
    }).collect();
    (at, 12. + rows as f32 * (g.cell + g.gap))
}

/// Puts tile `i` where its middle comes nearest to (x, y).
pub fn move_to(tiles: &mut Vec<Pinned>, i: usize, x: f32, y: f32, g: &Grid) {
    let tile = tiles.remove(i);
    let mut sizes: Vec<_> = tiles.iter().map(|t| t.size).collect();
    let far = |sizes: &[Size], at: usize| {
        let p = places(sizes, g).0[at];
        (p.x + p.w / 2. - x).powi(2) + (p.y + p.h / 2. - y).powi(2)
    };
    sizes.insert(i, tile.size);
    let mut best = (far(&sizes, i), i);
    for at in 0..=tiles.len() {
        let moved = sizes.remove(if at == 0 { i } else { at - 1 });
        sizes.insert(at, moved);
        let d = far(&sizes, at);
        // The place it has wins a draw, so it doesn't jump about.
        if d + 1. < best.0 { best = (d, at) }
    }
    tiles.insert(best.1, tile);
}

// ------------------------------------------------------------ the app list

/// A letter without its accent, small: "Á" is "a".
fn plain(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'į' | 'ı' => 'i',
        'ł' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'š' | 'ş' | 'ș' => 's',
        'ť' | 'ţ' | 'ț' => 't',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}
pub fn fold(name: &str) -> String { name.trim().chars().map(plain).collect() }

/// The letter an app is under: "#" for numbers and signs, a globe-like "…"
/// for other alphabets.
pub fn letter(name: &str) -> char {
    match fold(name).chars().next() {
        Some(c) if c.is_ascii_lowercase() => c,
        Some(c) if c.is_alphabetic() => '…',
        _ => '#',
    }
}
pub fn letters() -> impl Iterator<Item = char> { std::iter::once('#').chain('a'..='z').chain(std::iter::once('…')) }

/// By name, as the list and the letters are.
pub fn sort_key(name: &str) -> (usize, String) { (letters().position(|l| l == letter(name)).unwrap_or(0), fold(name)) }

/// Whether some word of the name starts with this.
pub fn matches(name: &str, search: &str) -> bool {
    let (name, search) = (fold(name), fold(search));
    name.starts_with(&search) || name.match_indices(|c: char| !c.is_alphanumeric()).any(|(i, c)| name[i + c.len()..].starts_with(&search))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Size::*;

    #[test]
    fn tiles_fill_the_first_free_place() {
        let g = Grid::new(false, 480.);
        assert_eq!((g.cell, g.length(2), g.length(4)), (71., 148., 302.));
        let l = Grid::new(true, 480.);
        assert_eq!((l.cell, l.length(2), l.length(4)), (108., 224., 456.));
        let (p, end) = places(&[Wide, Medium, Small, Wide, Small], &g);
        let xy: Vec<_> = p.iter().map(|p| (p.x, p.y)).collect();
        assert_eq!(xy, [(12., 12.), (320., 12.), (12., 166.), (89., 166.), (397., 166.)]);
        assert_eq!(end, 320.);
        assert_eq!(places(&[], &g).1, 12.);
    }

    #[test]
    fn a_tile_goes_where_it_is_dropped() {
        let g = Grid::new(false, 480.);
        let mut t: Vec<_> = ["a", "b", "c", "d"].iter().map(|a| pinned(a, Medium)).collect();
        let order = |t: &[Pinned]| t.iter().map(|t| t.app.as_str()).collect::<String>();
        move_to(&mut t, 0, 400., 90., &g);
        assert_eq!(order(&t), "bcad");
        move_to(&mut t, 2, 400., 90., &g);
        assert_eq!(order(&t), "bcad", "where it is, it stays");
        move_to(&mut t, 3, 0., 0., &g);
        assert_eq!(order(&t), "dbca");
        move_to(&mut t, 0, 80., 900., &g);
        assert_eq!(order(&t), "bcad");
    }

    #[test]
    fn names_go_by_letter_without_accents() {
        assert_eq!((letter("Água"), letter(" água"), letter("2048"), letter("Ютуб"), letter("")), ('a', 'a', '#', '…', '#'));
        let mut n = ["Zebra", "éclair", "Água", "Abc", "Echo", "7", "Ютуб"];
        n.sort_by_key(|n| sort_key(n));
        assert_eq!(n, ["7", "Abc", "Água", "Echo", "éclair", "Zebra", "Ютуб"]);
        assert!(matches("Guia da Água", "agua") && matches("Guia", "g") && !matches("Guia", "uia") && matches("x", ""));
        assert_eq!(letters().count(), 28);
    }
}
