// SPDX-License-Identifier: MIT
use azulejo::{packages, paths, Storage, Tile};
use std::{env, fs, path::Path};

#[test]
fn existing_profiles_keep_their_files_and_new_profiles_use_english_ids() {
    let home = tempfile::tempdir().unwrap();
    env::set_var("XDG_DATA_HOME", home.path().join("data"));
    env::set_var("XDG_STATE_HOME", home.path().join("state"));
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
    env::set_var("AZULEJO_SYSTEM_APPS", &apps);
    for (old, new) in [
        ("telefone", "phone"), ("mensagens", "messages"), ("notas", "notes"),
        ("fotos", "photos"), ("ficheiros", "files"), ("contactos", "contacts"),
    ] {
        let m = packages::manifest(&apps.join(new)).unwrap();
        let old_id = format!("azulejo.{old}");
        assert_eq!(m.id, format!("azulejo.{new}"));
        assert_eq!(m.exec, format!("azulejo-{new}"));
        assert_eq!(packages::canonical_id(&old_id), m.id);
        assert!(m.names.contains_key("pt"));
        let previous = paths::app_data().join(&old_id).join("storage.json");
        let current = paths::app_data().join(&m.id).join("storage.json");
        paths::write_atomic(&previous, r#"{"draft":"old"}"#).unwrap();
        let mut storage = Storage::open(&m.id);
        assert_eq!(storage.get("draft"), Some("old"));
        assert!(storage.set("draft", "updated"));
        assert!(!current.exists());
        paths::write_atomic(&current, r#"{"draft":"new"}"#).unwrap();
        assert_eq!(Storage::open(&m.id).get("draft"), Some("new"));
        assert!(fs::read_to_string(previous).unwrap().contains("updated"));

        let old_tile = paths::tiles().join(format!("{old_id}.json"));
        paths::write_atomic(&old_tile, "{}").unwrap();
        let tile = Tile::new(&m.id);
        assert_eq!(tile.path(), old_tile.as_path());
        tile.clear();
        assert!(!old_tile.exists());
        assert_eq!(Tile::new(&m.id).path(), paths::tiles().join(format!("{}.json", m.id)));
    }
    assert_eq!(packages::canonical_id("org.example.notas"), "org.example.notas");
    let old = paths::apps().join("azulejo.notas");
    paths::write_atomic(&old.join("azulejo.json"), r#"{"id":"azulejo.notas","name":"Notes","version":"1","exec":"azulejo-notas"}"#).unwrap();
    paths::write_atomic(&old.join("icon.svg"), "<svg/>").unwrap();
    let installed = packages::installed();
    assert!(!installed.contains_key("azulejo.notas"));
    assert_eq!(installed["azulejo.notes"].0.exec, "azulejo-notes");
}
