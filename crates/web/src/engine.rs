// SPDX-License-Identifier: MIT
//! The engine itself. Everything of it runs on the program's first thread,
//! in its own loop; another thread only reads lines and hands them over.

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    ffi::{c_char, c_double, c_int, c_uint, c_void, CStr, CString},
    io::{BufRead, Write},
    os::fd::{AsRawFd, FromRawFd},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::Mutex,
};

use azulejo_web::{plain_name, to_rgba, Ask, Finger, Item, Key, Tell, Why, ENGINE, SLOT, SLOTS};

type Obj = *mut c_void;
type Str = *const c_char;

/// The engine's functions this program uses, looked up by name once.
macro_rules! engine {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* new: unsafe extern "C" fn(usize, Str, ...) -> Obj }
        impl Api {
            fn load() -> Result<Api, String> {
                let path = CString::new(ENGINE).unwrap();
                // SAFETY: the system's own library, checked for before use.
                let lib = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
                if lib.is_null() { return Err(format!("{ENGINE} can't be loaded: {}", unsafe { text(libc::dlerror()) })) }
                let find = |name: &str| {
                    let n = CString::new(name).unwrap();
                    let f = unsafe { libc::dlsym(lib, n.as_ptr()) };
                    if f.is_null() { Err(format!("the web engine has no {name}")) } else { Ok(f) }
                };
                // SAFETY: the types are the engine's headers' (WPE WebKit 2.0's stable interface).
                Ok(unsafe { Api { $($name: std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(find(stringify!($name))?),)*
                    new: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(usize, Str, ...) -> Obj>(find("g_object_new")?) } })
            }
        }
    };
}

engine! {
    g_main_loop_new: fn(Obj, c_int) -> Obj;
    g_main_loop_run: fn(Obj);
    g_main_loop_quit: fn(Obj);
    g_idle_add: fn(unsafe extern "C" fn(Obj) -> c_int, Obj) -> c_uint;
    g_object_ref: fn(Obj) -> Obj;
    g_object_unref: fn(Obj);
    g_bytes_get_data: fn(Obj, *mut usize) -> *const u8;
    g_error_free: fn(*mut GError);
    g_quark_to_string: fn(u32) -> Str;
    g_type_query: fn(usize, *mut TypeQuery);
    g_type_register_static_simple: fn(usize, Str, c_uint, Option<unsafe extern "C" fn(Obj, Obj)>, c_uint, Option<unsafe extern "C" fn(Obj, Obj)>, c_uint) -> usize;
    g_signal_connect_data: fn(Obj, Str, *const c_void, Obj, Obj, c_int) -> u64;
    wpe_display_headless_new: fn() -> Obj;
    wpe_display_connect: fn(Obj, *mut *mut GError) -> c_int;
    wpe_view_get_toplevel: fn(Obj) -> Obj;
    wpe_view_map: fn(Obj);
    wpe_view_unmap: fn(Obj);
    wpe_view_set_visible: fn(Obj, c_int);
    wpe_view_focus_in: fn(Obj);
    wpe_view_focus_out: fn(Obj);
    wpe_view_event: fn(Obj, Obj);
    wpe_toplevel_resize: fn(Obj, c_int, c_int) -> c_int;
    wpe_toplevel_scale_changed: fn(Obj, c_double);
    wpe_event_touch_new: fn(c_int, Obj, c_int, u32, c_int, u32, c_double, c_double) -> Obj;
    wpe_event_keyboard_new: fn(c_int, Obj, c_int, u32, c_int, c_uint, c_uint) -> Obj;
    wpe_event_unref: fn(Obj);
    wpe_buffer_get_width: fn(Obj) -> c_int;
    wpe_buffer_get_height: fn(Obj) -> c_int;
    wpe_buffer_import_to_pixels: fn(Obj, *mut *mut GError) -> Obj;
    webkit_web_view_get_type: fn() -> usize;
    webkit_web_view_get_wpe_view: fn(Obj) -> Obj;
    webkit_web_view_load_uri: fn(Obj, Str);
    webkit_web_view_get_uri: fn(Obj) -> Str;
    webkit_web_view_get_title: fn(Obj) -> Str;
    webkit_web_view_is_loading: fn(Obj) -> c_int;
    webkit_web_view_get_estimated_load_progress: fn(Obj) -> c_double;
    webkit_web_view_can_go_back: fn(Obj) -> c_int;
    webkit_web_view_can_go_forward: fn(Obj) -> c_int;
    webkit_web_view_go_back: fn(Obj);
    webkit_web_view_go_forward: fn(Obj);
    webkit_web_view_reload: fn(Obj);
    webkit_web_view_stop_loading: fn(Obj);
    webkit_web_view_get_settings: fn(Obj) -> Obj;
    webkit_web_view_get_find_controller: fn(Obj) -> Obj;
    webkit_web_view_set_input_method_context: fn(Obj, Obj);
    webkit_settings_set_user_agent: fn(Obj, Str);
    webkit_find_controller_search: fn(Obj, Str, u32, c_uint);
    webkit_find_controller_count_matches: fn(Obj, Str, u32, c_uint);
    webkit_find_controller_search_finish: fn(Obj);
    webkit_input_method_context_get_type: fn() -> usize;
    g_signal_emit_by_name: fn(Obj, Str, Str);
    webkit_network_session_new: fn(Str, Str) -> Obj;
    webkit_network_session_new_ephemeral: fn() -> Obj;
    webkit_network_session_get_website_data_manager: fn(Obj) -> Obj;
    webkit_network_session_get_cookie_manager: fn(Obj) -> Obj;
    webkit_cookie_manager_set_persistent_storage: fn(Obj, Str, c_int);
    webkit_website_data_manager_clear: fn(Obj, c_uint, i64, Obj, Obj, Obj);
    webkit_navigation_action_get_request: fn(Obj) -> Obj;
    webkit_uri_request_get_uri: fn(Obj) -> Str;
    webkit_download_set_destination: fn(Obj, Str);
    webkit_option_menu_get_n_items: fn(Obj) -> c_uint;
    webkit_option_menu_get_item: fn(Obj, c_uint) -> Obj;
    webkit_option_menu_activate_item: fn(Obj, c_uint);
    webkit_option_menu_close: fn(Obj);
    webkit_option_menu_item_get_label: fn(Obj) -> Str;
    webkit_option_menu_item_is_enabled: fn(Obj) -> c_int;
    webkit_option_menu_item_is_selected: fn(Obj) -> c_int;
}

