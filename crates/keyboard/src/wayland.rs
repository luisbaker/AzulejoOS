// SPDX-License-Identifier: MIT
//! Linux Wayland input-method and virtual-keyboard backend.
//!
//! Connects to the compositor via:
//! - `zwp_input_method_v2` for automatic show/hide on text-input focus,
//!   surrounding text, content purpose hints, and committing UTF-8 text.
//! - `zwp_virtual_keyboard_v1` for sending non-text navigation/control keys
//!   (`BackSpace`, `Return`, `Left`, `Right`, `Up`, `Down`, `Tab`, `Escape`).
//! - `zwlr_layer_shell_v1` for reserving bottom-edge exclusive zone space when
//!   the keyboard is active.

use crate::layout::{EnterAction, FieldMode};
use std::{
    error::Error,
    fs::File,
    io::Write,
    os::fd::{AsFd, AsRawFd, FromRawFd},
    sync::mpsc,
    thread,
    time::Instant,
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_compositor::WlCompositor,
        wl_keyboard::KeymapFormat,
        wl_registry::WlRegistry,
        wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ContentHint, ContentPurpose,
};
use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
        zwp_input_method_v2::{self, ZwpInputMethodV2},
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

/// Non-printable keys sent via `zwp_virtual_keyboard_v1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialKey {
    BackSpace,
    Return,
    Left,
    Right,
    Up,
    Down,
    Tab,
    Escape,
}

impl SpecialKey {
    /// Linux evdev keycode (matching the minimal XKB keymap uploaded below).
    fn evdev_code(self) -> u32 {
        match self {
            Self::Escape => 1,
            Self::BackSpace => 14,
            Self::Tab => 15,
            Self::Return => 28,
            Self::Up => 103,
            Self::Left => 105,
            Self::Right => 106,
            Self::Down => 108,
        }
    }
}

/// Snapshot of the compositor's active text-input state.
#[derive(Debug, Clone)]
pub struct InputState {
    pub active: bool,
    pub surrounding_text: String,
    pub cursor_byte: usize,
    pub field: FieldMode,
    pub enter: EnterAction,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            active: false,
            surrounding_text: String::new(),
            cursor_byte: 0,
            field: FieldMode::Normal,
            enter: EnterAction::NewLine,
        }
    }
}

/// Events emitted by the Wayland thread to the Slint UI.
#[derive(Debug, Clone)]
pub enum WaylandEvent {
    StateChanged(InputState),
    Unavailable,
}

/// Commands sent from the Slint UI to the Wayland thread.
#[derive(Debug, Clone)]
pub enum WaylandCommand {
    CommitText(String),
    DeleteSurrounding { before: u32, after: u32 },
    ReplaceAndCommit { delete_before: u32, text: String },
    SendKey(SpecialKey),
    SetReservedHeight(i32),
    Shutdown,
}

/// Handle to the background Wayland input-method thread.
pub struct WaylandBridge {
    tx: mpsc::Sender<WaylandCommand>,
    wake_write_fd: i32,
}

impl WaylandBridge {
    /// Connect to Wayland and spawn the input-method event thread.
    pub fn start(on_event: impl Fn(WaylandEvent) + Send + 'static) -> Result<Self, Box<dyn Error>> {
        let mut fds = [0i32; 2];
        // SAFETY: standard POSIX pipe2 call with valid 2-element array.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return Err(Box::new(std::io::Error::last_os_error()));
        }
        let (wake_read_fd, wake_write_fd) = (fds[0], fds[1]);
        let (tx, rx) = mpsc::channel::<WaylandCommand>();

        // Verify connection synchronously before spawning so caller can fall back cleanly.
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<WaylandState>(&connection)?;
        let qh = queue.handle();

        let seat: WlSeat = globals.bind(&qh, 1..=9, ())?;
        let im_mgr: ZwpInputMethodManagerV2 = globals.bind(&qh, 1..=1, ())?;
        let vk_mgr: ZwpVirtualKeyboardManagerV1 = globals.bind(&qh, 1..=1, ())?;

        let im = im_mgr.get_input_method(&seat, &qh, ());
        let vk = vk_mgr.create_virtual_keyboard(&seat, &qh, ());
        upload_keymap(&vk)?;

        // Optional bottom-edge layer-shell anchor for exclusive zone reservation.
        let layer_anchor = bind_layer_anchor(&globals, &qh);

        let mut state = WaylandState {
            pending: PendingState::default(),
            current: InputState::default(),
            serial: 0,
            unavailable: false,
            on_event: Box::new(on_event),
        };
        queue.roundtrip(&mut state)?;

        thread::Builder::new()
            .name("azulejo-keyboard-wl".into())
            .spawn(move || {
                let start = Instant::now();
                let mut layer_anchor = layer_anchor;
                let result = run_loop(
                    &connection,
                    &mut queue,
                    &mut state,
                    &im,
                    &vk,
                    &mut layer_anchor,
                    &rx,
                    wake_read_fd,
                    start,
                );
                if let Err(e) = result {
                    eprintln!("azulejo-keyboard: wayland loop ended: {e}");
                }
                if let Some((role, surface)) = layer_anchor.take() {
                    role.destroy();
                    surface.destroy();
                }
                im.destroy();
                vk.destroy();
                let _ = connection.flush();
                // SAFETY: wake_read_fd is owned exclusively by this thread.
                unsafe { libc::close(wake_read_fd) };
            })?;

