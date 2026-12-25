// SPDX-License-Identifier: MIT
//! One test: where packages go is an environment variable, and those are
//! shared by every test of a process.
use std::{env::consts::ARCH, fs, io::Write, path::{Path, PathBuf}};

use azulejo::{packages::{self, desktop_entry, install, installed, manifest, package, remove, valid_id, Manifest}, paths};

const GOOD: &str = r#"{ "id": "org.example.notes", "name": "Notas", "version": "1.0", "exec": "notes" }"#;

fn zip(to: &Path, files: &[(&str, &str)]) -> PathBuf {
    let mut z = zip::ZipWriter::new(fs::File::create(to).unwrap());
    for (name, text) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    to.to_path_buf()
}

/// Every file under a folder.
fn files(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .flat_map(|p| if p.is_dir() { files(&p) } else { vec![p] }).collect()
}

fn refused(r: Result<Manifest, packages::Invalid>, why: &str) {
    let e = r.expect_err("must be refused").to_string();
    assert!(e.contains(why), "{e:?} says {why:?}");
}

#[test]
fn packages() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "AZULEJO_SYSTEM_APPS"] {
        std::env::set_var(var, t.join("home").join(var));
    }
    let app = t.join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("azulejo.json"), GOOD).unwrap();
    fs::write(app.join("icon.svg"), "<svg/>").unwrap();
    fs::write(app.join("secret.txt"), "not for the package").unwrap();
    fs::write(t.join("program"), "one").unwrap();

    // Made, installed, and installed again over itself.
    let azl = package(&app, &t.join("program"), ARCH, Some(&t.join("a.azl"))).unwrap();
    let m = install(&azl).unwrap();
    assert_eq!((m.id.as_str(), m.arch.as_deref()), ("org.example.notes", Some(ARCH)));
    let place = paths::apps().join("org.example.notes");
    assert_eq!(fs::read_to_string(place.join("bin/notes")).unwrap(), "one");
    assert!(!place.join("secret.txt").exists());
    let desktop = paths::data().join("applications/org.example.notes.desktop");
    assert_eq!(fs::read_to_string(&desktop).unwrap(), desktop_entry(&m, &place));

    fs::write(t.join("program"), "two").unwrap();
    install(&package(&app, &t.join("program"), ARCH, Some(&azl)).unwrap()).unwrap();
    assert_eq!(fs::read_to_string(place.join("bin/notes")).unwrap(), "two");
    assert_eq!(fs::read_dir(paths::apps()).unwrap().count(), 1, "nothing left behind");
    assert_eq!(installed().keys().collect::<Vec<_>>(), ["org.example.notes"]);

    // Paths that leave the folder. The good files come first, so the bad one is reached.
    for evil in ["../evil.txt", "bin/../../../evil.txt", "/evil.txt", "C:/evil.txt", "..\\evil.txt"] {
        let bad = zip(&t.join("bad.azl"), &[("azulejo.json", GOOD), ("icon.svg", "x"), (evil, "x")]);
        refused(install(&bad), "unsafe path");
    }
    let mut z = zip::ZipWriter::new(fs::File::create(t.join("link.azl")).unwrap());
    z.add_symlink("bin", "../../..", zip::write::SimpleFileOptions::default()).unwrap();
    z.finish().unwrap();
    refused(install(&t.join("link.azl")), "unsafe path");
    assert!(!files(t).iter().any(|f| f.ends_with("evil.txt")), "nothing written outside");
    fs::write(t.join("text.azl"), "not a zip").unwrap();
    assert!(install(&t.join("text.azl")).is_err() && install(&t.join("none.azl")).is_err());

    // For another processor, or without its program.
    let other = if ARCH == "aarch64" { "x86_64" } else { "aarch64" };
    refused(install(&package(&app, &t.join("program"), other, Some(&t.join("o.azl"))).unwrap()), other);
    refused(install(&zip(&t.join("n.azl"), &[("azulejo.json", GOOD), ("icon.svg", "x")])), "no processor");
    let known = GOOD.replace(" }", &format!(r#", "arch": "{ARCH}" }}"#));
    refused(install(&zip(&t.join("p.azl"), &[("azulejo.json", &known), ("icon.svg", "x")])), "no bin/notes");
    assert_eq!(fs::read_to_string(place.join("bin/notes")).unwrap(), "two", "a refused package changes nothing");
    assert_eq!(fs::read_dir(paths::apps()).unwrap().count(), 1);

    // Manifests, with every problem named at once.
    let bad = t.join("bad");
    fs::create_dir(&bad).unwrap();
    refused(manifest(&bad), "azulejo.json");
    fs::write(bad.join("azulejo.json"), r#"{ "id": "../x", "name": "a\nExec=evil", "version": "1/2", "exec": "../sh", "icon": "../app/icon.svg", "names": { "pt": "a\nExec=evil", "x]": "b" } }"#).unwrap();
    let e = manifest(&bad).unwrap_err().to_string();
    for key in ["id:", "name:", "version:", "exec:", "icon:", "names: \"pt\"", "names: \"x]\""] { assert!(e.contains(key), "{key} in {e}") }
    for text in ["[]", "{", r#"{ "id": "org.example.x" }"#] {
        fs::write(bad.join("azulejo.json"), text).unwrap();
        assert!(manifest(&bad).is_err(), "{text}");
    }
    assert!(valid_id("a.b2.c_d"));
    for id in ["", "a", ".", "a.", ".a", "a..b", "A.b", "a.B", "a.1", "a/b.c", "../..", "a.b ", "á.b"] { assert!(!valid_id(id), "{id:?}") }

    // Removing keeps what the app stored, and touches only apps.
    let tile = azulejo::Tile::new("org.example.notes");
    tile.update(1, "a", "b");
    assert!(azulejo::Storage::open("org.example.notes").set("k", "v"));
    let before = files(t).len();
    for id in ["../..", "..", "", ".", "org.example.none"] { assert!(remove(id).is_err(), "{id:?}") }
    assert_eq!(files(t).len(), before);
    remove("org.example.notes").unwrap();
    assert!(!place.exists() && !desktop.exists() && files(&paths::tiles()).is_empty() && installed().is_empty());
    assert_eq!(azulejo::Storage::open("org.example.notes").get("k"), Some("v"));
}

#[test]
fn desktop_entries_are_quoted() {
    let m = Manifest { id: "a.b".into(), name: "50% \\ \"x\"".into(), version: "1".into(), names: [("pt".to_string(), "Olá".to_string())].into(), exec: "p".into(), icon: "i.svg".into(), arch: None };
    let text = desktop_entry(&m, Path::new("/home/a $b%/x"));
    assert!(text.contains("Exec=\"/home/a \\\\$b%%/x/bin/p\"\n") && text.contains("Name=50% \\\\ \"x\"\nName[pt]=Olá\n"), "{text}");
}