#[repr(C)]
struct GError { domain: u32, code: c_int, message: Str }
#[repr(C)]
struct TypeQuery { kind: usize, name: Str, class_size: c_uint, instance_size: c_uint }

/// Every signal's handler, as the engine keeps them.
macro_rules! hear {
    ($s:expr, $object:expr, $signal:literal, $f:expr, $with:expr) => {
        ($s.api.g_signal_connect_data)($object, $signal.as_ptr(), $f as *const c_void, $with as Obj, null_mut(), 0)
    };
}

struct Tab { view: Obj, wpe: Obj, private: bool }

struct State {
    api: Api,
    looped: Obj,
    display: Obj,
    /// Sites keep things here; private tabs have one of their own in memory.
    session: Obj,
    private: Obj,
    input: Obj,
    tabs: BTreeMap<u64, Tab>,
    shown: u64,
    size: (i32, i32, f64),
    pictures: *mut u8,
    free: [bool; SLOTS],
    /// The newest picture, while the app has both slots.
    waiting: Obj,
    menu: Obj,
    out: std::fs::File,
}

thread_local! { static STATE: RefCell<Option<State>> = const { RefCell::new(None) }; }
static ASKED: Mutex<VecDeque<Option<Ask>>> = Mutex::new(VecDeque::new());

/// Runs `f` with the state. The engine calls back while a function of its
/// own is running, so nothing may hold the state across one of those: `f`
/// only takes copies of pointers, or calls what answers without signals.
fn with<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

unsafe fn text(s: Str) -> String { if s.is_null() { String::new() } else { CStr::from_ptr(s).to_string_lossy().into_owned() } }
fn c(s: &str) -> CString { CString::new(s.replace('\0', "")).unwrap() }

fn time() -> u32 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: fills the structure it is given.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    (t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000) as u32
}

impl State {
    fn tell(&mut self, what: &Tell) {
        let mut line = serde_json::to_vec(what).unwrap();
        line.push(b'\n');
        if self.out.write_all(&line).is_err() { std::process::exit(0) }   // the app is gone
    }

