// SPDX-License-Identifier: MIT
//! Wayland LayerShell daemon hosting the persistent top status bar and bottom navigation bar.

use crate::{
    draw::{draw_nav_bar, draw_status_bar, hit_nav, NavKey, BOTTOM_HEIGHT, TOP_HEIGHT},
    status::{read_status, Status},
};
use std::{
    error::Error,
    fs::File,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, RawFd},
        unix::fs::FileExt,
    },
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_output::{self, WlOutput},
        wl_pointer::{self, WlPointer},
        wl_registry::WlRegistry,
        wl_seat::{self, Capability, WlSeat},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
        wl_touch::{self, WlTouch},
    },
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1 as LayerShell},
    zwlr_layer_surface_v1::{
        self as layer, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1 as LayerSurface,
    },
};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const BTN_LEFT: u32 = 0x110;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarKind {
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug)]
enum Action {
    TopBarTap,
    Nav(NavKey),
}

struct ShmBuffers {
    buffers: [WlBuffer; 2],
    file: File,
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    scale: i32,
}

impl ShmBuffers {
    fn new(
        shm: &WlShm,
        qh: &QueueHandle<State>,
        kind: BarKind,
        logical_w: u32,
        logical_h: u32,
        scale: i32,
    ) -> std::io::Result<Self> {
        let scale = scale.max(1);
        let width = logical_w as usize * scale as usize;
        let height = logical_h as usize * scale as usize;
        let bytes = width * height * 4;
        // SAFETY: constant NUL-terminated name, fd owned exclusively by this process.
        let fd = unsafe { libc::memfd_create(c"azulejo-chrome".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: freshly created file descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(bytes as u64 * 2)?;
        let pool = shm.create_pool(file.as_fd(), (bytes * 2) as i32, qh, ());
        let buffers = [0usize, 1usize].map(|idx| {
            pool.create_buffer(
                (idx * bytes) as i32,
                width as i32,
                height as i32,
                (width * 4) as i32,
                Format::Argb8888,
                qh,
                (kind, idx),
            )
        });
        pool.destroy();
        Ok(Self {
            buffers,
            file,
            pixels: vec![0u32; width * height],
            width,
            height,
            scale,
        })
    }

    fn upload(&self, idx: usize) -> std::io::Result<()> {
        let mut raw = Vec::with_capacity(self.pixels.len() * 4);
        for &p in &self.pixels {
            raw.extend_from_slice(&p.to_le_bytes());
        }
        let offset = (idx * self.width * self.height * 4) as u64;
        self.file.write_all_at(&raw, offset)
    }

    fn matches(&self, logical_w: u32, logical_h: u32, scale: i32) -> bool {
        self.scale == scale
            && self.width == logical_w as usize * scale as usize
            && self.height == logical_h as usize * scale as usize
    }
}

impl Drop for ShmBuffers {
    fn drop(&mut self) {
        for b in &self.buffers {
            b.destroy();
        }
    }
}

struct BarSurface {
    surface: WlSurface,
    role: LayerSurface,
    size: Option<(u32, u32)>,
    busy: [bool; 2],
    shm: Option<ShmBuffers>,
    dirty: bool,
}

impl BarSurface {
    fn new(
        compositor: &WlCompositor,
        shell: &LayerShell,
        qh: &QueueHandle<State>,
        kind: BarKind,
    ) -> Self {
        let surface = compositor.create_surface(qh, kind);
        let (namespace, anchor, height) = match kind {
            BarKind::Top => (
                "azulejo-status-bar",
                Anchor::Top | Anchor::Left | Anchor::Right,
                TOP_HEIGHT,
            ),
            BarKind::Bottom => (
                "azulejo-nav-bar",
                Anchor::Bottom | Anchor::Left | Anchor::Right,
                BOTTOM_HEIGHT,
            ),
        };
        let role = shell.get_layer_surface(&surface, None, Layer::Top, namespace.into(), qh, kind);
        role.set_anchor(anchor);
        role.set_size(0, height);
        role.set_exclusive_zone(height as i32);
        role.set_keyboard_interactivity(KeyboardInteractivity::None);
        surface.commit();

        Self {
            surface,
            role,
            size: None,
            busy: [false; 2],
            shm: None,
            dirty: true,
        }
    }

    fn redraw(
        &mut self,
        shm_global: &WlShm,
        qh: &QueueHandle<State>,
        kind: BarKind,
        scale: i32,
        paint: impl FnOnce(&mut [u32], usize, usize, u32),
    ) -> std::io::Result<()> {
        let Some((w, h)) = self.size else {
            return Ok(());
        };
        if !self.dirty || w == 0 || h == 0 {
            return Ok(());
        }
        let scale = scale.max(1);
        if self.shm.as_ref().is_none_or(|b| !b.matches(w, h, scale)) {
            self.shm = None;
            self.busy = [false; 2];
            self.shm = Some(ShmBuffers::new(shm_global, qh, kind, w, h, scale)?);
        }
        let Some(idx) = self.busy.iter().position(|b| !b) else {
            return Ok(());
        };
        let buffers = self.shm.as_mut().expect("allocated above");
        paint(&mut buffers.pixels, buffers.width, buffers.height, scale as u32);
        buffers.upload(idx)?;
        self.surface.set_buffer_scale(scale);
        self.surface.attach(Some(&buffers.buffers[idx]), 0, 0);
        self.surface
            .damage_buffer(0, 0, buffers.width as i32, buffers.height as i32);
        self.surface.commit();
        self.busy[idx] = true;
        self.dirty = false;
        Ok(())
    }
}

struct State {
    scale: i32,
    closed: bool,
    top_size: Option<(u32, u32)>,
    bottom_size: Option<(u32, u32)>,
    top_busy: [bool; 2],
    bottom_busy: [bool; 2],
    top_dirty: bool,
    bottom_dirty: bool,
    pressed: Option<NavKey>,
    active_touch: Option<(i32, BarKind, f64)>,
    pointer_focus: Option<(BarKind, f64)>,
    pointer_down: Option<BarKind>,
    pending_actions: Vec<Action>,
    touch: Option<WlTouch>,
    pointer: Option<WlPointer>,
    top_surface_id: Option<wayland_client::backend::ObjectId>,
    bottom_surface_id: Option<wayland_client::backend::ObjectId>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            scale: 1,
            closed: false,
            top_size: None,
            bottom_size: None,
            top_busy: [false; 2],
            bottom_busy: [false; 2],
            top_dirty: true,
            bottom_dirty: true,
            pressed: None,
            active_touch: None,
            pointer_focus: None,
            pointer_down: None,
            pending_actions: Vec::new(),
            touch: None,
            pointer: None,
            top_surface_id: None,
            bottom_surface_id: None,
        }
    }
}