        Ok(Self { tx, wake_write_fd })
    }

    pub fn send(&self, cmd: WaylandCommand) {
        if self.tx.send(cmd).is_ok() {
            let byte = 1u8;
            // SAFETY: writing 1 byte to a non-blocking pipe wakeup fd.
            unsafe {
                libc::write(self.wake_write_fd, &byte as *const u8 as *const libc::c_void, 1);
            }
        }
    }
}

impl Drop for WaylandBridge {
    fn drop(&mut self) {
        self.send(WaylandCommand::Shutdown);
        // SAFETY: wake_write_fd is owned exclusively by WaylandBridge.
        unsafe { libc::close(self.wake_write_fd) };
    }
}

fn bind_layer_anchor(
    globals: &wayland_client::globals::GlobalList,
    qh: &QueueHandle<WaylandState>,
) -> Option<(ZwlrLayerSurfaceV1, WlSurface)> {
    let compositor: WlCompositor = globals.bind(qh, 4..=6, ()).ok()?;
    let shell: ZwlrLayerShellV1 = globals.bind(qh, 1..=4, ()).ok()?;
    let surface = compositor.create_surface(qh, ());
    let role = shell.get_layer_surface(
        &surface,
        None,
        Layer::Overlay,
        "azulejo-keyboard".into(),
        qh,
        (),
    );
    role.set_anchor(Anchor::Bottom | Anchor::Left | Anchor::Right);
    role.set_keyboard_interactivity(KeyboardInteractivity::None);
    role.set_exclusive_zone(0);
    surface.commit();
    Some((role, surface))
}

#[allow(clippy::too_many_arguments)]
fn run_loop(
    connection: &Connection,
    queue: &mut wayland_client::EventQueue<WaylandState>,
    state: &mut WaylandState,
    im: &ZwpInputMethodV2,
    vk: &ZwpVirtualKeyboardV1,
    layer_anchor: &mut Option<(ZwlrLayerSurfaceV1, WlSurface)>,
    rx: &mpsc::Receiver<WaylandCommand>,
    wake_read_fd: i32,
    start: Instant,
) -> Result<(), Box<dyn Error>> {
    while !state.unavailable {
        // Drain pending commands from UI.
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                WaylandCommand::CommitText(text) => {
                    im.commit_string(text);
                    im.commit(state.serial);
                }
                WaylandCommand::DeleteSurrounding { before, after } => {
                    im.delete_surrounding_text(before, after);
                    im.commit(state.serial);
                }
                WaylandCommand::ReplaceAndCommit {
                    delete_before,
                    text,
                } => {
                    if delete_before > 0 {
                        im.delete_surrounding_text(delete_before, 0);
                    }
                    im.commit_string(text);
                    im.commit(state.serial);
                }
                WaylandCommand::SendKey(key) => {
                    let t = start.elapsed().as_millis() as u32;
                    let code = key.evdev_code();
                    vk.key(t, code, 1);
                    vk.key(t.wrapping_add(1), code, 0);
                }
                WaylandCommand::SetReservedHeight(height) => {
                    if let Some((role, surface)) = layer_anchor.as_ref() {
                        role.set_exclusive_zone(height.max(0));
                        surface.commit();
                    }
                }
                WaylandCommand::Shutdown => return Ok(()),
            }
        }
        connection.flush()?;

        if queue.dispatch_pending(state)? > 0 {
            continue;
        }

        if let Some(read) = queue.prepare_read() {
            let mut pfds = [
                libc::pollfd {
                    fd: read.connection_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake_read_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: pfds is a valid 2-element array of pollfd.
            let _ = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, 500) };

            if pfds[1].revents & libc::POLLIN != 0 {
                let mut buf = [0u8; 64];
                // SAFETY: draining non-blocking wakeup pipe.
                while unsafe {
                    libc::read(wake_read_fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                } > 0
                {}
            }

            if pfds[0].revents & libc::POLLIN != 0 {
                match read.read() {
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    r => {
                        r?;
                    }
                }
            }
        }
        queue.dispatch_pending(state)?;
    }
    Ok(())
}