    unsafe fn page(&mut self, tab: u64) {
        let Some(view) = self.tabs.get(&tab).map(|t| t.view) else { return };
        let a = &self.api;
        let said = Tell::Page {
            tab,
            url: text((a.webkit_web_view_get_uri)(view)),
            title: text((a.webkit_web_view_get_title)(view)),
            loading: (a.webkit_web_view_is_loading)(view) != 0,
            progress: (a.webkit_web_view_get_estimated_load_progress)(view),
            back: (a.webkit_web_view_can_go_back)(view) != 0,
            forward: (a.webkit_web_view_can_go_forward)(view) != 0,
        };
        self.tell(&said)
    }

    /// Copies a picture where the app reads it, or keeps it for when it can.
    unsafe fn picture(&mut self, buffer: Obj) {
        let Some(slot) = self.free.iter().position(|f| *f) else {
            (self.api.g_object_ref)(buffer);
            if !self.waiting.is_null() { (self.api.g_object_unref)(self.waiting) }
            self.waiting = buffer;
            return
        };
        let (w, h) = ((self.api.wpe_buffer_get_width)(buffer) as usize, (self.api.wpe_buffer_get_height)(buffer) as usize);
        let mut error = null_mut();
        let bytes = (self.api.wpe_buffer_import_to_pixels)(buffer, &mut error);
        if bytes.is_null() {
            if !error.is_null() {
                eprintln!("azulejo-web: a picture can't be read: {}", text((*error).message));
                (self.api.g_error_free)(error)
            }
            return
        }
        // the bytes stay the picture's own: nothing to give back
        let mut len = 0;
        let data = (self.api.g_bytes_get_data)(bytes, &mut len);
        if !data.is_null() && w > 0 && h > 0 && w * h * 4 <= SLOT && len >= w * h * 4 {
            let from = std::slice::from_raw_parts(data, len);
            let to = std::slice::from_raw_parts_mut(self.pictures.add(slot * SLOT), w * h * 4);
            let row = len / h;   // some drivers leave room at the end of each row
            if row == w * 4 { to_rgba(from, to) } else {
                for (f, t) in from.chunks(row).zip(to.chunks_mut(w * 4)) { to_rgba(&f[..w * 4], t) }
            }
            self.free[slot] = false;
            self.tell(&Tell::Frame { tab: self.shown, slot, width: w as u32, height: h as u32 });
        }
    }
}

// ---------------------------------------------------------------- what the engine tells us

unsafe extern "C" fn on_changed(_: Obj, _: Obj, tab: Obj) { with(|s| s.page(tab as u64)); }

unsafe extern "C" fn on_picture(_: Obj, buffer: Obj, tab: Obj) {
    with(|s| if s.shown != 0 && s.shown == tab as u64 { s.picture(buffer) });
}

unsafe extern "C" fn on_failed(_: Obj, _: c_int, url: Str, error: *mut GError, tab: Obj) -> c_int {
    with(|s| {
        let kind = text((s.api.g_quark_to_string)((*error).domain));
        // stopped by the owner, or another page took its place; or it became a download
        if (*error).code == 302 && kind.contains("network") || (*error).code == 102 && kind.contains("policy") || kind.contains("cancel") { return }
        let why = if kind.contains("tls") { Why::Certificate }
            else if ["resolver", "io-error", "network", "soup"].iter().any(|k| kind.contains(k)) { Why::Offline } else { Why::Other };
        s.tell(&Tell::Failed { tab: tab as u64, url: text(url), why })
    });
    1
}

unsafe extern "C" fn on_untrusted(_: Obj, url: Str, _: Obj, _: c_uint, tab: Obj) -> c_int {
    with(|s| s.tell(&Tell::Failed { tab: tab as u64, url: text(url), why: Why::Certificate }));
    1
}

unsafe extern "C" fn on_crash(view: Obj, _: c_int, tab: Obj) {
    with(|s| { let url = text((s.api.webkit_web_view_get_uri)(view)); s.tell(&Tell::Failed { tab: tab as u64, url, why: Why::Crashed }) });
}

