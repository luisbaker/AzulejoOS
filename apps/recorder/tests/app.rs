// SPDX-License-Identifier: MIT
use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn recorder() {
    std::env::set_var("AZULEJO_RECORDER_SIMULATE", "1");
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
    let ui = azulejo_recorder::open().unwrap();
    ui.show().unwrap();
    d.wait(300);

    // Check empty recordings tab first.
    d.tap(&ui, t("recordings", "gravações"));
    assert!(d.shows(&ui, t("No recordings yet", "Ainda não há gravações")));

    // Return to Record tab and capture a short clip.
    // Its heading has left the screen: a finger swipes back.
    d.swipe((100., 500.), (400., 500.));
    assert_eq!(ui.get_tab(), 0);
    assert!(d.shows(&ui, t("Ready", "Pronto")));
    d.tap(&ui, t("start", "iniciar"));
    assert!(ui.get_recording());
    assert!(d.shows(&ui, t("Recording", "A gravar")));
    d.shot(&format!("recorder-{language}-{theme}-1"));
    d.wait(1100);
    assert_ne!(ui.get_elapsed().as_str(), "00:00");

    // Pause and resume.
    d.tap(&ui, t("pause", "pausar"));
    assert!(ui.get_paused());
    assert!(d.shows(&ui, t("Paused", "Em pausa")));
    d.tap(&ui, t("resume", "retomar"));
    assert!(ui.get_recording());

    // Stop and inspect Recordings tab.
    d.tap(&ui, t("stop", "parar"));
    assert!(!ui.get_recording() && !ui.get_paused());
    d.tap(&ui, t("recordings", "gravações"));
    let first = t("Recording 1", "Gravação 1");
    assert!(d.shows(&ui, first));
    d.shot(&format!("recorder-{language}-{theme}-2"));

    // Toggle play/stop from list action.
    d.tap(&ui, t("play", "reproduzir"));
    assert!(d.shows(&ui, t("stop playback", "parar reprodução")));
    d.tap(&ui, t("stop playback", "parar reprodução"));
    assert!(d.shows(&ui, t("play", "reproduzir")));

    // Open recording, rename it, and save.
    d.tap(&ui, first);
    ui.set_edit_title("Daily standup".into());
    d.tap(&ui, t("save", "guardar"));
    assert!(d.shows(&ui, "Daily standup"));

    // Delete with undo.
    d.tap(&ui, "Daily standup");
    d.tap(&ui, t("delete", "apagar"));
    assert!(d.shows(&ui, t("No recordings yet", "Ainda não há gravações")));
    assert!(d.shows(&ui, t("Recording deleted", "Gravação apagada")));
    d.tap(&ui, t("undo", "anular"));
    assert!(d.shows(&ui, "Daily standup"));

    // Clean up for the next theme/language pass.
    d.tap(&ui, "Daily standup");
    d.tap(&ui, t("delete", "apagar"));
    assert!(d.shows(&ui, t("No recordings yet", "Ainda não há gravações")));
}
