// SPDX-License-Identifier: MIT
use std::{fs, path::Path, process::{Command, Output}};

/// Runs the command with its files in `home`.
fn azulejo(home: &Path, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_azulejo"));
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "AZULEJO_SYSTEM_APPS"] {
        c.env(var, home.join(var));
    }
    c.env_remove("AZULEJO_KEY").current_dir(home).args(args).output().unwrap()
}
fn out(o: &Output) -> String { String::from_utf8_lossy(&o.stdout).into_owned() }
fn err(o: &Output) -> String { String::from_utf8_lossy(&o.stderr).into_owned() }

#[test]
fn a_new_app_passes_check() {
    let home = tempfile::tempdir().unwrap();
    let name = r#"Olá "mundo" \{1}"#;
    let made = azulejo(home.path(), &["new", "app", "org.example.my_app", name]);
    assert!(made.status.success(), "{}", err(&made));
    let checked = azulejo(home.path(), &["check", "app"]);
    assert!(checked.status.success() && out(&checked).trim() == "ok: org.example.my_app", "{}", err(&checked));

    let m = azulejo::packages::manifest(&home.path().join("app")).unwrap();
    assert_eq!((m.name.as_str(), m.exec.as_str()), (name, "org-example-my-app"));
    for file in ["Cargo.toml", "build.rs", "src/main.rs", "ui/main.slint", "lang/pt.po"] {
        let text = fs::read_to_string(home.path().join("app").join(file)).unwrap();
        for left in ["@ID@", "@NAME@", "@PROGRAM@"] { assert!(!text.contains(left), "{file} still has {left}") }
    }
    let slint = fs::read_to_string(home.path().join("app/ui/main.slint")).unwrap();
    assert!(slint.contains(r#"title: "Olá \"mundo\" \\{1}";"#), "the name is quoted for Slint");
    assert!(!azulejo(home.path(), &["new", "app", "org.example.other"]).status.success(), "never over a folder that exists");
}

#[test]
fn bad_words_are_refused() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(azulejo(home.path(), &["new", "x", "../x"]).status.code(), Some(1));
    assert_eq!(azulejo(home.path(), &["new", "x", "org.example.x", "a\nExec=evil"]).status.code(), Some(1));
    assert!(!home.path().join("x").exists());
    for wrong in [&["new", "x"][..], &["fly"], &["package", "x", "--target"], &["list", "--what"]] {
        assert_eq!(azulejo(home.path(), wrong).status.code(), Some(2), "{wrong:?}");
    }
    assert!(azulejo(home.path(), &[]).status.success());
    assert!(err(&azulejo(home.path(), &["run", "org.example.none"])).contains("no such app"));
}

#[test]
fn install_list_remove() {
    let home = tempfile::tempdir().unwrap();
    assert!(azulejo(home.path(), &["new", "app", "org.example.app"]).status.success());
    let program = home.path().join("program");
    fs::write(&program, "x").unwrap();
    let unsigned = azulejo(home.path(), &["package", "app", "--program", "program"]);
    assert!(!unsigned.status.success() && err(&unsigned).contains("azulejo key"), "{}", err(&unsigned));
    let key = azulejo(home.path(), &["key"]);
    assert!(key.status.success() && out(&key).trim().len() == 64, "{}", err(&key));
    assert!(!azulejo(home.path(), &["key"]).status.success());
    let made = azulejo(home.path(), &["package", "app", "--program", "program"]);
    let azl = out(&made).trim().to_string();
    assert!(made.status.success() && home.path().join(&azl).is_file(), "{}", err(&made));
    let installed = azulejo(home.path(), &["install", &azl]);
    assert!(installed.status.success() && err(&installed).contains("no permissions"), "{}", err(&installed));
    assert!(out(&azulejo(home.path(), &["list"])).starts_with("org.example.app\t0.1.0\tApp\t"));
    assert!(azulejo(home.path(), &["permissions", "org.example.app"]).status.success());
    for wrong in [&["permissions", "azulejo.notes"][..], &["permissions", "org.example.app", "internet", "on"], &["permissions", "org.example.app", "internet"]] { assert!(!azulejo(home.path(), wrong).status.success(), "{wrong:?}") }
    assert!(azulejo(home.path(), &["remove", "org.example.app"]).status.success());
    assert!(out(&azulejo(home.path(), &["list"])).is_empty());
    assert!(!azulejo(home.path(), &["remove", "org.example.app"]).status.success());
    assert!(azulejo(home.path(), &["remove", "org.example.app", "--data"]).status.success());
}

#[test]
fn desktop_entry() {
    let home = tempfile::tempdir().unwrap();
    assert!(azulejo(home.path(), &["new", "app", "org.example.app"]).status.success());
    let text = out(&azulejo(home.path(), &["desktop", "app", "/usr/lib/azulejo/apps/app"]));
    for line in ["Exec=\"/usr/lib/azulejo/apps/app/bin/org-example-app\"", "Icon=/usr/lib/azulejo/apps/app/icon.svg", "StartupWMClass=org.example.app"] {
        assert!(text.lines().any(|l| l == line), "{line} in {text}");
    }
}

/// Builds and packages a new app against this checkout. Slow:
/// `cargo test -p azulejo-cli -- --ignored`
#[test]
#[ignore = "builds a whole app"]
fn a_new_app_builds() {
    let home = tempfile::tempdir().unwrap();
    assert!(azulejo(home.path(), &["new", "app", "org.example.app", r#"A "minha" \{app}"#]).status.success());
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_str().unwrap().replace('\\', "/");
    fs::create_dir(home.path().join(".cargo")).unwrap();
    fs::write(home.path().join(".cargo/config.toml"), format!(
        "[patch.\"https://github.com/luisbaker/AzulejoOS\"]\nazulejo = {{ path = \"{crates}/azulejo\" }}\nazulejo-build = {{ path = \"{crates}/build\" }}\n")).unwrap();
    fs::copy(format!("{crates}/../Cargo.lock"), home.path().join("app/Cargo.lock")).unwrap();
    assert!(azulejo(home.path(), &["key"]).status.success());
    let made = azulejo(home.path(), &["package", "app"]);
    assert!(made.status.success(), "{}", err(&made));
    let azl = out(&made).trim().to_string();
    let installed = azulejo(home.path(), &["install", &azl]);
    assert!(installed.status.success(), "{}", err(&installed));
}