/// A page that opens a window: the app makes a tab of its own for it.
unsafe extern "C" fn on_create(_: Obj, action: Obj, tab: Obj) -> Obj {
    with(|s| {
        let request = (s.api.webkit_navigation_action_get_request)(action);
        let url = text((s.api.webkit_uri_request_get_uri)(request));
        let private = s.tabs.get(&(tab as u64)).is_some_and(|t| t.private);
        if url.starts_with("http://") || url.starts_with("https://") { s.tell(&Tell::New { url, private }) }
    });
    null_mut()
}

unsafe extern "C" fn on_matches(_: Obj, count: c_uint, tab: Obj) { with(|s| s.tell(&Tell::Matches { tab: tab as u64, count })); }

unsafe extern "C" fn on_menu(_: Obj, menu: Obj, _: Obj, _: Obj) -> c_int {
    with(|s| {
        let items = (0..(s.api.webkit_option_menu_get_n_items)(menu)).map(|index| {
            let item = (s.api.webkit_option_menu_get_item)(menu, index);
            Item {
                index,
                text: text((s.api.webkit_option_menu_item_get_label)(item)).trim().into(),
                enabled: (s.api.webkit_option_menu_item_is_enabled)(item) != 0,
                chosen: (s.api.webkit_option_menu_item_is_selected)(item) != 0,
            }
        }).collect();
        (s.api.g_object_ref)(menu);
        if !s.menu.is_null() { (s.api.g_object_unref)(s.menu) }
        s.menu = menu;
        s.tell(&Tell::Choose { items })
    });
    1
}

unsafe extern "C" fn on_download(_: Obj, download: Obj, _: Obj) {
    with(|s| hear!(s, download, c"decide-destination", on_destination, null_mut::<c_void>()));
}

unsafe extern "C" fn on_destination(download: Obj, suggested: Str, _: Obj) -> c_int {
    let folder = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into())).join("Downloads");
    let _ = std::fs::create_dir_all(&folder);
    let name = plain_name(&text(suggested));
    let (stem, end) = match name.rsplit_once('.') { Some((a, b)) if !a.is_empty() => (a.to_owned(), format!(".{b}")), _ => (name.clone(), String::new()) };
    let name = std::iter::once(name).chain((2..).map(|n| format!("{stem} ({n}){end}"))).find(|n| !folder.join(n).exists()).unwrap();
    with(|s| {
        (s.api.webkit_download_set_destination)(download, c(&folder.join(&name).to_string_lossy()).as_ptr());
        s.tell(&Tell::Saved { name })
    });
    1
}

unsafe extern "C" fn on_focus(_: Obj) { with(|s| s.tell(&Tell::Keyboard { on: true })); }
unsafe extern "C" fn on_blur(_: Obj) { with(|s| s.tell(&Tell::Keyboard { on: false })); }

/// The page's side of the keyboard: a kind of object of our own, which the
/// engine tells when something to write in has the focus. The two functions'
/// places in the class are counted from the header's.
static OBJECT_CLASS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
unsafe extern "C" fn input_class(class: Obj, _: Obj) {
    let first = class.cast::<u8>().add(OBJECT_CLASS.load(std::sync::atomic::Ordering::Relaxed)).cast::<unsafe extern "C" fn(Obj)>();
    *first.add(8) = on_focus;
    *first.add(9) = on_blur;
}

unsafe fn input_context(a: &Api) -> Obj {
    let mut q = TypeQuery { kind: 0, name: null(), class_size: 0, instance_size: 0 };
    (a.g_type_query)(20 << 2, &mut q);   // the object every other is made from
    OBJECT_CLASS.store(q.class_size as usize, std::sync::atomic::Ordering::Relaxed);
    let parent = (a.webkit_input_method_context_get_type)();
    (a.g_type_query)(parent, &mut q);
    let kind = (a.g_type_register_static_simple)(parent, c"AzulejoInput".as_ptr(), q.class_size, Some(input_class), q.instance_size, None, 0);
    (a.new)(kind, null())
}

// ---------------------------------------------------------------- what the app asks

/// Sites decide by this whether to send the pages made for phones.
const AGENT: &CStr = c"Mozilla/5.0 (Linux; Mobile; AzulejoOS) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile Safari/605.1.15";

