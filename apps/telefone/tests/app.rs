// SPDX-License-Identifier: MIT
use azulejo::{testing::Driver, Phone};
use slint::ComponentHandle;

#[test]
fn phone() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    // The last one is text at twice the size: nothing may be out of reach.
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
    let warning = t("Emergency calls (112, 911) don't work on this phone yet. Use another phone.",
        "As chamadas de emergência (112, 911) ainda não funcionam neste telemóvel. Usa outro telemóvel.");
    let phone = Phone::start(true);
    let ui = azulejo_telefone::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(400);
    assert!(d.shows(&ui, t("Mum (example)", "Mãe (exemplo)")) && d.shows(&ui, t("missed", "não atendida")));
    d.shot(&format!("telefone-{language}-{theme}-1"));

    d.tap(&ui, t("keypad", "teclado"));
    for k in "112".chars() { d.tap(&ui, &format!("{} {k}", t("key", "tecla"))) }
    d.shot(&format!("telefone-{language}-{theme}-2"));
    d.tap(&ui, t("call", "ligar"));
    assert!(d.shows(&ui, warning), "112 is refused with a warning");
    assert!(phone.calls().is_empty() && !ui.get_call().on);
    d.shot(&format!("telefone-{language}-{theme}-3"));
    let message = || d.all(&ui, warning).into_iter().map(|e| e.absolute_position().y).find(|y| *y > 500.);
    assert!(message().is_some(), "said as a message too");
    d.touch(240., message().unwrap() + 20.);
    assert!(message().is_none() && d.shows(&ui, warning), "a touch closes the message; the number still warns");
    for _ in 0..3 { d.tap(&ui, t("delete digit", "apagar número")) }
    for k in "900000001".chars() { d.tap(&ui, &format!("{} {k}", t("key", "tecla"))) }
    assert!(d.shows(&ui, t("Ana (example)", "Ana (exemplo)")), "the typed number is recognised");

    let (from, middle, people) = ((400., 700.), (200., 700.), t("Rui (example)", "Rui (exemplo)"));
    d.press(from.0, from.1);
    d.drag(from, middle);
    let x = d.place(&ui, people).0;
    assert!((338. ..388.).contains(&x), "the next page follows the finger: {x}");
    if theme == "dark" { d.shot(&format!("motion-6-pivot-{language}")) }
    d.drag(middle, (380., 700.));
    d.release(380., 700.);
    d.wait(400);
    assert!(ui.get_tab() == 1 && !d.shows(&ui, people), "a small move goes back");
    d.swipe(from, (80., 700.));
    assert_eq!(ui.get_tab(), 2, "a swipe changes the page");
    d.shot(&format!("telefone-{language}-{theme}-4"));
    d.tap(&ui, t("Mum (example)", "Mãe (exemplo)"));
    assert!(phone.calls().is_empty(), "touching a contact doesn't call");
    assert!(d.shows(&ui, t("Call", "Ligar")) && d.shows(&ui, t("missed", "não atendida")), "it opens the person's page");
    d.shot(&format!("telefone-{language}-{theme}-8"));
    d.back();
    assert_eq!(ui.get_tab(), 2, "Back returns to the same part");
    // Looked at soon: the example network answers after a second of real time.
    d.tap_only(&ui, t("call Mum (example)", "ligar a Mãe (exemplo)"));
    d.wait(40);
    assert!(d.shows(&ui, t("ringing", "a chamar")));
    d.wait(1300);
    assert!(ui.get_call().state.starts_with("0:0"), "{}", ui.get_call().state);
    d.tap(&ui, t("mute", "silêncio"));
    assert!(phone.muted());
    d.tap(&ui, t("speaker", "altifalante"));
    assert!(phone.speaker());
    d.shot(&format!("telefone-{language}-{theme}-5"));
    d.tap(&ui, t("tone keypad", "teclado de tons"));
    assert!(d.shows(&ui, t("tone 5", "tom 5")));
    d.shot(&format!("telefone-{language}-{theme}-6"));
    d.back();
    assert!(ui.get_call().on && !d.shows(&ui, t("hang up", "desligar")), "Back leaves the screen, not the call");
    d.shot(&format!("telefone-{language}-{theme}-9"));
    d.tap(&ui, t("Return to the call", "Voltar à chamada"));
    d.tap(&ui, t("hang up", "desligar"));
    assert!(!ui.get_call().on && phone.calls().is_empty());

    phone.simulate_ring();
    d.wait(300);
    assert!(d.shows(&ui, t("incoming call", "a receber chamada")));
    d.shot(&format!("telefone-{language}-{theme}-7"));
    d.back();
    assert!(d.shows(&ui, t("answer", "atender")) && !phone.calls().is_empty(), "Back doesn't refuse a call");
    d.tap(&ui, t("answer", "atender"));
    assert!(ui.get_call().state.starts_with("0:0"));
    d.tap(&ui, t("hang up", "desligar"));
    phone.simulate_ring();
    d.wait(300);
    d.tap(&ui, t("decline", "recusar"));
    assert_eq!(phone.log()[0].outcome, "rejected");
    assert_eq!(phone.log().len(), 5);
}
