// SPDX-License-Identifier: MIT
//! The start screen as the owner uses it: unlock, tiles, settings.
#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt};

use slint::ComponentHandle;

#[test]
fn shell() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    // Stands in for the system's check: reads the PIN up to its zero byte.
    let check = home.path().join("check");
    fs::write(&check, "#!/bin/sh\n[ \"$2\" = nonull ] && [ \"$(tr -d '\\0')\" = 2580 ]\n").unwrap();
    fs::set_permissions(&check, fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("AZULEJO_PIN_CHECK", &check);
    std::env::set_var("AZULEJO_SYSTEM_APPS", concat!(env!("CARGO_MANIFEST_DIR"), "/../apps"));
    azulejo::lang::set("en_US.UTF-8");
    azulejo::Tile::new("azulejo.notas").update(2, "Shopping", "Milk, bread");

    let ui = azulejo_shell::open().unwrap();
    ui.show().unwrap();
    d.wait(400);
    assert!(ui.get_locked(), "starts locked");
    d.shot("start-1-lock");
    d.touch(200., 300.);
    d.wait(400);
    for k in ["1", "2", "3", "4"] { d.tap(&ui, k); }
    d.tap(&ui, "Unlock");
    d.wait(1600);
    assert!(ui.get_locked() && ui.get_wrong(), "a wrong PIN stays locked");
    for k in ["2", "5", "8", "0"] { d.tap(&ui, k); }
    d.shot("start-2-pin");
    d.tap(&ui, "Unlock");
    d.wait(800);
    assert!(!ui.get_locked(), "the right PIN opens it");
    for app in ["Phone", "Messages", "Notes"] { assert!(d.shows(&ui, app), "{app} has a tile"); }
    d.shot("start-3-tiles");
    ui.set_page(1);
    d.wait(400);
    d.shot("start-4-apps");
    d.tap(&ui, "Settings");
    d.wait(300);
    d.tap(&ui, "Português");
    d.wait(300);
    assert!(d.shows(&ui, "Reiniciar"), "the language changes at once");
    d.tap(&ui, "Cor 7");
    assert_eq!(azulejo::accent(), slint::Color::from_rgb_u8(0xe5, 0x14, 0));
    d.shot("start-5-settings");
    azulejo_shell::show(&ui, "home");
    d.wait(400);
    assert!(d.shows(&ui, "Notas"));
    azulejo_shell::show(&ui, "lock");
    d.wait(200);
    assert!(ui.get_locked() && ui.get_pin().is_empty());
}
