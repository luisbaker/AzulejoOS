// SPDX-License-Identifier: MIT
use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn notes() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    // The last one is text at twice the size: nothing may be out of reach.
    for (theme, settings) in [("dark", "{}"), ("light", r#"{"light":true}"#), ("large", r#"{"textScale":2}"#)] {
        for language in ["en", "pt"] {
            d.settings(settings);
            flow(&d, language, theme);
        }
    }
    motion(&d);
}

/// How each motion starts, that it ends in its place, and that a touch in
/// the middle of one counts.
fn motion(d: &Driver) {
    azulejo::lang::set("en");
    d.settings("{}");
    let mut storage = azulejo::Storage::open("azulejo.notas");
    let notes: Vec<_> = (0..4).map(|i| serde_json::json!({ "id": i.to_string(), "text": format!("Note {i}\nText"), "at": 0 })).collect();
    assert!(storage.set("notes", &serde_json::to_string(&notes).unwrap()));
    let ui = azulejo_notas::open().unwrap();
    ui.show().unwrap();
    d.wait(80);
    let (first, last) = (d.place(&ui, "Note 0").0, d.place(&ui, "Note 3").0);
    assert!(first > 17. && last > first, "rows come in one after the other: {first} {last}");
    d.shot("motion-1-open");
    d.wait(500);
    let rest = d.place(&ui, "Note 0").0;
    assert!(rest < first && d.place(&ui, "Note 3").0 == rest, "and stop in line");

    d.press(240., 140.);
    d.wait(100);
    d.shot("motion-2-press");
    d.release(240., 140.);
    d.wait(40);
    let page = d.place(&ui, "note").0;
    d.shot("motion-3-page");
    d.wait(400);
    assert!(page > d.place(&ui, "note").0 + 5., "a page slides in");
    d.tap_only(&ui, "delete");
    d.wait(40);
    let message = d.place(&ui, "Note deleted").1;
    d.wait(400);
    assert!(message > d.place(&ui, "Note deleted").1 + 5., "a message comes from below");
    d.tap_only(&ui, "undo");
    d.wait(16);
    assert!(d.shows(&ui, "Note 0"));
    d.wait(400);
    assert!(!d.shows(&ui, "Note deleted"));

    d.tap(&ui, "More");
    d.tap_only(&ui, "delete all");
    d.wait(40);
    let question = d.place(&ui, "Delete all notes?").1;
    d.shot("motion-4-dialog");
    d.wait(80);
    d.tap_only(&ui, "cancel");
    d.wait(400);
    assert!(!d.shows(&ui, "Delete all notes?") && d.shows(&ui, "Note 0"), "a touch in the middle of a motion counts");
    d.tap(&ui, "More");
    d.tap(&ui, "delete all");
    assert!(question > d.place(&ui, "Delete all notes?").1 + 5., "a dialog comes from below");
    d.back();

    d.tap_only(&ui, "Start");
    d.wait(48);
    d.shot("motion-5-leave");
    d.wait(900);
    assert!(d.place(&ui, "Note 0").0 == rest, "back in its place when it isn't covered");
    drop(ui);

    d.settings(r#"{"reducedMotion":true}"#);
    let ui = azulejo_notas::open().unwrap();
    ui.show().unwrap();
    d.wait(24);
    assert!(d.place(&ui, "Note 0").0 == rest && d.place(&ui, "Note 3").0 == rest, "reduced motion only fades");
    d.wait(200);
    d.tap_only(&ui, "new");
    d.wait(24);
    let page = d.place(&ui, "note").0;
    d.wait(300);
    assert!(page == d.place(&ui, "note").0);
}

fn flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let tile = azulejo::paths::tiles().join("azulejo.notas.json");
    let ui = azulejo_notas::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    assert!(d.shows(&ui, t("No notes yet", "Ainda não há notas")));
    d.tap(&ui, t("new", "nova"));
    d.keys("Compras\nLeite, pão");
    assert_eq!(ui.get_text(), "Compras\nLeite, pão", "typing goes to the note at once");
    d.shot(&format!("notas-{language}-{theme}-1"));
    d.wait(1100);
    assert!(tile.exists(), "kept while typing");
    d.back();
    assert!(d.shows(&ui, "Compras"), "Back keeps the note");
    d.shot(&format!("notas-{language}-{theme}-2"));
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&tile).unwrap()).unwrap();
    assert_eq!((v["title"].as_str(), v["body"].as_str()), (Some("Compras"), Some("Leite, pão")));
    drop(ui);

    let ui = azulejo_notas::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    d.tap(&ui, "Compras");
    assert!(ui.get_text().starts_with("Compras"), "still there after closing");
    d.tap(&ui, t("delete", "apagar"));
    let empty = t("No notes yet", "Ainda não há notas");
    assert!(d.shows(&ui, empty) && !tile.exists());
    d.shot(&format!("notas-{language}-{theme}-3"));
    d.tap(&ui, t("undo", "anular"));
    assert!(d.shows(&ui, "Compras") && tile.exists(), "undo brings the note and its tile back");

    let more = t("More", "Mais");
    d.tap(&ui, more);
    assert!(d.shows(&ui, t("delete all", "apagar todas")));
    d.back();
    assert!(!d.shows(&ui, t("delete all", "apagar todas")), "Back closes the menu");
    let question = t("Delete all notes?", "Apagar todas as notas?");
    for leave in 0..3 {
        d.tap(&ui, more);
        if leave == 0 { d.shot(&format!("notas-{language}-{theme}-4")) }
        d.tap(&ui, t("delete all", "apagar todas"));
        assert!(d.shows(&ui, question));
        if leave == 0 { d.shot(&format!("notas-{language}-{theme}-5")) }
        match leave { 0 => d.back(), 1 => d.touch(240., 300.), _ => d.tap(&ui, t("cancel", "cancelar")) }
        assert!(!d.shows(&ui, question) && d.shows(&ui, "Compras"), "leaving the question deletes nothing");
    }
    d.tap(&ui, more);
    d.tap(&ui, t("delete all", "apagar todas"));
    d.tap(&ui, t("delete", "apagar"));
    assert!(d.shows(&ui, empty) && !tile.exists());
}
