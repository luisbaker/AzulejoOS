// SPDX-License-Identifier: MIT
//! AzulejoOS web browser: bottom address bar, tabs, private mode, Hub, and
//! pluggable `WebEngine`.

pub mod html;
pub mod model;

use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc, sync::Arc, thread};

use azulejo::{phone::now_ms, tr, Tile};
use slint::ComponentHandle;

use crate::{
    html::{CurlEngine, FetchError, FetchResult, PageBlock, WebEngine},
    model::{display_host, is_secure_url, normalize_input, BrowserState},
};

slint::include_modules!();

type Finish = Box<dyn FnOnce(MainWindow, Result<FetchResult, FetchError>)>;

thread_local! {
    /// What to do with each page on its way. It holds the interface's own
    /// state, which can't go to the thread that fetches: only its number does.
    static WAITING: RefCell<HashMap<u64, Finish>> = RefCell::default();
    static LAST: Cell<u64> = const { Cell::new(0) };
}

/// Opens the browser with the default HTTPS `CurlEngine`.
pub fn open() -> Result<MainWindow, slint::PlatformError> {
    open_with_engine(Arc::new(CurlEngine))
}

/// Opens the browser with a custom `WebEngine` (used by offline tests and
/// future engine backends).
pub fn open_with_engine(engine: Arc<dyn WebEngine>) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let state = Rc::new(RefCell::new(BrowserState::open_default()));
    let tile = Rc::new(Tile::new("azulejo.browser"));

    // Open a URL passed on the command line (e.g. from another app).
    let initial_url = azulejo::asked();
    sync_ui(&ui, &state.borrow());

    let load_url: Rc<dyn Fn(u64, String, bool)> = {
        let (weak, state, engine, tile) = (ui.as_weak(), state.clone(), engine.clone(), tile.clone());
        Rc::new(move |tab_id: u64, url: String, push_history: bool| {
            let Some(ui) = weak.upgrade() else { return };
            if url == "about:start" || url.is_empty() {
                let mut st = state.borrow_mut();
                if let Some(tab) = st.tab_by_id_mut(tab_id) {
                    tab.request_id += 1;
                    tab.url.clear();
                    tab.title.clear();
                    tab.blocks.clear();
                    tab.error = None;
                    tab.loading = false;
                }
                sync_ui(&ui, &st);
                return;
            }

            let req_id = {
                let mut st = state.borrow_mut();
                let Some(tab) = st.tab_by_id_mut(tab_id) else { return };
                tab.request_id += 1;
                let req = tab.request_id;
                if push_history {
                    tab.push_url(url.clone());
                } else {
                    tab.url = url.clone();
                }
                tab.loading = true;
                tab.error = None;
                req
            };
            sync_ui(&ui, &state.borrow());

            let (state_bg, tile_bg) = (state.clone(), tile.clone());
            let finish: Finish = Box::new(move |ui, outcome| {
                let mut st = state_bg.borrow_mut();
                let still_current = st
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .is_some_and(|t| t.request_id == req_id);
                if !still_current {
                    return;
                }
                match outcome {
                    Ok(res) => {
                        let parsed = html::parse_html(&res.body, &res.final_url);
                        let title = if parsed.title.is_empty() {
                            display_host(&res.final_url)
                        } else {
                            parsed.title
                        };
                        let final_url = res.final_url;
                        let is_private = if let Some(tab) = st.tab_by_id_mut(tab_id) {
                            tab.url = final_url.clone();
                            tab.title = title.clone();
                            tab.blocks = parsed.blocks;
                            tab.error = None;
                            tab.loading = false;
                            tab.private
                        } else {
                            true
                        };
                        if !is_private {
                            st.record_visit(tab_id, &final_url, &title, now_ms());
                            tile_bg.update(0, &title, &display_host(&final_url));
                        }
                    }
                    Err(err) => {
                        let msg = format_error(&err);
                        if let Some(tab) = st.tab_by_id_mut(tab_id) {
                            tab.loading = false;
                            tab.error = Some(msg);
                            tab.blocks.clear();
                        }
                    }
                }
                sync_ui(&ui, &st);
            });
            let number = LAST.get() + 1;
            LAST.set(number);
            WAITING.with_borrow_mut(|w| w.insert(number, finish));
            let (weak_bg, engine_bg) = (weak.clone(), engine.clone());
            thread::spawn(move || {
                let outcome = engine_bg.fetch(&url);
                let _ = weak_bg.upgrade_in_event_loop(move |ui| {
                    let finish = WAITING.with_borrow_mut(|w| w.remove(&number));
                    if let Some(finish) = finish { finish(ui, outcome) }
                });
            });
        })
    };

    ui.on_navigate({
        let (state, load_url) = (state.clone(), load_url.clone());
        move |raw| {
            let Some(url) = normalize_input(&raw) else { return };
            let tab_id = state.borrow().active().id;
            load_url(tab_id, url, true);
        }
    });

    ui.on_reload_or_stop({
        let (weak, state, load_url) = (ui.as_weak(), state.clone(), load_url.clone());
        move || {
            let (tab_id, loading, url) = {
                let mut st = state.borrow_mut();
                let tab = st.active_mut();
                if tab.loading {
                    tab.request_id += 1;
                    tab.loading = false;
                    (tab.id, true, String::new())
                } else {
                    (tab.id, false, tab.url.clone())
                }
            };
            if loading {
                if let Some(ui) = weak.upgrade() {
                    sync_ui(&ui, &state.borrow());
                }
            } else if !url.is_empty() {
                load_url(tab_id, url, false);
            }
        }
    });

    ui.on_retry({
        let (state, load_url) = (state.clone(), load_url.clone());
        move || {
            let (tab_id, url) = {
                let st = state.borrow();
                let tab = st.active();
                (tab.id, tab.url.clone())
            };
            if !url.is_empty() {
                load_url(tab_id, url, false);
            }
        }
    });

    ui.on_go_back_page({
        let (state, load_url) = (state.clone(), load_url.clone());
        move || {
            let next = {
                let mut st = state.borrow_mut();
                let tab = st.active_mut();
                tab.go_back().map(|u| (tab.id, u))
            };
            if let Some((tab_id, url)) = next {
                load_url(tab_id, url, false);
            }
        }
    });

    ui.on_go_forward_page({
        let (state, load_url) = (state.clone(), load_url.clone());
        move || {
            let next = {
                let mut st = state.borrow_mut();
                let tab = st.active_mut();
                tab.go_forward().map(|u| (tab.id, u))
            };
            if let Some((tab_id, url)) = next {
                load_url(tab_id, url, false);
            }
        }
    });

    ui.on_new_tab({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |private| {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut st = state.borrow_mut();
                st.new_tab(private);
                sync_ui(&ui, &st);
            }
            ui.set_find_open(false);
            ui.set_find_query("".into());
            ui.global::<App>().set_page(0);
        }
    });

    ui.on_switch_tab({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut st = state.borrow_mut();
                if let Ok(tab_id) = u64::try_from(id) {
                    st.switch_tab(tab_id);
                }
                sync_ui(&ui, &st);
            }
            ui.set_find_open(false);
            ui.set_find_query("".into());
            ui.global::<App>().set_page(0);
        }
    });

    ui.on_close_tab({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            if let Ok(tab_id) = u64::try_from(id) {
                st.close_tab(tab_id);
            }
            sync_ui(&ui, &st);
        }
    });

    ui.on_toggle_bookmark({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let (url, title) = (st.active().url.clone(), st.active().title.clone());
            if url.is_empty() {
                return;
            }
            if st.is_bookmarked(&url) {
                st.remove_bookmark(&url);
                ui.global::<App>().invoke_say(tr("Removed from favourites").into());
            } else {
                st.add_bookmark(&url, &title, now_ms());
                ui.global::<App>().invoke_say(tr("Added to favourites").into());
            }
            sync_ui(&ui, &st);
        }
    });

    ui.on_toggle_reading({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let (url, title) = (st.active().url.clone(), st.active().title.clone());
            if url.is_empty() {
                return;
            }
            if st.is_in_reading_list(&url) {
                st.remove_reading_item(&url);
                ui.global::<App>().invoke_say(tr("Removed from reading list").into());
            } else {
                st.add_reading_item(&url, &title, now_ms());
                ui.global::<App>().invoke_say(tr("Added to reading list").into());
            }
            sync_ui(&ui, &st);
        }
    });

    ui.on_remove_bookmark({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |url| {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            st.remove_bookmark(&url);
            sync_ui(&ui, &st);
        }
    });

    ui.on_remove_reading({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |url| {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            st.remove_reading_item(&url);
            sync_ui(&ui, &st);
        }
    });

    ui.on_toggle_reader({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let tab = st.active_mut();
            tab.reader_mode = !tab.reader_mode;
            sync_ui(&ui, &st);
        }
    });

    ui.on_update_find({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            sync_ui(&ui, &state.borrow());
        }
    });

    ui.global::<App>().on_agreed({
        let (weak, state, tile) = (ui.as_weak(), state.clone(), tile.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            st.clear_browsing_data();
            tile.clear();
            sync_ui(&ui, &st);
            ui.global::<App>().invoke_say(tr("Browsing data cleared").into());
        }
    });

    if let Some(raw) = initial_url {
        if let Some(url) = normalize_input(&raw) {
            let tab_id = state.borrow().active().id;
            load_url(tab_id, url, true);
        }
    }

    Ok(ui)
}

