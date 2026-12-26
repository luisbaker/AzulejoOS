// SPDX-License-Identifier: MIT
use std::fs;

use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn tasks() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());

    for (theme, settings) in [("dark", "{}"), ("light", r#"{"light":true}"#), ("large", r#"{"textScale":2}"#)] {
        for language in ["en", "pt"] {
            d.settings(settings);
            flow(&d, language, theme);
        }
    }
}

fn flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let data = azulejo::paths::app_data().join("azulejo.tasks/tasks.json");
    let tile = azulejo::paths::tiles().join("azulejo.tasks.json");
    let _ = fs::remove_file(&data);
    let _ = fs::remove_file(&tile);

    let ui = azulejo_tasks::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    assert!(d.shows(&ui, t("Nothing due today", "Nada para hoje")));
    assert!(!tile.exists());

    // Quick-add a task on Today pivot -> shows in Today and updates live tile.
    d.tap(&ui, t("add a task", "adicionar tarefa"));
    d.keys("Buy milk");
    d.tap(&ui, t("add", "adicionar"));
    assert!(d.shows(&ui, "Buy milk"));
    d.shot(&format!("tasks-{language}-{theme}-1"));

    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&tile).unwrap()).unwrap();
    assert_eq!(v["count"].as_u64(), Some(1));
    assert_eq!(v["title"].as_str(), Some("Buy milk"));

    // Open task, delete it, then undo from the toast.
    d.tap(&ui, "Buy milk");
    d.tap(&ui, t("delete", "apagar"));
    assert!(d.shows(&ui, t("Nothing due today", "Nada para hoje")));
    assert!(!tile.exists());
    d.tap(&ui, t("undo", "anular"));
    assert!(d.shows(&ui, "Buy milk"));
    assert!(tile.exists());

    // Complete the task via checkbox -> moves out of Today, clears live tile, shows in Done.
    let check_label = if language == "pt" { "concluir Buy milk" } else { "complete Buy milk" };
    d.tap(&ui, check_label);
    assert!(d.shows(&ui, t("Nothing due today", "Nada para hoje")));
    assert!(!tile.exists());
    d.shot(&format!("tasks-{language}-{theme}-2"));

    // Create a custom list via AppBar.
    d.tap(&ui, t("new list", "nova lista"));
    d.keys("Viagem");
    d.tap(&ui, t("save", "guardar"));
    assert!(d.shows(&ui, "Viagem"));
}
