// SPDX-License-Identifier: MIT
use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn notes() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    for language in ["en", "pt"] { flow(&d, language) }
}

fn flow(d: &Driver, language: &str) {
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
    d.shot(&format!("notas-{language}-1"));
    d.wait(1100);
    assert!(tile.exists(), "kept while typing");
    d.back();
    assert!(d.shows(&ui, "Compras"), "Back keeps the note");
    d.shot(&format!("notas-{language}-2"));
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&tile).unwrap()).unwrap();
    assert_eq!((v["title"].as_str(), v["body"].as_str()), (Some("Compras"), Some("Leite, pão")));
    drop(ui);

    let ui = azulejo_notas::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    d.tap(&ui, "Compras");
    assert!(ui.get_text().starts_with("Compras"), "still there after closing");
    d.tap(&ui, t("delete", "apagar"));
    assert!(d.shows(&ui, t("No notes yet", "Ainda não há notas")) && !tile.exists());
}