fn format_error(err: &FetchError) -> String {
    match err {
        FetchError::Offline(_) => {
            tr("You appear to be offline or the site couldn't be reached. Check your connection and try again.")
        }
        FetchError::Certificate(_) => {
            tr("This site's security certificate isn't trusted. The connection was blocked to keep you safe.")
        }
        FetchError::TooLarge => {
            tr("This page is too large to open.")
        }
        FetchError::HttpStatus(code, _) => {
            tr("The site returned an error ({}).").replace("{}", &code.to_string())
        }
        FetchError::Network(_) => {
            tr("A network error prevented this page from loading. Try again.")
        }
    }
}

fn sync_ui(ui: &MainWindow, st: &BrowserState) {
    let tab = st.active();
    let find_q = ui.get_find_query().trim().to_lowercase();

    ui.set_address(tab.url.as_str().into());
    ui.set_page_title(tab.title.as_str().into());
    ui.set_page_host(display_host(&tab.url).into());
    ui.set_page_error(tab.error.as_deref().unwrap_or("").into());
    ui.set_is_start_page(tab.is_start_page());
    ui.set_is_secure(is_secure_url(&tab.url));
    ui.set_is_private(tab.private);
    ui.set_loading(tab.loading);
    ui.set_reader_mode(tab.reader_mode);
    ui.set_can_go_back(tab.can_go_back());
    ui.set_can_go_forward(tab.can_go_forward());
    ui.set_is_bookmarked(st.is_bookmarked(&tab.url));
    ui.set_is_in_reading(st.is_in_reading_list(&tab.url));
    ui.set_tab_count(st.tabs.len() as i32);
    ui.set_find_matches(tab.count_matches(&find_q) as i32);

    ui.set_blocks(azulejo::list(tab.blocks.iter().map(|b| {
        let matched = !find_q.is_empty() && b.text().to_lowercase().contains(&find_q);
        match b {
            PageBlock::Heading { level, text } => ContentBlock {
                kind: (*level).clamp(1, 3) as i32,
                text: text.as_str().into(),
                href: "".into(),
                matched,
            },
            PageBlock::Paragraph { text } => ContentBlock {
                kind: 4,
                text: text.as_str().into(),
                href: "".into(),
                matched,
            },
            PageBlock::ListItem { text } => ContentBlock {
                kind: 5,
                text: text.as_str().into(),
                href: "".into(),
                matched,
            },
            PageBlock::Link { text, href } => ContentBlock {
                kind: 6,
                text: text.as_str().into(),
                href: href.as_str().into(),
                matched,
            },
        }
    })));

    let active_id = tab.id;
    let new_tab_label = tr("New tab");
    let private_tab_label = tr("Private tab");
    ui.set_tabs(azulejo::list(st.tabs.iter().map(|t| {
        let title = if !t.title.is_empty() {
            t.title.clone()
        } else if !t.url.is_empty() {
            display_host(&t.url)
        } else if t.private {
            private_tab_label.clone()
        } else {
            new_tab_label.clone()
        };
        let host = if t.url.is_empty() {
            String::new()
        } else {
            display_host(&t.url)
        };
        TabItem {
            id: t.id as i32,
            title: title.into(),
            host: host.into(),
            private_mode: t.private,
            active: t.id == active_id,
        }
    })));

    ui.set_bookmarks(azulejo::list(st.bookmarks.iter().map(|b| SavedItem {
        title: b.title.as_str().into(),
        url: b.url.as_str().into(),
        detail: azulejo::when(b.added_at).into(),
    })));

    ui.set_reading_list(azulejo::list(st.reading_list.iter().map(|r| SavedItem {
        title: r.title.as_str().into(),
        url: r.url.as_str().into(),
        detail: azulejo::when(r.saved_at).into(),
    })));

    ui.set_history(azulejo::list(st.history.iter().map(|h| SavedItem {
        title: h.title.as_str().into(),
        url: h.url.as_str().into(),
        detail: azulejo::when(h.visited_at).into(),
    })));
}