impl State {
    fn surface_kind(&self, surface: &WlSurface) -> Option<BarKind> {
        let id = surface.id();
        if self.top_surface_id.as_ref() == Some(&id) {
            Some(BarKind::Top)
        } else if self.bottom_surface_id.as_ref() == Some(&id) {
            Some(BarKind::Bottom)
        } else {
            None
        }
    }

    fn set_pressed(&mut self, next: Option<NavKey>) {
        if self.pressed != next {
            self.pressed = next;
            self.bottom_dirty = true;
        }
    }

    fn bottom_width(&self) -> u32 {
        self.bottom_size.map_or(0, |(w, _)| w)
    }
}

fn wait_fd(fd: RawFd, timeout: Duration) {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
    // SAFETY: valid pointer to a single pollfd struct.
    unsafe { libc::poll(&mut pfd, 1, ms) };
}

fn run_command(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn dispatch_action(action: Action) {
    thread::spawn(move || match action {
        Action::TopBarTap | Action::Nav(NavKey::Start) => {
            let _ = run_command("azulejo-shell", &["home"]);
        }
        Action::Nav(NavKey::Search) => {
            let _ = run_command("azulejo-shell", &["search"]);
        }
        Action::Nav(NavKey::Back) => {
            // Return to the start screen if an app is focused; keep azulejo.start intact.
            let start_focused = run_command(
                "wlrctl",
                &["toplevel", "find", "state:focused", "app_id:azulejo.start"],
            );
            if !start_focused {
                let minimized = run_command("wlrctl", &["toplevel", "minimize", "state:focused"]);
                if !minimized {
                    let _ = run_command("azulejo-shell", &["home"]);
                }
            } else {
                let _ = run_command("azulejo-shell", &["home"]);
            }
        }
    });
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let qh = queue.handle();

    let compositor: WlCompositor = globals.bind(&qh, 4..=5, ())?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let _output: WlOutput = globals.bind(&qh, 2..=4, ())?;
    let shell: LayerShell = globals.bind(&qh, 1..=4, ())?;
    let _seat: WlSeat = globals.bind(&qh, 1..=8, ())?;

    let mut state = State::default();
    queue.roundtrip(&mut state)?;

    let mut top = BarSurface::new(&compositor, &shell, &qh, BarKind::Top);
    let mut bottom = BarSurface::new(&compositor, &shell, &qh, BarKind::Bottom);
    state.top_surface_id = Some(top.surface.id());
    state.bottom_surface_id = Some(bottom.surface.id());
    queue.roundtrip(&mut state)?;

    let mut current_status: Status = read_status();
    let mut last_poll = Instant::now();

    while !state.closed {
        // Sync dispatch-updated fields into the BarSurface structs.
        top.size = state.top_size;
        top.busy = state.top_busy;
        top.dirty |= state.top_dirty;
        state.top_dirty = false;

        bottom.size = state.bottom_size;
        bottom.busy = state.bottom_busy;
        bottom.dirty |= state.bottom_dirty;
        state.bottom_dirty = false;

        // Refresh system status every ~2 seconds.
        if last_poll.elapsed() >= POLL_INTERVAL {
            last_poll = Instant::now();
            let next = read_status();
            if next != current_status {
                current_status = next;
                top.dirty = true;
            }
        }

        // Dispatch any queued touch/pointer actions without blocking the event loop.
        for action in state.pending_actions.drain(..) {
            dispatch_action(action);
        }

        top.redraw(&shm, &qh, BarKind::Top, state.scale, |buf, w, h, sc| {
            draw_status_bar(buf, w, h, sc, &current_status);
        })?;
        state.top_busy = top.busy;

        let pressed = state.pressed;
        bottom.redraw(&shm, &qh, BarKind::Bottom, state.scale, |buf, w, h, sc| {
            draw_nav_bar(buf, w, h, sc, pressed);
        })?;
        state.bottom_busy = bottom.busy;

        connection.flush()?;
        if queue.dispatch_pending(&mut state)? > 0 {
            continue;
        }

        if let Some(read) = queue.prepare_read() {
            let remaining = POLL_INTERVAL.saturating_sub(last_poll.elapsed());
            wait_fd(read.connection_fd().as_raw_fd(), remaining);
            match read.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == std::io::ErrorKind::WouldBlock => {}
                res => {
                    res?;
                }
            }
        }
        queue.dispatch_pending(&mut state)?;
    }

    top.role.destroy();
    top.surface.destroy();
    bottom.role.destroy();
    bottom.surface.destroy();
    connection.flush()?;
    Ok(())
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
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

impl Dispatch<WlOutput, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlOutput,
        e: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Scale { factor } = e {
            let next = factor.max(1);
            if s.scale != next {
                s.scale = next;
                s.top_dirty = true;
                s.bottom_dirty = true;
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = e
        {
            if caps.contains(Capability::Touch) && s.touch.is_none() {
                s.touch = Some(seat.get_touch(qh, ()));
            }
            if caps.contains(Capability::Pointer) && s.pointer.is_none() {
                s.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<WlTouch, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlTouch,
        e: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_touch::Event::Down {
                id, surface, x, ..
            } => {
                if let Some(kind) = s.surface_kind(&surface) {
                    s.active_touch = Some((id, kind, x));
                    if kind == BarKind::Bottom {
                        let key = hit_nav(x, s.bottom_width());
                        s.set_pressed(key);
                    }
                }
            }
            wl_touch::Event::Motion { id, x, .. } => {
                if let Some((active_id, kind, _)) = s.active_touch {
                    if active_id == id {
                        s.active_touch = Some((id, kind, x));
                        if kind == BarKind::Bottom {
                            let key = hit_nav(x, s.bottom_width());
                            s.set_pressed(key);
                        }
                    }
                }
            }
            wl_touch::Event::Up { id, .. } => {
                if let Some((active_id, kind, x)) = s.active_touch {
                    if active_id == id {
                        s.active_touch = None;
                        match kind {
                            BarKind::Top => s.pending_actions.push(Action::TopBarTap),
                            BarKind::Bottom => {
                                if let Some(key) = hit_nav(x, s.bottom_width()) {
                                    s.pending_actions.push(Action::Nav(key));
                                }
                                s.set_pressed(None);
                            }
                        }
                    }
                }
            }
            wl_touch::Event::Cancel => {
                s.active_touch = None;
                s.set_pressed(None);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_pointer::Event::Enter {
                surface, surface_x, ..
            } => {
                s.pointer_focus = s.surface_kind(&surface).map(|k| (k, surface_x));
            }
            wl_pointer::Event::Leave { .. } => {
                s.pointer_focus = None;
                s.pointer_down = None;
                s.set_pressed(None);
            }
            wl_pointer::Event::Motion { surface_x, .. } => {
                if let Some((kind, _)) = s.pointer_focus {
                    s.pointer_focus = Some((kind, surface_x));
                    if s.pointer_down == Some(BarKind::Bottom) {
                        let key = hit_nav(surface_x, s.bottom_width());
                        s.set_pressed(key);
                    }
                }
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(btn_state),
                ..
            } if button == BTN_LEFT => match btn_state {
                wl_pointer::ButtonState::Pressed => {
                    if let Some((kind, x)) = s.pointer_focus {
                        s.pointer_down = Some(kind);
                        if kind == BarKind::Bottom {
                            let key = hit_nav(x, s.bottom_width());
                            s.set_pressed(key);
                        }
                    }
                }
                wl_pointer::ButtonState::Released => {
                    let down = s.pointer_down.take();
                    if let (Some(kind), Some((focus_kind, x))) = (down, s.pointer_focus) {
                        if kind == focus_kind {
                            match kind {
                                BarKind::Top => s.pending_actions.push(Action::TopBarTap),
                                BarKind::Bottom => {
                                    if let Some(key) = hit_nav(x, s.bottom_width()) {
                                        s.pending_actions.push(Action::Nav(key));
                                    }
                                }
                            }
                        }
                    }
                    s.set_pressed(None);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, (BarKind, usize)> for State {
    fn event(
        s: &mut Self,
        _: &WlBuffer,
        e: wl_buffer::Event,
        &(kind, idx): &(BarKind, usize),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = e {
            match kind {
                BarKind::Top => s.top_busy[idx] = false,
                BarKind::Bottom => s.bottom_busy[idx] = false,
            }
        }
    }
}

impl Dispatch<LayerSurface, BarKind> for State {
    fn event(
        s: &mut Self,
        role: &LayerSurface,
        e: layer::Event,
        &kind: &BarKind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                role.ack_configure(serial);
                if width > 0 && height > 0 {
                    match kind {
                        BarKind::Top => {
                            s.top_size = Some((width, height));
                            s.top_dirty = true;
                        }
                        BarKind::Bottom => {
                            s.bottom_size = Some((width, height));
                            s.bottom_dirty = true;
                        }
                    }
                }
            }
            layer::Event::Closed => s.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<WlSurface, BarKind> for State {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: <WlSurface as Proxy>::Event,
        _: &BarKind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: LayerShell);
delegate_noop!(State: ignore WlShm);
