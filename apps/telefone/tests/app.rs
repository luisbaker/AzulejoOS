// SPDX-License-Identifier: MIT
use azulejo::{testing::Driver, Phone};
use slint::ComponentHandle;

#[test]
fn phone() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    for language in ["en", "pt"] { flow(&d, language) }
}

fn flow(d: &Driver, language: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let warning = t("Emergency calls (112, 911) don't work on this phone yet. Use another phone.",
        "As chamadas de emergência (112, 911) ainda não funcionam neste telemóvel. Usa outro telemóvel.");
    let phone = Phone::start(true);
    let ui = azulejo_telefone::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(400);
    assert!(d.shows(&ui, t("Mum (example)", "Mãe (exemplo)")) && d.shows(&ui, t("missed", "não atendida")));
    d.shot(&format!("telefone-{language}-1"));

    d.tap(&ui, t("keypad", "teclado"));
    for k in "112".chars() { d.tap(&ui, &format!("{} {k}", t("key", "tecla"))) }
    d.shot(&format!("telefone-{language}-2"));
    d.tap(&ui, t("call", "ligar"));
    assert!(d.shows(&ui, warning), "112 is refused with a warning");
    assert!(phone.calls().is_empty() && !ui.get_call().on);
    d.shot(&format!("telefone-{language}-3"));
    d.tap(&ui, warning);
    assert!(!d.shows(&ui, warning), "a touch closes the warning");
    for _ in 0..3 { d.tap(&ui, t("delete digit", "apagar número")) }
    for k in "900000001".chars() { d.tap(&ui, &format!("{} {k}", t("key", "tecla"))) }
    assert!(d.shows(&ui, t("Ana (example)", "Ana (exemplo)")), "the typed number is recognised");

    d.swipe((400., 700.), (80., 700.));
    assert_eq!(ui.get_tab(), 2, "a swipe changes the page");
    d.shot(&format!("telefone-{language}-4"));
    d.tap(&ui, t("Mum (example)", "Mãe (exemplo)"));
    assert!(d.shows(&ui, t("ringing", "a chamar")));
    d.wait(1300);
    assert!(ui.get_call().state.starts_with("0:0"), "{}", ui.get_call().state);
    d.tap(&ui, t("mute", "silêncio"));
    assert!(phone.muted());
    d.tap(&ui, t("speaker", "altifalante"));
    assert!(phone.speaker());
    d.shot(&format!("telefone-{language}-5"));
    d.tap(&ui, t("tone keypad", "teclado de tons"));
    assert!(d.shows(&ui, t("tone 5", "tom 5")));
    d.shot(&format!("telefone-{language}-6"));
    d.tap(&ui, t("hang up", "desligar"));
    assert!(!ui.get_call().on && phone.calls().is_empty());

    phone.simulate_ring();
    d.wait(300);
    assert!(d.shows(&ui, t("incoming call", "a receber chamada")));
    d.shot(&format!("telefone-{language}-7"));
    d.tap(&ui, t("answer", "atender"));
    assert!(ui.get_call().state.starts_with("0:0"));
    d.tap(&ui, t("hang up", "desligar"));
    phone.simulate_ring();
    d.wait(300);
    d.tap(&ui, t("decline", "recusar"));
    assert_eq!(phone.log()[0].outcome, "rejected");
    assert_eq!(phone.log().len(), 5);
}
