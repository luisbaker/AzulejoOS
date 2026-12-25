// SPDX-License-Identifier: MIT
use azulejo_mensagens::App;
use slint::ComponentHandle;
use azulejo::{testing::Driver, Phone};

#[test]
fn messages() {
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
    let ui = azulejo_mensagens::open(phone.clone()).unwrap();
    ui.show().unwrap();
    d.wait(400);
    assert!(d.shows(&ui, t("Ana (example)", "Ana (exemplo)")) && d.shows(&ui, t("Rui (example)", "Rui (exemplo)")));
    d.shot(&format!("mensagens-{language}-1"));

    d.tap(&ui, t("Ana (example)", "Ana (exemplo)"));
    assert_eq!(phone.conversations()[0].unread, 0, "opening it marks it read");
    d.tap(&ui, t("write a message", "escreve uma mensagem"));
    d.keys("Tem sim!");
    let at = azulejo::when(phone.thread(1)[1].at);
    let stamps: Vec<_> = d.all(&ui, &at).iter().map(|e| (e.absolute_position(), e.size())).collect();
    assert!(!stamps.is_empty() && stamps.iter().all(|(p, _)| p.y < 300.), "each message says when: {at:?} {stamps:?}");
    d.shot(&format!("mensagens-{language}-2"));
    d.tap(&ui, t("send reply", "enviar resposta"));
    assert_eq!(phone.thread(1).last().unwrap().body, "Tem sim!");
    assert!(d.shows(&ui, "Tem sim!") && ui.get_draft().is_empty());
    d.back();
    assert_eq!(ui.global::<App>().get_page(), 0, "Back works from a text box");

    d.tap(&ui, t("new", "nova"));
    d.tap(&ui, t("number or name", "número ou nome"));
    d.keys("112");
    d.tap(&ui, t("message", "mensagem"));
    d.keys("Olá");
    d.tap(&ui, t("send", "enviar"));
    assert!(d.shows(&ui, warning) && phone.conversations().len() == 2);
    d.tap(&ui, warning);
    assert!(d.shows(&ui, t("Start", "Início")));
    d.tap(&ui, t("Back", "Voltar"));
    assert_eq!(ui.global::<App>().get_page(), 0, "so does the bar's own Back");

    d.tap(&ui, t("new", "nova"));
    d.tap(&ui, t("number or name", "número ou nome"));
    d.keys(t("mum", "mãe"));
    d.shot(&format!("mensagens-{language}-3"));
    d.tap(&ui, t("Mum (example)", "Mãe (exemplo)"));
    d.tap(&ui, t("send", "enviar"));
    assert!(d.shows(&ui, t("The message is empty", "A mensagem está vazia")));
    d.tap(&ui, t("message", "mensagem"));
    d.keys("Olá");
    d.tap(&ui, t("send", "enviar"));
    assert_eq!(ui.global::<App>().get_page(), 0);
    assert_eq!(phone.conversations()[0].name, t("Mum (example)", "Mãe (exemplo)"));
}