/// A tab's view, made the first time. The state isn't held while the engine
/// works: it answers with signals from inside these calls.
unsafe fn view(tab: u64, private: bool) -> Option<Obj> {
    if let Some(v) = with(|s| s.tabs.get(&tab).map(|t| t.view)).flatten() { return Some(v) }
    let (new, kind, display, session, input) = with(|s| {
        if private && s.private.is_null() {
            s.private = (s.api.webkit_network_session_new_ephemeral)();
            hear!(s, s.private, c"download-started", on_download, null_mut::<c_void>());
        }
        (s.api.new, (s.api.webkit_web_view_get_type)(), s.display, if private { s.private } else { s.session }, s.input)
    })?;
    let v = new(kind, c"display".as_ptr(), display, c"network-session".as_ptr(), session, null::<c_char>());
    if v.is_null() { return None }
    let (wpe_of, settings, agent, set_input) = with(|s| (s.api.webkit_web_view_get_wpe_view, s.api.webkit_web_view_get_settings, s.api.webkit_settings_set_user_agent, s.api.webkit_web_view_set_input_method_context))?;
    agent(settings(v), AGENT.as_ptr());
    set_input(v, input);
    let wpe = wpe_of(v);
    if let Some(visible) = with(|s| s.api.wpe_view_set_visible) { visible(wpe, 0) }
    with(|s| {
        for n in [c"notify::uri", c"notify::title", c"notify::estimated-load-progress", c"notify::is-loading"] {
            (s.api.g_signal_connect_data)(v, n.as_ptr(), on_changed as *const c_void, tab as Obj, null_mut(), 0);
        }
        hear!(s, v, c"load-failed", on_failed, tab);
        hear!(s, v, c"load-failed-with-tls-errors", on_untrusted, tab);
        hear!(s, v, c"web-process-terminated", on_crash, tab);
        hear!(s, v, c"create", on_create, tab);
        hear!(s, v, c"show-option-menu", on_menu, tab);
        hear!(s, wpe, c"buffer-rendered", on_picture, tab);
        hear!(s, (s.api.webkit_web_view_get_find_controller)(v), c"counted-matches", on_matches, tab);
        s.tabs.insert(tab, Tab { view: v, wpe, private });
    });
    place(wpe);
    Some(v)
}

unsafe fn place(wpe: Obj) {
    let Some((top, resize, scaled, (w, h, scale))) = with(|s| (s.api.wpe_view_get_toplevel, s.api.wpe_toplevel_resize, s.api.wpe_toplevel_scale_changed, s.size)) else { return };
    let top = top(wpe);
    if top.is_null() || w <= 0 || h <= 0 { return }
    scaled(top, scale);
    resize(top, w, h);
}

unsafe fn show(tab: u64) {
    let Some((old, new, map, unmap, visible, focus, blur)) = with(|s| {
        if s.shown == tab && (tab == 0 || s.tabs.contains_key(&tab)) {
            return None;
        }
        let old = s.tabs.get(&s.shown).filter(|_| s.shown != tab).map(|t| t.wpe);
        s.shown = tab;
        if !s.waiting.is_null() { (s.api.g_object_unref)(s.waiting); s.waiting = null_mut() }
        Some((old, s.tabs.get(&tab).map(|t| t.wpe), s.api.wpe_view_map, s.api.wpe_view_unmap, s.api.wpe_view_set_visible, s.api.wpe_view_focus_in, s.api.wpe_view_focus_out))
    }).flatten() else { return };
    if let Some(v) = old { blur(v); visible(v, 0); unmap(v) }
    if let Some(v) = new { place(v); visible(v, 1); map(v); focus(v) }
}

unsafe fn key(code: c_uint, value: c_uint) {
    let Some(Some((wpe, make, send, unref))) = with(|s| s.tabs.get(&s.shown).map(|t| (t.wpe, s.api.wpe_event_keyboard_new, s.api.wpe_view_event, s.api.wpe_event_unref))) else { return };
    for kind in [7, 8] {   // down, up
        let e = make(kind, wpe, 2, time(), 0, code, value);
        send(wpe, e);
        unref(e)
    }
}