/// Upload a compact valid XKB keymap covering control and navigation keys.
fn upload_keymap(vk: &ZwpVirtualKeyboardV1) -> std::io::Result<()> {
    const XKB_KEYMAP: &str = concat!(
        "xkb_keymap {\n",
        "  xkb_keycodes \"minimal\" {\n",
        "    minimum = 8; maximum = 255;\n",
        "    <ESC>  = 9;\n",
        "    <BKSP> = 22;\n",
        "    <TAB>  = 23;\n",
        "    <RTRN> = 36;\n",
        "    <UP>   = 111;\n",
        "    <LEFT> = 113;\n",
        "    <RGHT> = 114;\n",
        "    <DOWN> = 116;\n",
        "  };\n",
        "  xkb_types \"minimal\" {\n",
        "    virtual_modifiers NumLock;\n",
        "    type \"ONE_LEVEL\" { modifiers = none; level_name[Level1] = \"Any\"; };\n",
        "  };\n",
        "  xkb_compatibility \"minimal\" {\n",
        "    interpret Any+AnyOf(all) { action = SetMods(modifiers=modMapMods,clearLocks); };\n",
        "  };\n",
        "  xkb_symbols \"minimal\" {\n",
        "    key <ESC>  { [ Escape ] };\n",
        "    key <BKSP> { [ BackSpace ] };\n",
        "    key <TAB>  { [ Tab ] };\n",
        "    key <RTRN> { [ Return ] };\n",
        "    key <UP>   { [ Up ] };\n",
        "    key <LEFT> { [ Left ] };\n",
        "    key <RGHT> { [ Right ] };\n",
        "    key <DOWN> { [ Down ] };\n",
        "  };\n",
        "};\n\0"
    );

    // SAFETY: constant C string name, file descriptor owned exclusively here.
    let fd = unsafe { libc::memfd_create(c"azulejo-kbd-keymap".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: freshly created memfd owned by `file`.
    let mut file = unsafe { File::from_raw_fd(fd) };
    let bytes = XKB_KEYMAP.as_bytes();
    file.write_all(bytes)?;
    vk.keymap(KeymapFormat::XkbV1 as u32, file.as_fd(), bytes.len() as u32);
    Ok(())
}

#[derive(Default)]
struct PendingState {
    active: Option<bool>,
    surrounding: Option<(String, usize)>,
    content_type: Option<(ContentHint, ContentPurpose)>,
}

struct WaylandState {
    pending: PendingState,
    current: InputState,
    serial: u32,
    unavailable: bool,
    on_event: Box<dyn Fn(WaylandEvent) + Send>,
}

fn map_content_type(hint: ContentHint, purpose: ContentPurpose) -> (FieldMode, EnterAction) {
    if hint.contains(ContentHint::SensitiveData) || hint.contains(ContentHint::HiddenText) {
        return (FieldMode::Password, EnterAction::Done);
    }
    match purpose {
        ContentPurpose::Password | ContentPurpose::Pin => (FieldMode::Password, EnterAction::Done),
        ContentPurpose::Number | ContentPurpose::Digits => (FieldMode::Number, EnterAction::Done),
        ContentPurpose::Phone => (FieldMode::Phone, EnterAction::Done),
        ContentPurpose::Email => (FieldMode::Email, EnterAction::Next),
        ContentPurpose::Url => (FieldMode::Url, EnterAction::Go),
        ContentPurpose::Name => (FieldMode::Name, EnterAction::Next),
        _ => (FieldMode::Normal, EnterAction::NewLine),
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpInputMethodV2, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_input_method_v2::Event::Activate => {
                state.pending.active = Some(true);
                state.pending.surrounding = None;
                state.pending.content_type = None;
            }
            zwp_input_method_v2::Event::Deactivate => {
                state.pending.active = Some(false);
            }
            zwp_input_method_v2::Event::SurroundingText { text, cursor, .. } => {
                let c = (cursor as usize).min(text.len());
                state.pending.surrounding = Some((text, c));
            }
            zwp_input_method_v2::Event::ContentType { hint, purpose } => {
                let h = match hint {
                    WEnum::Value(v) => v,
                    WEnum::Unknown(_) => ContentHint::None,
                };
                let p = match purpose {
                    WEnum::Value(v) => v,
                    WEnum::Unknown(_) => ContentPurpose::Normal,
                };
                state.pending.content_type = Some((h, p));
            }
            zwp_input_method_v2::Event::Done => {
                state.serial = state.serial.wrapping_add(1);
                if let Some(active) = state.pending.active.take() {
                    state.current.active = active;
                    if !active {
                        state.current.surrounding_text.clear();
                        state.current.cursor_byte = 0;
                    }
                }
                if let Some((text, cursor)) = state.pending.surrounding.take() {
                    state.current.surrounding_text = text;
                    state.current.cursor_byte = cursor;
                }
                if let Some((hint, purpose)) = state.pending.content_type.take() {
                    let (field, enter) = map_content_type(hint, purpose);
                    state.current.field = field;
                    state.current.enter = enter;
                }
                (state.on_event)(WaylandEvent::StateChanged(state.current.clone()));
            }
            zwp_input_method_v2::Event::Unavailable => {
                state.unavailable = true;
                (state.on_event)(WaylandEvent::Unavailable);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        role: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_layer_surface_v1::Event::Configure { serial, .. } = event {
            role.ack_configure(serial);
        }
    }
}

delegate_noop!(WaylandState: ignore WlCompositor);
delegate_noop!(WaylandState: ignore WlSurface);
delegate_noop!(WaylandState: ignore WlSeat);
delegate_noop!(WaylandState: ignore ZwlrLayerShellV1);
delegate_noop!(WaylandState: ignore ZwpInputMethodManagerV2);
delegate_noop!(WaylandState: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(WaylandState: ignore ZwpVirtualKeyboardV1);
