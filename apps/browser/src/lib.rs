// SPDX-License-Identifier: MIT
//! AzulejoOS web browser: bottom address bar, tabs, private mode, Hub, and
//! pluggable `WebEngine`.

pub mod html;
pub mod model;
pub mod web;

use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc, sync::Arc, thread};

use azulejo::{phone::now_ms, tr, Tile};
use slint::ComponentHandle;

use crate::{
    html::{CurlEngine, FetchError, FetchResult, PageBlock, WebEngine},
    model::{display_host, is_secure_url, normalize_input, BrowserState},
    web::{Heard, Web},
};
use azulejo_web::{Ask, Finger, Key, Tell, Why};

slint::include_modules!();

type Hears = Box<dyn Fn(&MainWindow, Heard)>;
type Finish = Box<dyn FnOnce(MainWindow, Result<FetchResult, FetchError>)>;

thread_local! {
    /// What to do with each page on its way. It holds the interface's own
    /// state, which can't go to the thread that fetches: only its number does.
    static WAITING: RefCell<HashMap<u64, Finish>> = RefCell::default();
    static LAST: Cell<u64> = const { Cell::new(0) };
    /// What to do with what the web engine says, for the same reason.
    static HEARD: RefCell<Option<Hears>> = RefCell::default();
}

/// Opens the browser: with the system's web engine, or reading pages as text
/// where there is none.
pub fn open() -> Result<MainWindow, slint::PlatformError> {
    open_with(Arc::new(CurlEngine), true)
}

/// Opens the browser with a custom `WebEngine` (used by offline tests and
/// future engine backends).
pub fn open_with_engine(engine: Arc<dyn WebEngine>) -> Result<MainWindow, slint::PlatformError> {
    open_with(engine, false)
}

