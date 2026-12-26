// SPDX-License-Identifier: MIT
//! One test: where packages go is an environment variable, and those are
//! shared by every test of a process.
use std::{env::consts::ARCH, fs, io::{Read, Write}, path::{Path, PathBuf}};

use azulejo::{packages::{self, desktop_entry, erase_data, outside_entry, install, installed, manifest, package, remove, valid_id, Manifest}, paths, permissions::{Answers, Permission}, signing};

const GOOD: &str = r#"{ "id": "org.example.notes", "name": "Notas", "version": "1.0", "exec": "notes" }"#;

fn zip(to: &Path, files: &[(&str, &str)]) -> PathBuf {
    let mut z = zip::ZipWriter::new(fs::File::create(to).unwrap());
    for (name, text) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    signing::sign(to).unwrap();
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

    // Without a key nothing is packaged.
    std::env::set_var("AZULEJO_SYSTEM_DIR", t.join("no-broker"));
    std::env::set_var("AZULEJO_KEY", t.join("keys/one"));
    let e = package(&app, &t.join("program"), ARCH, Some(&t.join("a.azl"))).unwrap_err().to_string();
    assert!(e.contains("azulejo key") && !t.join("a.azl").exists(), "{e}");
    let (public, _) = signing::new_key().unwrap();
    assert_eq!(signing::public_key().unwrap(), public);
    assert!(signing::new_key().unwrap_err().to_string().contains("already"), "never over another key");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |m| fs::set_permissions(t.join("keys/one"), fs::Permissions::from_mode(m)).unwrap();
        assert_eq!(fs::metadata(t.join("keys/one")).unwrap().permissions().mode() & 0o777, 0o600);
        mode(0o644);
        assert!(signing::public_key().unwrap_err().to_string().contains("chmod 600"));
        mode(0o600);
    }

    // Made, installed, and installed again over itself.
    let azl = package(&app, &t.join("program"), ARCH, Some(&t.join("a.azl"))).unwrap();
    let m = install(&azl).unwrap();
    assert_eq!((m.id.as_str(), m.arch.as_deref()), ("org.example.notes", Some(ARCH)));
    let place = paths::apps().join("org.example.notes");
    assert_eq!(fs::read_to_string(place.join("bin/notes")).unwrap(), "one");
    assert!(!place.join("secret.txt").exists());
    let desktop = paths::data().join("applications/org.example.notes.desktop");
    let entry = fs::read_to_string(&desktop).unwrap();
    assert_eq!(entry, outside_entry(&m, &place));
    assert!(entry.contains("\nExec=azulejo-sandbox org.example.notes\n") && !entry.contains("bin/notes"), "never around the sandbox: {entry}");
    assert_eq!(packages::command(&m.id, &m, &place).get_program(), "azulejo-sandbox");
    assert_eq!(signing::key_of(&m.id), Some(public));

    fs::write(t.join("program"), "two").unwrap();
    install(&package(&app, &t.join("program"), ARCH, Some(&azl)).unwrap()).unwrap();
    assert_eq!(fs::read_to_string(place.join("bin/notes")).unwrap(), "two");
    assert_eq!(fs::read_dir(paths::apps()).unwrap().count(), 1, "nothing left behind");
    assert_eq!(installed().keys().collect::<Vec<_>>(), ["org.example.notes"]);

    // Unsigned, changed by one byte anywhere, cut short, or signed by another.
    let good = fs::read(&azl).unwrap();
    let raw = t.join("raw.azl");
    fs::write(&raw, &good[..good.len() - 104]).unwrap();
    refused(install(&raw), "isn't signed");
    for at in [0, 40, good.len() / 2, good.len() - 105, good.len() - 104, good.len() - 72, good.len() - 9] {
        let mut b = good.clone();
        b[at] ^= 1;
        fs::write(&raw, b).unwrap();
        refused(install(&raw), "signature is wrong");
    }
    fs::write(&raw, [&good[..100], &good[good.len() - 104..]].concat()).unwrap();
    refused(install(&raw), "signature is wrong");
    std::env::set_var("AZULEJO_KEY", t.join("keys/two"));
    signing::new_key().unwrap();
    fs::write(t.join("program"), "three").unwrap();
    let other_key = package(&app, &t.join("program"), ARCH, Some(&t.join("two.azl"))).unwrap();
    refused(install(&other_key), "another key");
    assert_eq!(fs::read_to_string(place.join("bin/notes")).unwrap(), "two");
    std::env::set_var("AZULEJO_KEY", t.join("keys/one"));

    // Nobody gets the system's names, and a folder with one isn't an app.
    let system = GOOD.replace("org.example.notes", "azulejo.notes").replace(" }", &format!(r#", "arch": "{ARCH}" }}"#));
    refused(install(&zip(&t.join("s.azl"), &[("azulejo.json", &system), ("icon.svg", "x"), ("bin/notes", "x")])), "the system's own");
    let fake = paths::apps().join("azulejo.notes");
    fs::create_dir(&fake).unwrap();
    fs::write(fake.join("azulejo.json"), &system).unwrap();
    fs::write(fake.join("icon.svg"), "x").unwrap();
    assert!(!installed().contains_key("azulejo.notes") && packages::outside("azulejo.notes").is_none());
    fs::remove_dir_all(&fake).unwrap();

    // Built-in browser runs inside azulejo-sandbox and is loaded only from system apps.
    let sys_browser = paths::system_apps().join("browser");
    fs::create_dir_all(sys_browser.join("bin")).unwrap();
    let browser_manifest = r#"{ "id": "azulejo.browser", "name": "Browser", "version": "0.2.0", "exec": "azulejo-browser", "permissions": ["internet"] }"#;
    fs::write(sys_browser.join("azulejo.json"), browser_manifest).unwrap();
    fs::write(sys_browser.join("icon.svg"), "<svg/>").unwrap();
    let sys_notes = paths::system_apps().join("notes");
    fs::create_dir_all(sys_notes.join("bin")).unwrap();
    fs::write(sys_notes.join("azulejo.json"), GOOD.replace("org.example.notes", "azulejo.notes")).unwrap();
    fs::write(sys_notes.join("icon.svg"), "<svg/>").unwrap();
    let fake_browser = paths::apps().join("azulejo.browser");
    fs::create_dir_all(&fake_browser).unwrap();
    fs::write(fake_browser.join("azulejo.json"), browser_manifest).unwrap();
    fs::write(fake_browser.join("icon.svg"), "<svg/>").unwrap();
    let (bm, bdir) = packages::sandboxed("azulejo.browser").unwrap();
    assert_eq!(bdir, sys_browser, "sandboxed built-in must come from system apps");
    assert_eq!(packages::command(&bm.id, &bm, &bdir).get_program(), "azulejo-sandbox");
    let (nm, ndir) = (manifest(&sys_notes).unwrap(), sys_notes.clone());
    assert_ne!(packages::command(&nm.id, &nm, &ndir).get_program(), "azulejo-sandbox");
    assert!(packages::sandboxed("azulejo.notes").is_none());
    assert!(packages::outside("azulejo.browser").is_none());
    fs::remove_dir_all(&fake_browser).unwrap();
    fs::remove_dir_all(&sys_browser).unwrap();
    fs::remove_dir_all(&sys_notes).unwrap();

    // Paths that leave the folder. The good files come first, so the bad one is reached.
    for evil in ["../evil.txt", "bin/../../../evil.txt", "/evil.txt", "C:/evil.txt", "..\\evil.txt"] {
        let bad = zip(&t.join("bad.azl"), &[("azulejo.json", GOOD), ("icon.svg", "x"), (evil, "x")]);
        refused(install(&bad), "unsafe path");
    }
    let mut z = zip::ZipWriter::new(fs::File::create(t.join("link.azl")).unwrap());
    z.add_symlink("bin", "../../..", zip::write::SimpleFileOptions::default()).unwrap();
    z.finish().unwrap();
    signing::sign(&t.join("link.azl")).unwrap();
    refused(install(&t.join("link.azl")), "unsafe path");
    assert!(!files(t).iter().any(|f| f.ends_with("evil.txt")), "nothing written outside");
    fs::write(t.join("text.azl"), "not a zip").unwrap();
    signing::sign(&t.join("text.azl")).unwrap();
    // A small file that unpacks to more than an app may have.
    let mut z = zip::ZipWriter::new(fs::File::create(t.join("huge.azl")).unwrap());
    z.start_file("azulejo.json", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
    std::io::copy(&mut std::io::repeat(0).take(201 * 1024 * 1024), &mut z).unwrap();
    z.finish().unwrap();
    signing::sign(&t.join("huge.azl")).unwrap();
    refused(install(&t.join("huge.azl")), "too big");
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
    fs::write(bad.join("azulejo.json"), r#"{ "id": "../x", "name": "a\nExec=evil", "version": "1/2", "exec": "../sh", "icon": "../app/icon.svg", "names": { "pt": "a\nExec=evil", "x]": "b" }, "permissions": ["internet", "root", "internet"] }"#).unwrap();
    let e = manifest(&bad).unwrap_err().to_string();
    for key in ["id:", "name:", "version:", "exec:", "icon:", "names: \"pt\"", "names: \"x]\"", "permissions: \"root\" is not one of internet, calls,", "permissions: \"internet\" is there twice"] { assert!(e.contains(key), "{key} in {e}") }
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
    let mut answers = Answers::default();
    answers.set("org.example.notes", Permission::Contacts, true);
    answers.save().unwrap();
    let before = files(t).len();
    for id in ["../..", "..", "", ".", "org.example.none"] { assert!(remove(id).is_err(), "{id:?}") }
    assert_eq!(files(t).len(), before);
    remove("org.example.notes").unwrap();
    assert!(!place.exists() && !desktop.exists() && files(&paths::tiles()).is_empty() && installed().is_empty());
    assert_eq!(azulejo::Storage::open("org.example.notes").get("k"), Some("v"));
    assert_eq!(Answers::load().unwrap(), Answers::default(), "it must ask again");

    // What it stored is still its own: another developer doesn't get it.
    refused(install(&other_key), "another key");
    install(&azl).unwrap();
    assert!(erase_data("org.example.notes").is_err(), "not while it is there");
    remove("org.example.notes").unwrap();
    for id in ["azulejo.notes", "..", ""] { assert!(erase_data(id).is_err(), "{id:?}") }
    erase_data("org.example.notes").unwrap();
    install(&other_key).unwrap();
    assert_eq!(azulejo::Storage::open("org.example.notes").get("k"), None);
}

/// What the built-in apps declare is on the list.
#[test]
fn built_in_apps_declare() {
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
    for app in fs::read_dir(&apps).unwrap() { manifest(&app.unwrap().path()).unwrap(); }
    let of = |app: &str| manifest(&apps.join(app)).unwrap().permissions();
    assert_eq!((of("notes"), of("phone")), (vec![], vec![Permission::Calls, Permission::Contacts]));
}

#[test]
fn desktop_entries_are_quoted() {
    let m = Manifest { id: "a.b".into(), name: "50% \\ \"x\"".into(), version: "1".into(), names: [("pt".to_string(), "Olá".to_string())].into(), exec: "p".into(), icon: "i.svg".into(), permissions: vec![], arch: None };
    let text = desktop_entry(&m, Path::new("/home/a $b%/x"));
    assert!(text.contains("Exec=\"/home/a \\\\$b%%/x/bin/p\"\n") && text.contains("Name=50% \\\\ \"x\"\nName[pt]=Olá\n"), "{text}");
}