unsafe fn obey(ask: Ask) {
    /// One call on a tab's view.
    macro_rules! on { ($tab:expr, $f:ident) => { if let Some(Some((f, v))) = with(|s| s.tabs.get(&$tab).map(|t| (s.api.$f, t.view))) { f(v) } } }
    match ask {
        Ask::Size { width, height, scale } => {
            let all: Vec<Obj> = with(|s| { s.size = (width, height, scale); s.tabs.values().map(|t| t.wpe).collect() }).unwrap_or_default();
            for wpe in all { place(wpe) }
        }
        Ask::Open { tab, url, private } => {
            let Some(v) = view(tab, private) else { return };
            if let Some(load) = with(|s| s.api.webkit_web_view_load_uri) { load(v, c(&url).as_ptr()) }
        }
        Ask::Show { tab } => show(tab),
        Ask::Close { tab } => {
            let was_shown = with(|s| s.shown == tab) == Some(true);
            if was_shown { show(0) }
            if let Some(Some((t, stop, blur, visible, unmap, unref))) = with(|s| {
                if s.shown == 0 && !s.waiting.is_null() {
                    (s.api.g_object_unref)(s.waiting);
                    s.waiting = null_mut();
                }
                s.tabs.remove(&tab).map(|t| (
                    t,
                    s.api.webkit_web_view_stop_loading,
                    s.api.wpe_view_focus_out,
                    s.api.wpe_view_set_visible,
                    s.api.wpe_view_unmap,
                    s.api.g_object_unref,
                ))
            }) {
                stop(t.view);
                if !was_shown {
                    blur(t.wpe);
                    visible(t.wpe, 0);
                    unmap(t.wpe);
                }
                unref(t.view);
            }
            // nothing of the private tabs stays once the last is closed
            if let Some(Some((p, unref))) = with(|s| (!s.private.is_null() && !s.tabs.values().any(|t| t.private)).then(|| (std::mem::replace(&mut s.private, null_mut()), s.api.g_object_unref))) { unref(p) }
        }
        Ask::Back { tab } => on!(tab, webkit_web_view_go_back),
        Ask::Forward { tab } => on!(tab, webkit_web_view_go_forward),
        Ask::Reload { tab } => on!(tab, webkit_web_view_reload),
        Ask::Stop { tab } => on!(tab, webkit_web_view_stop_loading),
        Ask::Find { tab, words } => {
            let Some(Some((of, v, search, count, finish))) = with(|s| s.tabs.get(&tab).map(|t| (s.api.webkit_web_view_get_find_controller, t.view, s.api.webkit_find_controller_search, s.api.webkit_find_controller_count_matches, s.api.webkit_find_controller_search_finish))) else { return };
            let find = of(v);
            if words.is_empty() { return finish(find) }
            let words = c(&words);
            const ANY_CASE_AND_ROUND: u32 = 1 | 1 << 4;
            search(find, words.as_ptr(), ANY_CASE_AND_ROUND, 1000);
            count(find, words.as_ptr(), ANY_CASE_AND_ROUND, 1000)
        }
        Ask::Touch { finger, id, x, y } => {
            let Some(Some((wpe, make, send, unref))) = with(|s| s.tabs.get(&s.shown).map(|t| (t.wpe, s.api.wpe_event_touch_new, s.api.wpe_view_event, s.api.wpe_event_unref))) else { return };
            let kind = match finger { Finger::Down => 9, Finger::Up => 10, Finger::Move => 11, Finger::Cancel => 12 };
            let e = make(kind, wpe, 3, time(), 0, id, x, y);
            send(wpe, e);
            unref(e)
        }
        Ask::Text { text } => if let Some((emit, input)) = with(|s| (s.api.g_signal_emit_by_name, s.input)) { emit(input, c"committed".as_ptr(), c(&text).as_ptr()) },
        Ask::Key { key: Key::Backspace } => key(22, 0xff08),
        Ask::Key { key: Key::Enter } => key(36, 0xff0d),
        Ask::Chosen { index } => {
            let Some((menu, activate, close, unref)) = with(|s| (std::mem::replace(&mut s.menu, null_mut()), s.api.webkit_option_menu_activate_item, s.api.webkit_option_menu_close, s.api.g_object_unref)) else { return };
            if menu.is_null() { return }
            if let Some(i) = index { activate(menu, i) }
            close(menu);
            unref(menu)
        }
        Ask::Taken { slot } => {
            with(|s| {
                if let Some(f) = s.free.get_mut(slot) { *f = true }
                let b = std::mem::replace(&mut s.waiting, null_mut());
                if !b.is_null() {
                    if s.shown != 0 { s.picture(b) }
                    (s.api.g_object_unref)(b)
                }
            });
        }
        Ask::Forget => {
            let Some((of, clear, session)) = with(|s| (s.api.webkit_network_session_get_website_data_manager, s.api.webkit_website_data_manager_clear, s.session)) else { return };
            const ALL: c_uint = (1 << 10) - 1;
            clear(of(session), ALL, 0, null_mut(), null_mut(), null_mut())
        }
    }
}

