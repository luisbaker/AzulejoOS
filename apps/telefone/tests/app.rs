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
    d.settings("{}");
    for language in ["en", "pt"] {
        modem_states(&d, home.path(), language);
    }
}

fn modem_states(d: &Driver, home: &std::path::Path, language: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let run = home.join(format!("modem-{language}"));
    let data = home.join(format!("data-{language}"));
    std::fs::create_dir_all(&run).unwrap();
    let state = run.join("state.json");

    // 1. Service not running.
    let phone = Phone::connect(run.clone(), data);
    let ui = azulejo_telefone::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(100);
    assert_eq!(ui.get_notice().as_str(), t("The modem service isn't running.", "O serviço do modem não está a correr."));
    assert!(!ui.get_sim_pin());

    // 2. SIM wants its PIN -> shows the button to open the SIM PIN screen.
    std::fs::write(&state, r#"{"modem":{"present":true,"stage":"running","radio":"on","sim":{"state":"pin","pin_tries":3},"registration":"not-registered"}}"#).unwrap();
    for _ in 0..40 {
        d.wait(50);
        if ui.get_sim_pin() { break }
    }
    assert!(ui.get_sim_pin() && d.shows(&ui, t("enter SIM PIN", "escrever PIN do SIM")));
    assert_eq!(ui.get_notice().as_str(), t("This SIM wants its PIN before it can join a network.", "Este SIM pede o PIN antes de se ligar à rede."));

    // 3. Connected on 4G with a data-only SIM (no calls).
    std::fs::write(&state, r#"{"modem":{"present":true,"stage":"running","radio":"on","sim":{"state":"ready"},"registration":"home","network":"4G","tech":"LTE","operator_name":"Bouygues","voice":false,"calls_by":"none","sms":false}}"#).unwrap();
    for _ in 0..40 {
        d.wait(50);
        if !ui.get_sim_pin() && ui.get_carrier().contains("Bouygues") { break }
    }
    assert!(!ui.get_sim_pin());
    assert_eq!(ui.get_notice().as_str(), t(
        "Connected to the network, but this SIM has no calls (data only or no voice service).",
        "Ligado à rede, mas este SIM não tem chamadas (só dados ou sem serviço de voz).",
    ));

    // 4. Aeroplane mode.
    std::fs::write(&state, r#"{"modem":{"present":true,"stage":"running","radio":"off","sim":{"state":"ready"},"registration":"not-registered"}}"#).unwrap();
    for _ in 0..40 {
        d.wait(50);
        if ui.get_notice().as_str() == t("Aeroplane mode is on. Turn it off to make calls.", "O modo de avião está ligado. Desliga-o para fazer chamadas.") { break }
    }
    assert_eq!(ui.get_notice().as_str(), t("Aeroplane mode is on. Turn it off to make calls.", "O modo de avião está ligado. Desliga-o para fazer chamadas."));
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
