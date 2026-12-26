// SPDX-License-Identifier: MIT
//! An app's live tile, and small values that stay between runs.

use std::{collections::BTreeMap, fs, io, path::PathBuf};

use crate::paths;

/// The app's live tile. The start screen picks changes up by itself.
#[derive(Clone)]
pub struct Tile { id: String, file: PathBuf }

impl Tile {
    pub fn new(app_id: &str) -> Self {
        let file = crate::packages::existing_path(app_id, |id| paths::tiles().join(format!("{id}.json")));
        Tile { id: crate::packages::canonical_id(app_id).into(), file }
    }

    pub fn path(&self) -> &std::path::Path { &self.file }

    pub fn update(&self, count: u32, title: &str, body: &str) {
        if crate::broker::sandboxed() { return report("tile", crate::broker::app(&serde_json::json!({ "action": "tile", "count": count, "title": title, "body": body })).map(drop)) }
        let v = serde_json::json!({ "id": self.id, "count": count, "title": title, "body": body });
        report("tile", paths::write_atomic(&self.file, &format!("{v}\n")));
    }

    /// Pictures that take turns on the tile, at most five. Use small ones of
    /// the app's own, about 906 × 444: the start screen loads them.
    /// An installed app can't have them yet.
    pub fn pictures(&self, pictures: &[PathBuf]) {
        let v = serde_json::json!({ "id": self.id, "count": 0, "title": "", "body": "", "pictures": pictures });
        report("tile", paths::write_atomic(&self.file, &format!("{v}\n")));
    }

    pub fn clear(&self) {
        if crate::broker::sandboxed() { return self.update(0, "", "") }
        match fs::remove_file(&self.file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => report("tile", Err(e)),
            _ => {}
        }
    }
}

/// Text values, by key.
pub struct Storage { file: PathBuf, values: BTreeMap<String, String> }

impl Storage {
    pub fn open(app_id: &str) -> Self {
        let file = crate::packages::existing_path(app_id, |id| paths::app_data().join(id).join("storage.json"));
        let values = match fs::read_to_string(&file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                report("storage", fs::rename(&file, file.with_extension("bad"))); // kept, not overwritten
                BTreeMap::new()
            }),
            Err(_) => BTreeMap::new(),
        };
        Storage { file, values }
    }

    pub fn get(&self, key: &str) -> Option<&str> { self.values.get(key).map(String::as_str) }

    /// Says whether it reached the disk.
    #[must_use = "tell the user when it wasn't saved"]
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        self.values.insert(key.into(), value.into());
        let r = paths::write_atomic(&self.file, &serde_json::to_string(&self.values).unwrap());
        let ok = r.is_ok();
        report("storage", r);
        ok
    }
}

fn report(what: &str, r: io::Result<()>) {
    if let Err(e) = r {
        eprintln!("azulejo: {what}: {e}");
    }
}