unsafe extern "C" fn asked(_: Obj) -> c_int {
    loop {
        let next = ASKED.lock().unwrap().pop_front();
        match next {
            None => return 0,
            Some(Some(a)) => obey(a),
            Some(None) => { if let Some((quit, l)) = with(|s| (s.api.g_main_loop_quit, s.looped)) { quit(l) } return 0 }
        }
    }
}

pub fn run(file: &Path) -> Result<(), String> {
    let pictures = std::fs::OpenOptions::new().read(true).write(true).open(file).map_err(|e| format!("the pictures' file: {e}"))?;
    if pictures.metadata().map_or(0, |m| m.len()) < (SLOT * SLOTS) as u64 { return Err("the pictures' file is too small".into()) }
    // SAFETY: the file is as long as what is mapped, and only this program writes in it.
    let map = unsafe { libc::mmap(null_mut(), SLOT * SLOTS, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, pictures.as_raw_fd(), 0) };
    if map == libc::MAP_FAILED { return Err("the pictures' file can't be mapped".into()) }
    // The lines have a descriptor of their own, closed for the engine's
    // programs: what those print must not land among them.
    // SAFETY: both are this program's own, just made.
    let (lines, out) = unsafe {
        let own = |fd| std::fs::File::from_raw_fd(libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3));
        let pair = (own(0), own(1));
        libc::dup2(2, 1);
        let nothing = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        libc::dup2(nothing, 0);
        pair
    };
    let api = Api::load()?;
    let (idle, run) = (api.g_idle_add, api.g_main_loop_run);
    let home = |var: &str, or: &str| std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(or)).join("azulejo.browser/web");
    let (data, cache) = (home("XDG_DATA_HOME", ".local/share"), home("XDG_CACHE_HOME", ".cache"));
    let _ = std::fs::create_dir_all(&data);
    // SAFETY: the engine's functions, on the thread that will run its loop.
    let looped = unsafe {
        let display = (api.wpe_display_headless_new)();
        let mut error = null_mut();
        if display.is_null() || (api.wpe_display_connect)(display, &mut error) == 0 {
            return Err(format!("the engine has nowhere to draw: {}", if error.is_null() { String::new() } else { text((*error).message) }))
        }
        let session = (api.webkit_network_session_new)(c(&data.to_string_lossy()).as_ptr(), c(&cache.to_string_lossy()).as_ptr());
        (api.webkit_cookie_manager_set_persistent_storage)((api.webkit_network_session_get_cookie_manager)(session), c(&data.join("cookies").to_string_lossy()).as_ptr(), 1);
        let input = input_context(&api);
        let looped = (api.g_main_loop_new)(null_mut(), 0);
        STATE.with(|s| *s.borrow_mut() = Some(State {
            api, looped, display, session, private: null_mut(), input, tabs: BTreeMap::new(), shown: 0, size: (0, 0, 1.0),
            pictures: map.cast(), free: [true; SLOTS], waiting: null_mut(), menu: null_mut(), out,
        }));
        with(|s| hear!(s, session, c"download-started", on_download, null_mut::<c_void>()));
        looped
    };
    std::thread::spawn(move || {
        let hand = |a| { ASKED.lock().unwrap().push_back(a); unsafe { idle(asked, null_mut()) } };
        for line in std::io::BufReader::new(lines).lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(a) => { hand(Some(a)); }
                Err(e) => eprintln!("azulejo-web: not understood: {e}"),
            }
        }
        hand(None);
    });
    // SAFETY: as above.
    unsafe { run(looped) };
    // Nothing of the engine is taken apart: its programs end with this one.
    std::process::exit(0)
}
