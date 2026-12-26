// SPDX-License-Identifier: MIT
use azulejo_mensagens::App;
use slint::ComponentHandle;
use azulejo::{testing::Driver, Phone};

#[test]
fn messages() {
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
    let run = home.join(format!("modem-sms-{language}"));
    let data = home.join(format!("data-sms-{language}"));
    std::fs::create_dir_all(&run).unwrap();
    let state = run.join("state.json");

    // 1. SIM wants its PIN -> shows the button to open the SIM PIN screen.
    std::fs::write(&state, r#"{"modem":{"present":true,"stage":"running","radio":"on","sim":{"state":"pin","pin_tries":3},"registration":"not-registered"}}"#).unwrap();
    let phone = Phone::connect(run.clone(), data);
    let ui = azulejo_mensagens::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(100);
    assert!(ui.get_sim_pin() && d.shows(&ui, t("enter SIM PIN", "escrever PIN do SIM")));
    assert_eq!(ui.get_notice().as_str(), t("This SIM wants its PIN before it can join a network.", "Este SIM pede o PIN antes de se ligar à rede."));

    // 2. Data-only / no SMS SIM.
    std::fs::write(&state, r#"{"modem":{"present":true,"stage":"running","radio":"on","sim":{"state":"ready"},"registration":"home","network":"4G","tech":"LTE","voice":false,"sms":false}}"#).unwrap();
    for _ in 0..40 {
        d.wait(50);
        if !ui.get_sim_pin() { break }
    }
    assert_eq!(ui.get_notice().as_str(), t(
        "Connected to the network, but this SIM can't send or receive messages.",
        "Ligado à rede, mas este SIM não envia nem recebe mensagens.",
    ));
}

fn flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let warning = t("Emergency calls (112, 911) don't work on this phone yet. Use another phone.",
        "As chamadas de emergência (112, 911) ainda não funcionam neste telemóvel. Usa outro telemóvel.");
    let phone = Phone::start(true);
    let ui = azulejo_mensagens::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(400);
    assert!(d.shows(&ui, t("Ana (example)", "Ana (exemplo)")) && d.shows(&ui, t("Rui (example)", "Rui (exemplo)")));
    d.shot(&format!("mensagens-{language}-{theme}-1"));

    d.tap(&ui, t("Ana (example)", "Ana (exemplo)"));
    assert_eq!(phone.conversations()[0].unread, 0, "opening it marks it read");
    d.tap(&ui, t("write a message", "escreve uma mensagem"));
    d.keys("Tem sim!");
    let at = azulejo::when(phone.thread(1)[1].at);
    let stamps: Vec<_> = d.all(&ui, &at).iter().map(|e| (e.absolute_position(), e.size())).collect();
    assert!(!stamps.is_empty() && stamps.iter().all(|(p, _)| p.y < if theme == "large" { 450. } else { 300. }), "each message says when: {at:?} {stamps:?}");
    d.shot(&format!("mensagens-{language}-{theme}-2"));
    d.tap(&ui, t("send reply", "enviar resposta"));
    assert_eq!(phone.thread(1).last().unwrap().body, "Tem sim!");
    assert!(d.shows(&ui, "Tem sim!") && ui.get_draft().is_empty());
    d.back();
    assert_eq!(ui.global::<App>().get_page(), 0, "Back works from a text box");

    let (to, message) = (t("To", "Para"), t("Message", "Mensagem"));
    let empty = t("The message is empty", "A mensagem está vazia");
    d.tap(&ui, t("new", "nova"));
    d.tap(&ui, to);
    d.keys("112");
    d.tap(&ui, t("send", "enviar"));
    assert!(d.shows(&ui, empty), "the error is beside the field");
    d.shot(&format!("mensagens-{language}-{theme}-3"));
    d.tap(&ui, message);
    d.keys("Olá");
    assert!(!d.shows(&ui, empty));
    d.tap(&ui, t("send", "enviar"));
    assert!(d.shows(&ui, warning) && phone.conversations().len() == 2);
    d.tap(&ui, warning);
    assert!(d.shows(&ui, t("Start", "Início")) && d.shows(&ui, t("Search", "Procurar")));
    d.tap(&ui, t("Back", "Voltar"));
    assert_eq!(ui.global::<App>().get_page(), 0, "so does the bar's own Back");
    drop(ui);

    let ui = azulejo_mensagens::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(300);
    d.tap(&ui, t("new", "nova"));
    assert_eq!((ui.get_to().as_str(), ui.get_text().as_str()), ("112", "Olá"), "what was written is kept");
    d.tap(&ui, to);
    d.tap(&ui, t("Clear", "Limpar"));
    d.keys(t("mum", "mãe"));
    d.shot(&format!("mensagens-{language}-{theme}-4"));
    d.tap(&ui, t("Mum (example)", "Mãe (exemplo)"));
    d.tap(&ui, t("send", "enviar"));
    assert_eq!(ui.global::<App>().get_page(), 0);
    assert_eq!(phone.conversations()[0].name, t("Mum (example)", "Mãe (exemplo)"));
    d.tap(&ui, t("new", "nova"));
    assert!(ui.get_to().is_empty() && ui.get_text().is_empty(), "a sent message leaves no draft");
}
