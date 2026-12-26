// SPDX-License-Identifier: MIT
use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn clock() {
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
    let tile = azulejo::paths::tiles().join("azulejo.clock.json");

    let ui = azulejo_clock::open().unwrap();
    ui.show().unwrap();
    d.wait(300);

    // Alarms empty state + experimental label.
    assert!(d.shows(&ui, t("No alarms yet", "Ainda não há alarmes")));
    assert!(d.shows(
        &ui,
        t(
            "Alarms are experimental until wake and audio pass hardware tests.",
            "Os alarmes são experimentais até o despertar e o áudio passarem os testes no equipamento.",
        )
    ));

    // Add a recurring alarm and verify live tile is written.
    d.tap(&ui, t("new", "novo"));
    d.tap(&ui, t("Mon", "seg"));
    d.tap(&ui, t("save", "guardar"));
    assert!(d.shows(&ui, "07:30"), "saved alarm appears in list");
    assert!(tile.exists(), "next-alarm live tile is written");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&tile).unwrap()).unwrap();
    assert_eq!(v["title"].as_str(), Some("07:30"));
    assert_eq!(v["count"].as_u64(), Some(1));
    d.shot(&format!("clock-{language}-{theme}-alarms"));

    // Toggle alarm off -> tile clears; toggle back on -> tile returns.
    d.tap(&ui, t("Toggle 07:30", "Alternar 07:30"));
    assert!(!tile.exists(), "disabling the only alarm clears the tile");
    d.tap(&ui, t("Toggle 07:30", "Alternar 07:30"));
    assert!(tile.exists(), "re-enabling updates the tile");

    // Edit and delete with undo, then delete permanently to leave clean state.
    d.tap(&ui, "07:30");
    d.tap(&ui, t("delete", "apagar"));
    assert!(d.shows(&ui, t("No alarms yet", "Ainda não há alarmes")));
    assert!(!tile.exists());
    d.tap(&ui, t("undo", "anular"));
    assert!(d.shows(&ui, "07:30") && tile.exists());
    d.tap(&ui, "07:30");
    d.tap(&ui, t("delete", "apagar"));
    assert!(!tile.exists());

    // Timer tab: start, verify it persists across restart, then reset.
    d.tap(&ui, t("timer", "temporizador"));
    d.wait(300);
    d.tap(&ui, t("start", "iniciar"));
    assert!(ui.get_timer_running());
    d.shot(&format!("clock-{language}-{theme}-timer"));
    drop(ui);

    let ui = azulejo_clock::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    d.tap(&ui, t("timer", "temporizador"));
    d.wait(200);
    assert!(ui.get_timer_running(), "running timer survives restart");
    d.tap(&ui, t("reset", "repor"));
    assert!(!ui.get_timer_running());

    // Stopwatch tab: start, record lap, reopen and verify elapsed time survives restart.
    d.tap(&ui, t("stopwatch", "cronómetro"));
    d.wait(300);
    d.tap(&ui, t("start", "iniciar"));
    d.wait(200);
    d.tap(&ui, t("lap", "volta"));
    assert!(d.shows(&ui, t("Lap 1", "Volta 1")));
    d.shot(&format!("clock-{language}-{theme}-stopwatch"));
    drop(ui);

    let ui = azulejo_clock::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    d.tap(&ui, t("timer", "temporizador"));
    d.tap(&ui, t("stopwatch", "cronómetro"));
    d.wait(200);
    assert!(ui.get_stopwatch_running(), "running stopwatch survives restart");
    assert_ne!(ui.get_stopwatch_display().as_str(), "00:00.00");
    d.tap(&ui, t("reset", "repor"));
    assert!(!ui.get_stopwatch_running());
    assert_eq!(ui.get_stopwatch_display().as_str(), "00:00.00");
}
