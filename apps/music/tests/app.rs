// SPDX-License-Identifier: MIT
use std::fs;

use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn music() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    std::env::set_var("AZULEJO_MUSIC_NO_AUDIO", "1");

    for (theme, settings) in [("dark", "{}"), ("light", r#"{"light":true}"#), ("large", r#"{"textScale":2}"#)] {
        for language in ["en", "pt"] {
            d.settings(settings);
            flow(&d, home.path(), language, theme);
        }
    }
}

fn flow(d: &Driver, home: &std::path::Path, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };

    // 1. Empty state when Music folder has no audio files yet.
    let empty_dir = home.join(format!("empty-{language}-{theme}"));
    fs::create_dir_all(&empty_dir).unwrap();
    std::env::set_var("AZULEJO_MUSIC_DIR", &empty_dir);
    let _ = fs::remove_file(azulejo::paths::app_data().join("azulejo.music/library.json"));
    let tile = azulejo::paths::tiles().join("azulejo.music.json");
    let _ = fs::remove_file(&tile);

    let ui = azulejo_music::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    assert!(d.shows(&ui, t("Nothing playing", "Nada a tocar")));
    assert!(!tile.exists());
    drop(ui);

    // 2. Populated library: scan, play, live tile, shuffle/repeat, playlist creation.
    let music_dir = home.join(format!("music-{language}-{theme}"));
    for rel in [
        "Mariza/Fado Tradicional/01 - Rosa Branca.flac",
        "Mariza/Fado Tradicional/02 - Chuva.mp3",
        "Madredeus/O Paraiso/01 - Haja o que Houver.ogg",
    ] {
        let p = music_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"audio").unwrap();
    }
    std::env::set_var("AZULEJO_MUSIC_DIR", &music_dir);

    let ui = azulejo_music::open().unwrap();
    ui.show().unwrap();
    d.wait(300);

    // Switch to Songs pivot and play a track.
    d.tap(&ui, t("songs", "músicas"));
    assert!(d.shows(&ui, "Rosa Branca"));
    d.shot(&format!("music-{language}-{theme}-1"));
    d.tap(&ui, "Rosa Branca");
    assert!(d.shows(&ui, "Mariza"));
    assert!(ui.get_playing());
    d.shot(&format!("music-{language}-{theme}-2"));

    // Live tile shows current track and artist.
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&tile).unwrap()).unwrap();
    assert_eq!(v["title"].as_str(), Some("Rosa Branca"));
    assert_eq!(v["body"].as_str(), Some("Mariza"));

    // Next track and shuffle/repeat controls.
    d.tap(&ui, t("next", "seguinte"));
    assert!(d.shows(&ui, "Chuva"));
    d.tap(&ui, t("shuffle", "aleatório"));
    assert!(ui.get_shuffle());
    d.tap(&ui, t("repeat: off", "repetir: desligado"));
    assert_eq!(ui.get_repeat_mode(), 1);

    // Create a playlist via the AppBar.
    d.tap(&ui, t("new playlist", "nova lista"));
    d.keys("Favoritas");
    d.tap(&ui, t("save", "guardar"));
    assert!(d.shows(&ui, "Favoritas"));
}
