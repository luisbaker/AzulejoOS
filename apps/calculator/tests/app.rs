// SPDX-License-Identifier: MIT
use azulejo::testing::Driver;
use slint::ComponentHandle;

#[test]
fn calculator() {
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
    let dec = if language == "pt" { "," } else { "." };

    let ui = azulejo_calculator::open().unwrap();
    ui.show().unwrap();
    d.wait(300);

    // Arithmetic with decimal point/comma: 0.1 + 0.2 = 0.3 (no floating-point noise).
    d.tap(&ui, "0");
    d.tap(&ui, dec);
    d.tap(&ui, "1");
    d.tap(&ui, "+");
    d.tap(&ui, "0");
    d.tap(&ui, dec);
    d.tap(&ui, "2");
    d.tap(&ui, "=");
    let expected = if language == "pt" { "0,3" } else { "0.3" };
    assert_eq!(ui.get_display().as_str(), expected);
    d.shot(&format!("calculator-{language}-{theme}-1"));

    // Sign toggle, percent, backspace, CE.
    d.tap(&ui, "C");
    d.tap(&ui, "2");
    d.tap(&ui, "0");
    d.tap(&ui, "0");
    d.tap(&ui, "+");
    d.tap(&ui, "1");
    d.tap(&ui, "0");
    d.tap(&ui, "%");
    d.tap(&ui, "=");
    assert_eq!(ui.get_display().as_str(), "220");

    d.tap(&ui, "±");
    assert_eq!(ui.get_display().as_str(), "-220");
    d.tap(&ui, "C");
    d.tap(&ui, "4");
    d.tap(&ui, "5");
    d.tap(&ui, t("backspace", "apagar"));
    assert_eq!(ui.get_display().as_str(), "4");

    // Division by zero shows localized error message instead of inf/NaN.
    d.tap(&ui, "÷");
    d.tap(&ui, "0");
    d.tap(&ui, "=");
    assert!(ui.get_has_error());
    assert_eq!(ui.get_display().as_str(), t("Cannot divide by zero", "Não é possível dividir por zero"));
    d.tap(&ui, "C");
    assert!(!ui.get_has_error());

    // Reopen app and verify history persisted.
    drop(ui);
    let ui = azulejo_calculator::open().unwrap();
    ui.show().unwrap();
    d.wait(300);
    d.tap(&ui, t("history", "histórico"));
    d.wait(300);
    assert!(d.shows(&ui, "220"), "history persists across restart");
    d.shot(&format!("calculator-{language}-{theme}-2"));

    // Tap history entry to reuse its result.
    d.tap(&ui, "220");
    d.wait(300);
    assert_eq!(ui.get_tab(), 0);
    assert_eq!(ui.get_display().as_str(), "220");

    // Clear history and verify empty state + undo + clear again.
    d.tap(&ui, t("history", "histórico"));
    d.wait(300);
    d.tap(&ui, t("clear", "limpar"));
    assert!(d.shows(&ui, t("No calculations yet", "Ainda não há cálculos")));
    d.tap(&ui, t("undo", "anular"));
    assert!(d.shows(&ui, "220"));
    d.tap(&ui, t("clear", "limpar"));
    assert!(d.shows(&ui, t("No calculations yet", "Ainda não há cálculos")));
}
