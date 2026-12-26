// SPDX-License-Identifier: MIT
use std::sync::Arc;

use azulejo::testing::Driver;
use azulejo_browser::html::{FetchError, MockEngine};
use slint::ComponentHandle;

#[test]
fn browser() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());
    for (theme, settings) in [("dark", "{}"), ("light", r#"{"light":true}"#)] {
        for language in ["en", "pt"] {
            d.settings(settings);
            flow(&d, language, theme);
        }
    }
}

fn mock_engine() -> Arc<MockEngine> {
    let mut engine = MockEngine::new();
    engine.add_page(
        "https://azulejo.example",
        r#"<html><head><title>Azulejo Home</title></head><body>
            <h1>Welcome to Azulejo</h1>
            <p>A clean mobile web experience.</p>
            <a href="/about">About page</a>
        </body></html>"#,
    );
    engine.add_page(
        "https://azulejo.example/about",
        r#"<html><head><title>About Azulejo</title></head><body>
            <h1>About</h1>
            <p>Built in Rust and Slint.</p>
        </body></html>"#,
    );
    engine.add_page(
        "https://private.example",
        r#"<html><head><title>Private Page</title></head><body>
            <h1>Secret</h1>
            <p>Never saved in history.</p>
        </body></html>"#,
    );
    engine.add_error(
        "https://badcert.example",
        FetchError::Certificate("untrusted root".into()),
    );
    Arc::new(engine)
}

fn flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };
    let ui = azulejo_browser::open_with_engine(mock_engine()).unwrap();
    ui.show().unwrap();
    d.wait(300);

    // Start page renders with bottom address bar in the lower half of the screen.
    assert!(ui.get_is_start_page());
    let (_, addr_y) = d.place(&ui, t("Address or search", "Endereço ou procura"));
    assert!(addr_y > 850., "bottom address bar must sit near the thumb: y={addr_y}");
    d.shot(&format!("browser-{language}-{theme}-1-start"));

    // Navigate via address bar and click a relative link.
    ui.invoke_navigate("azulejo.example".into());
    d.until("page loaded", || !ui.get_loading() && ui.get_page_title() == "Azulejo Home");
    assert!(ui.get_is_secure());
    assert!(d.shows(&ui, "About page"));
    d.shot(&format!("browser-{language}-{theme}-2-page"));

    d.tap(&ui, "About page");
    d.until("linked page loaded", || !ui.get_loading() && ui.get_page_title() == "About Azulejo");
    assert!(ui.get_can_go_back());

    // Back navigates within tab history first.
    d.back();
    d.until("went back", || !ui.get_loading() && ui.get_page_title() == "Azulejo Home");
    assert!(ui.get_can_go_forward());

    // Add to favourites and toggle Reader mode from the overflow menu.
    d.tap(&ui, t("More", "Mais"));
    d.tap(&ui, t("Add to favourites", "Adicionar aos favoritos"));
    assert!(ui.get_is_bookmarked());

    d.tap(&ui, t("More", "Mais"));
    d.tap(&ui, t("Reader mode", "Modo de leitura"));
    assert!(ui.get_reader_mode());

    // Open Tabs switcher and create a Private tab.
    d.tap(&ui, t("Tabs", "Separadores"));
    d.shot(&format!("browser-{language}-{theme}-3-tabs"));
    d.tap(&ui, t("private", "privado"));
    assert!(ui.get_is_private());
    assert_eq!(ui.get_tab_count(), 2);

    // Visit a page in the private tab: must never appear in persistent history.
    ui.invoke_navigate("private.example".into());
    d.until("private page loaded", || !ui.get_loading() && ui.get_page_title() == "Private Page");

    // Certificate error renders cleanly without crashing.
    ui.invoke_navigate("badcert.example".into());
    d.until("cert error shown", || !ui.get_loading() && !ui.get_page_error().is_empty());
    assert!(d.shows(&ui, t("Can't open this page", "Não é possível abrir esta página")));

    // Open Hub and verify favourites and history (no private URL in history!).
    d.tap(&ui, t("More", "Mais"));
    d.tap(&ui, t("Hub", "Centro"));
    d.shot(&format!("browser-{language}-{theme}-4-hub"));
    assert!(d.shows(&ui, "Azulejo Home"));
    d.tap(&ui, t("Remove", "Remover"));
    assert!(d.shows(&ui, t("No favourites yet", "Ainda não há favoritos")));

    // The third heading can be past the edge of the screen: a finger swipes there.
    for _ in 0..2 { d.swipe((400., 500.), (100., 500.)) }
    assert!(d.shows(&ui, t("history", "histórico")));
    assert!(!d.shows(&ui, "Private Page"), "private tab must never enter history");

    // Clear browsing data via confirmation dialog.
    d.tap(&ui, t("clear history", "limpar histórico"));
    assert!(d.shows(&ui, t("Clear browsing data?", "Limpar dados de navegação?")));
    d.tap(&ui, t("clear", "limpar"));
    assert!(d.shows(&ui, t("No history yet", "Ainda não há histórico")));
}