fn open_with(engine: Arc<dyn WebEngine>, full: bool) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let state = Rc::new(RefCell::new(BrowserState::open_default()));
    let tile = Rc::new(Tile::new("azulejo.browser"));

    // Open a URL passed on the command line (e.g. from another app).
    let initial_url = azulejo::asked();
    sync_ui(&ui, &state.borrow());

    let web = if full {
        let weak = ui.as_weak();
        Web::start(move |heard| { let _ = weak.upgrade_in_event_loop(move |ui| HEARD.with_borrow(|h| if let Some(h) = h { h(&ui, heard) })); })
    } else { None };
    ui.set_web_live(web.is_some());
    let window_visible = Rc::new(Cell::new(true));

    let load_url: Rc<dyn Fn(u64, String, bool)> = {
        let (weak, state, engine, tile, web, window_visible) = (ui.as_weak(), state.clone(), engine.clone(), tile.clone(), web.clone(), window_visible.clone());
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
                sync_web(&ui, &st, web.as_deref(), window_visible.get(), false);
                return;
            }
            if let Some(w) = &web {
                let mut st = state.borrow_mut();
                let Some(tab) = st.tab_by_id_mut(tab_id) else { return };
                if !tab.reader_mode {
                    tab.live = true;
                    tab.url = url.clone();
                    tab.loading = true;
                    tab.error = None;
                    w.ask(Ask::Open { tab: tab_id, url, private: tab.private });
                    sync_ui(&ui, &st);
                    sync_web(&ui, &st, Some(w), window_visible.get(), false);
                    return;
                }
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

    if let Some(web) = &web { join(&ui, web, &state, &tile, &load_url, &window_visible) }

    ui.on_navigate({
        let (state, load_url) = (state.clone(), load_url.clone());
        move |raw| {
            let Some(url) = normalize_input(&raw) else { return };
            // a page asked for is the whole page again
            state.borrow_mut().active_mut().reader_mode &= !full;
            let tab_id = state.borrow().active().id;
            load_url(tab_id, url, true);
        }
    });

    ui.on_reload_or_stop({
        let (weak, state, load_url, web) = (ui.as_weak(), state.clone(), load_url.clone(), web.clone());
        move || {
            if let Some(w) = &web {
                let st = state.borrow();
                let t = st.active();
                if t.live && !t.reader_mode && t.error.is_none() {
                    return w.ask(if t.loading { Ask::Stop { tab: t.id } } else { Ask::Reload { tab: t.id } });
                }
            }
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
        let (weak, state, load_url, web, window_visible) = (ui.as_weak(), state.clone(), load_url.clone(), web.clone(), window_visible.clone());
        move || {
            if let (Some(w), Some(ui)) = (&web, weak.upgrade()) {
                let mut st = state.borrow_mut();
                let t = st.active_mut();
                if t.live {
                    (t.reader_mode, t.error) = (false, None);
                    w.ask(Ask::Back { tab: t.id });
                    sync_ui(&ui, &st);
                    sync_web(&ui, &st, Some(w), window_visible.get(), false);
                    return;
                }
            }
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
        let (weak, state, load_url, web, window_visible) = (ui.as_weak(), state.clone(), load_url.clone(), web.clone(), window_visible.clone());
        move || {
            if let (Some(w), Some(ui)) = (&web, weak.upgrade()) {
                let mut st = state.borrow_mut();
                let t = st.active_mut();
                if t.live {
                    (t.reader_mode, t.error) = (false, None);
                    w.ask(Ask::Forward { tab: t.id });
                    sync_ui(&ui, &st);
                    sync_web(&ui, &st, Some(w), window_visible.get(), false);
                    return;
                }
            }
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
        let (weak, state, web, window_visible) = (ui.as_weak(), state.clone(), web.clone(), window_visible.clone());
        move |private| {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_find_open(false);
            ui.set_find_query("".into());
            ui.global::<App>().set_page(0);
            let mut st = state.borrow_mut();
            st.new_tab(private);
            sync_ui(&ui, &st);
            sync_web(&ui, &st, web.as_deref(), window_visible.get(), true);
        }
    });

    ui.on_switch_tab({
        let (weak, state, web, window_visible) = (ui.as_weak(), state.clone(), web.clone(), window_visible.clone());
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_find_open(false);
            ui.set_find_query("".into());
            ui.global::<App>().set_page(0);
            let mut st = state.borrow_mut();
            if let Ok(tab_id) = u64::try_from(id) {
                st.switch_tab(tab_id);
            }
            sync_ui(&ui, &st);
            sync_web(&ui, &st, web.as_deref(), window_visible.get(), true);
        }
    });

    ui.on_close_tab({
        let (weak, state, web, window_visible) = (ui.as_weak(), state.clone(), web.clone(), window_visible.clone());
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            if let Ok(tab_id) = u64::try_from(id) {
                if let Some(w) = web.as_ref().filter(|_| st.tabs.iter().any(|t| t.id == tab_id && t.live)) { w.ask(Ask::Close { tab: tab_id }) }
                st.close_tab(tab_id);
            }
            sync_ui(&ui, &st);
            sync_web(&ui, &st, web.as_deref(), window_visible.get(), true);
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
        let (weak, state, load_url, web, window_visible) = (ui.as_weak(), state.clone(), load_url.clone(), web.clone(), window_visible.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let tab = st.active_mut();
            tab.reader_mode = !tab.reader_mode;
            // the text comes from the page itself, fetched again
            let read = (web.is_some() && tab.reader_mode).then(|| (tab.id, tab.url.clone()));
            sync_ui(&ui, &st);
            sync_web(&ui, &st, web.as_deref(), window_visible.get(), false);
            drop(st);
            if let Some((id, url)) = read { load_url(id, url, false) }
        }
    });

    ui.on_page_changed({
        let (weak, state, web, window_visible) = (ui.as_weak(), state.clone(), web.clone(), window_visible.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Ok(st) = state.try_borrow() {
                sync_web(&ui, &st, web.as_deref(), window_visible.get(), false);
            }
        }
    });

    ui.on_update_find({
        let (weak, state, web) = (ui.as_weak(), state.clone(), web.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let st = state.borrow();
            if let Some(w) = web.as_ref().filter(|_| !st.active().reader_mode) {
                ui.set_find_matches(0);
                return w.ask(Ask::Find { tab: st.active().id, words: ui.get_find_query().trim().into() });
            }
            sync_ui(&ui, &st);
        }
    });

    ui.global::<App>().on_agreed({
        let (weak, state, tile, web) = (ui.as_weak(), state.clone(), tile.clone(), web.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            st.clear_browsing_data();
            if let Some(w) = &web { w.ask(Ask::Forget) }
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

/// Which tab `azulejo-web` should render right now (0 pauses rendering).
pub fn visible_web_tab(tab: &model::Tab, page: i32, window_visible: bool) -> u64 {
    if window_visible
        && page == 0
        && tab.live
        && !tab.reader_mode
        && !tab.is_start_page()
        && tab.error.is_none()
    {
        tab.id
    } else {
        0
    }
}

/// Puts the tab the owner looks at in front of the engine, or pauses it when hidden.
fn sync_web(ui: &MainWindow, st: &BrowserState, web: Option<&Web>, window_visible: bool, clear_picture: bool) {
    let Some(w) = web else { return };
    if clear_picture {
        ui.set_web_picture(slint::Image::default());
        ui.set_web_writing(false);
    }
    let desired = visible_web_tab(st.active(), ui.global::<App>().get_page(), window_visible);
    if desired == 0 {
        ui.set_web_writing(false);
    }
    if w.active_tab() != desired {
        w.ask(Ask::Show { tab: desired });
    }
}

/// Joins the page on the screen with the engine that draws it.
fn join(ui: &MainWindow, web: &Arc<Web>, state: &Rc<RefCell<BrowserState>>, tile: &Rc<Tile>, load_url: &Rc<dyn Fn(u64, String, bool)>, window_visible: &Rc<Cell<bool>>) {
    use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
    {
        let focused = Cell::new(true);
        let occluded = Cell::new(false);
        let (weak, state, web, window_visible) = (ui.as_weak(), state.clone(), web.clone(), window_visible.clone());
        ui.window().on_winit_window_event(move |_, event| {
            let changed = match event {
                WindowEvent::Focused(f) => { focused.set(*f); true }
                WindowEvent::Occluded(o) => { occluded.set(*o); true }
                _ => false,
            };
            if changed {
                let now = focused.get() && !occluded.get();
                if window_visible.replace(now) != now {
                    if let Some(ui) = weak.upgrade() {
                        if let Ok(st) = state.try_borrow() {
                            sync_web(&ui, &st, Some(&web), now, false);
                        }
                    }
                }
            }
            EventResult::Propagate
        });
    }
    ui.on_web_sized({
        let (web, weak) = (web.clone(), ui.as_weak());
        move |width, height| {
            let Some(ui) = weak.upgrade() else { return };
            if width >= 1. && height >= 1. {
                web.ask(Ask::Size { width: width as i32, height: height as i32, scale: ui.window().scale_factor().into() })
            }
        }
    });
    ui.on_web_touched({
        let web = web.clone();
        move |finger, x, y| {
            let finger = match finger { 0 => Finger::Down, 1 => Finger::Move, 2 => Finger::Up, _ => Finger::Cancel };
            web.ask(Ask::Touch { finger, id: 0, x: x.into(), y: y.into() })
        }
    });
    ui.on_web_typed({
        let web = web.clone();
        move |now| {
            let (gone, new) = web::typed(&now);
            for _ in 0..gone { web.ask(Ask::Key { key: Key::Backspace }) }
            if !new.is_empty() { web.ask(Ask::Text { text: new.into() }) }
        }
    });
    ui.on_web_entered({ let web = web.clone(); move || web.ask(Ask::Key { key: Key::Enter }) });
    ui.on_web_chosen({
        let (web, weak) = (web.clone(), ui.as_weak());
        move |index| {
            if let Some(ui) = weak.upgrade() { ui.set_web_choices(Default::default()) }
            web.ask(Ask::Chosen { index: u32::try_from(index).ok() })
        }
    });

    let (web, state, tile, load_url, window_visible) = (web.clone(), state.clone(), tile.clone(), load_url.clone(), window_visible.clone());
    HEARD.set(Some(Box::new(move |ui, heard| match heard {
        Heard::Picture { tab, slot, picture } => {
            if state.borrow().active().id == tab { ui.set_web_picture(slint::Image::from_rgba8(picture)) }
            web.ask(Ask::Taken { slot })
        }
        Heard::Gone => {
            // The engine's program ended: what is on the screen can't answer any more.
            let mut st = state.borrow_mut();
            for t in st.tabs.iter_mut().filter(|t| t.live) { t.loading = false; t.error = Some(stopped()) }
            sync_ui(ui, &st)
        }
        Heard::Said(Tell::Page { tab, url, title, loading, progress, back, forward }) => {
            let mut st = state.borrow_mut();
            if st.active().id == tab { ui.set_web_progress(progress as f32) }
            let Some(t) = st.tab_by_id_mut(tab) else { return };
            if t.reader_mode { return }
            let before = (t.url.clone(), t.title.clone(), t.loading, t.live_back, t.live_forward);
            let after = (if url.is_empty() { t.url.clone() } else { url }, title, loading, back, forward);
            if before == after { return }
            (t.url, t.title, t.loading, t.live_back, t.live_forward) = after.clone();
            if loading { t.error = None }
            if !loading && t.error.is_none() && !t.private {
                let title = if after.1.is_empty() { display_host(&after.0) } else { after.1 };
                st.record_visit(tab, &after.0, &title, now_ms());
                tile.update(0, &title, &display_host(&after.0));
            }
            sync_ui(ui, &st);
            sync_web(ui, &st, Some(&web), window_visible.get(), false);
        }
        Heard::Said(Tell::Failed { tab, url, why }) => {
            let mut st = state.borrow_mut();
            let Some(t) = st.tab_by_id_mut(tab) else { return };
            t.loading = false;
            if !url.is_empty() { t.url = url }
            t.error = Some(match why {
                Why::Offline => format_error(&FetchError::Offline(String::new())),
                Why::Certificate => format_error(&FetchError::Certificate(String::new())),
                Why::Crashed => stopped(),
                Why::Other => format_error(&FetchError::Network(String::new())),
            });
            sync_ui(ui, &st);
            sync_web(ui, &st, Some(&web), window_visible.get(), false);
        }
        Heard::Said(Tell::Keyboard { on }) => ui.set_web_writing(on),
        Heard::Said(Tell::New { url, private }) => {
            let id = {
                let mut st = state.borrow_mut();
                let id = st.new_tab(private);
                sync_web(ui, &st, Some(&web), window_visible.get(), true);
                id
            };
            load_url(id, url, true)
        }
        Heard::Said(Tell::Matches { tab, count }) => if state.borrow().active().id == tab { ui.set_find_matches(count as i32) },
        Heard::Said(Tell::Choose { items }) => ui.set_web_choices(azulejo::list(items.into_iter().map(|i| WebChoice {
            index: i.index as i32, text: i.text.into(), enabled: i.enabled, chosen: i.chosen,
        }))),
        Heard::Said(Tell::Saved { name }) => ui.global::<App>().invoke_say(tr("Saving {} in Downloads").replace("{}", &name).into()),
        Heard::Said(Tell::Frame { .. }) => {}
    })));
}

fn stopped() -> String { tr("This page stopped working. Try again.") }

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

    if !ui.get_address_editing() { ui.set_address(tab.url.as_str().into()) }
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
    if !tab.live || tab.reader_mode { ui.set_find_matches(tab.count_matches(&find_q) as i32) }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_web_engine_when_hidden_or_not_showing_live_page() {
        let mut tab = model::Tab::new(7, false);
        tab.live = true;
        tab.url = "https://azulejo.example".into();

        // Active live page on page 0 with visible window renders.
        assert_eq!(visible_web_tab(&tab, 0, true), 7);

        // Hidden window (unfocused / screen off / occluded) pauses.
        assert_eq!(visible_web_tab(&tab, 0, false), 0);

        // Tabs switcher (page 1) and Hub (page 2) pause.
        assert_eq!(visible_web_tab(&tab, 1, true), 0);
        assert_eq!(visible_web_tab(&tab, 2, true), 0);

        // Reader mode pauses.
        tab.reader_mode = true;
        assert_eq!(visible_web_tab(&tab, 0, true), 0);
        tab.reader_mode = false;

        // Error view pauses.
        tab.error = Some("offline".into());
        assert_eq!(visible_web_tab(&tab, 0, true), 0);
        tab.error = None;

        // Start page pauses.
        tab.url.clear();
        assert_eq!(visible_web_tab(&tab, 0, true), 0);
        tab.url = "https://azulejo.example".into();

        // Non-live tab pauses.
        tab.live = false;
        assert_eq!(visible_web_tab(&tab, 0, true), 0);
    }
}
