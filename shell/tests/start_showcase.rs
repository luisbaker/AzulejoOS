// SPDX-License-Identifier: MIT
//! A populated Start screen for the showcase. All content is sample data.

use std::path::Path;

use azulejo::{pictures::Behind, testing, Tile};
use azulejo_shell::Device;
use serde_json::json;
use slint::{ComponentHandle, Model};

#[test]
fn start_showcase() {
    let home = tempfile::tempdir().unwrap();
    let driver = testing::start(home.path());
    std::env::set_var(
        "AZULEJO_SYSTEM_APPS",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../apps"),
    );
    for service in [
        "ALARMS",
        "AUDIO",
        "BLUETOOTH",
        "MODEM",
        "NOTIFICATIONS",
        "SYSTEM",
    ] {
        std::env::set_var(format!("AZULEJO_{service}_DIR"), home.path().join(service));
    }
    azulejo::lang::set("en");
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets");
    assert!(Behind::Start.set(&assets.join("start-wallpaper.jpg")));

    driver.settings(
        &json!({
            "reducedMotion": true,
            "tileOpacity": 0.6,
            "tiles": [
                { "app": "live:clock", "size": "wide" },
                { "app": "azulejo.weather", "size": "medium" },
                { "app": "azulejo.messages", "size": "wide" },
                { "app": "azulejo.phone", "size": "medium" },
                { "app": "azulejo.calendar", "size": "medium" },
                { "app": "azulejo.photos", "size": "wide" },
                { "app": "azulejo.notes", "size": "medium" },
                { "app": "azulejo.browser", "size": "medium" },
                { "app": "azulejo.maps", "size": "small" },
                { "app": "azulejo.camera", "size": "small" },
                { "app": "azulejo.music", "size": "small" },
                { "app": "azulejo.settings", "size": "small" },
                { "app": "azulejo.tasks", "size": "wide" },
                { "app": "azulejo.files", "size": "medium" }
            ]
        })
        .to_string(),
    );
    Tile::new("azulejo.weather").update(0, "Lisbon · 16°", "Partly cloudy");
    Tile::new("azulejo.messages").update(2, "Sofia", "See you by the river at noon.");
    Tile::new("azulejo.calendar").update(0, "Ceramics", "Today · 14:30");
    Tile::new("azulejo.notes").update(0, "Weekend", "Bring the sketchbook");
    Tile::new("azulejo.tasks").update(2, "Today", "Pick up the prints");
    Tile::new("azulejo.photos").pictures(&[assets.join("start-photo.jpg")]);

    let ui = azulejo_shell::open().unwrap();
    ui.set_locked(false);
    ui.show().unwrap();
    let device = ui.global::<Device>();
    driver.until("wallpaper and live previews loaded", || {
        device.get_start_picture().size().width > 0
            && ui
                .get_tiles()
                .iter()
                .any(|tile| tile.id == "azulejo.photos" && tile.picture.size().width > 0)
            && ui
                .get_tiles()
                .iter()
                .any(|tile| tile.id == "azulejo.weather" && tile.back)
    });
    let tiles: Vec<_> = ui.get_tiles().iter().collect();
    assert_eq!(tiles.len(), 14);
    assert!((0..=2).all(|size| tiles.iter().any(|tile| tile.size == size)));
    assert!(tiles
        .iter()
        .any(|tile| { tile.id == "azulejo.messages" && tile.count == 2 && tile.title == "Sofia" }));
    assert!((device.get_tile_opacity() - 0.6).abs() < f32::EPSILON);
    ui.set_time("09:41".into());
    ui.set_date("Saturday, 26 December".into());
    driver.shot("start-showcase");
}
