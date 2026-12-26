// SPDX-License-Identifier: MIT
//! The bars on the phone's screen, as layers over the windows. The layers take
//! their room from the window in front, and are there only when it has none of
//! its own (`front.rs`).

use crate::{
    draw::{draw_nav_bar, draw_status_bar, draw_volume, hit_nav, NavKey, BOTTOM_HEIGHT, TOP_HEIGHT, VOLUME_HEIGHT},
    front::{app_folders, bars, is_installed, Bars, START},
    status::{read_status, Status},
    volume::{Listener, Volume},
};
use std::{
    collections::HashMap,
    error::Error,
    fs::File,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd},
        unix::fs::FileExt,
    },
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use wayland_client::{
    backend::ObjectId,
    delegate_noop, event_created_child,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_output::{self, WlOutput},
        wl_pointer::{self, WlPointer},
        wl_region::WlRegion,
        wl_registry::WlRegistry,
        wl_seat::{self, Capability, WlSeat},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
        wl_touch::{self, WlTouch},
    },
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use wayland_protocols_wlr::{
    foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::{self as window, ZwlrForeignToplevelHandleV1 as WindowHandle},
        zwlr_foreign_toplevel_manager_v1::{self as windows, ZwlrForeignToplevelManagerV1 as Windows},
    },
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1 as LayerShell},
        zwlr_layer_surface_v1::{self as layer, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1 as LayerSurface},
    },
};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const VOLUME_TIME: Duration = Duration::from_secs(2);
const BTN_LEFT: u32 = 0x110;
/// `activated` among a window's states.
const ACTIVATED: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Status,
    Navigation,
    Volume,
}
const KINDS: [Kind; 3] = [Kind::Status, Kind::Navigation, Kind::Volume];

#[derive(Clone, Copy, Debug)]
enum Action {
    Panel,
    Nav(NavKey),
}

struct Buffers {
    all: [WlBuffer; 2],
    file: File,
    width: usize,
    height: usize,
}

impl Buffers {
    fn new(shm: &WlShm, qh: &QueueHandle<State>, width: usize, height: usize, turn: u32) -> std::io::Result<Self> {
        let bytes = width * height * 4;
        // SAFETY: a constant name, and a new descriptor owned only by `file`.
        let file = unsafe {
            let fd = libc::memfd_create(c"azulejo-chrome".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            File::from_raw_fd(fd)
        };
        file.set_len(bytes as u64 * 2)?;
        let pool = shm.create_pool(file.as_fd(), (bytes * 2) as i32, qh, ());
        let all = [0, 1].map(|i| {
            pool.create_buffer((i * bytes) as i32, width as i32, height as i32, (width * 4) as i32, Format::Argb8888, qh, (turn, i))
        });
        pool.destroy();
        Ok(Self { all, file, width, height })
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        self.all.iter().for_each(WlBuffer::destroy);
    }
}

/// One bar while it is there.
struct Bar {
    turn: u32,
    surface: WlSurface,
    role: LayerSurface,
    buffers: Option<Buffers>,
}

impl Bar {
    fn new(compositor: &WlCompositor, shell: &LayerShell, qh: &QueueHandle<State>, kind: Kind, turn: u32) -> Self {
        let surface = compositor.create_surface(qh, ());
        let (name, layer, edge, height, zone) = match kind {
            Kind::Status => ("azulejo-status-bar", Layer::Top, Anchor::Top, TOP_HEIGHT, TOP_HEIGHT as i32),
            Kind::Navigation => ("azulejo-nav-bar", Layer::Top, Anchor::Bottom, BOTTOM_HEIGHT, BOTTOM_HEIGHT as i32),
            Kind::Volume => ("azulejo-volume", Layer::Overlay, Anchor::Top, VOLUME_HEIGHT, 0),
        };
        let role = shell.get_layer_surface(&surface, None, layer, name.into(), qh, turn);
        role.set_anchor(edge | Anchor::Left | Anchor::Right);
        role.set_size(0, height);
        role.set_exclusive_zone(zone);
        role.set_keyboard_interactivity(KeyboardInteractivity::None);
        if kind == Kind::Volume {
            // Touches go to the app under it.
            let nothing = compositor.create_region(qh, ());
            surface.set_input_region(Some(&nothing));
            nothing.destroy();
        }
        surface.commit();
        Self { turn, surface, role, buffers: None }
    }

    /// Whether it went onto the screen; if not, once a buffer is free again.
    fn draw(
        &mut self,
        shm: &WlShm,
        qh: &QueueHandle<State>,
        place: &mut Place,
        scale: i32,
        paint: impl FnOnce(&mut [u32], usize, usize, u32),
    ) -> std::io::Result<bool> {
        let (Some((w, h)), Some(i)) = (place.size, place.busy.iter().position(|b| !b)) else { return Ok(false) };
        let (width, height) = (w as usize * scale as usize, h as usize * scale as usize);
        if self.buffers.as_ref().is_none_or(|b| (b.width, b.height) != (width, height)) {
            self.buffers = Some(Buffers::new(shm, qh, width, height, self.turn)?);
        }
        let buffers = self.buffers.as_ref().expect("just made");
        let mut pixels = vec![0u32; width * height];
        paint(&mut pixels, width, height, scale as u32);
        let raw: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        buffers.file.write_all_at(&raw, (i * raw.len()) as u64)?;
        self.surface.set_buffer_scale(scale);
        self.surface.attach(Some(&buffers.all[i]), 0, 0);
        self.surface.damage_buffer(0, 0, width as i32, height as i32);
        self.surface.commit();
        place.busy[i] = true;
        Ok(true)
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        self.buffers = None;
        self.role.destroy();
        self.surface.destroy();
    }
}

/// What the session says of one bar.
#[derive(Default)]
struct Place {
    size: Option<(u32, u32)>,
    busy: [bool; 2],
    stale: bool,
    closed: bool,
}

#[derive(Default)]
struct Window {
    app: String,
    active: bool,
}

#[derive(Default)]
struct State {
    scale: i32,
    /// By the turn of the bar, which is never used again.
    places: HashMap<u32, Place>,
    windows: HashMap<ObjectId, Window>,
    /// The surfaces that can be touched.
    surfaces: Vec<(ObjectId, Kind, u32)>,
    pressed: Option<NavKey>,
    pressed_changed: bool,
    /// The finger, or the pointer's button: where it went down, and where it is.
    finger: Option<(i32, Kind, f64)>,
    pointer_at: Option<(Kind, f64)>,
    width: u32,
    actions: Vec<Action>,
    touch: Option<WlTouch>,
    pointer: Option<WlPointer>,
}

impl State {
    fn front(&self) -> Option<&str> {
        self.windows.values().find(|w| w.active).map(|w| w.app.as_str())
    }
    fn kind(&self, surface: &WlSurface) -> Option<Kind> {
        let id = surface.id();
        self.surfaces.iter().find(|s| s.0 == id).map(|s| s.1)
    }
    fn press(&mut self, key: Option<NavKey>) {
        self.pressed_changed |= self.pressed != key;
        self.pressed = key;
    }
    fn down(&mut self, id: i32, kind: Kind, x: f64) {
        self.finger = Some((id, kind, x));
        self.moved(id, x);
    }
    fn moved(&mut self, id: i32, x: f64) {
        let Some((down, kind, at)) = &mut self.finger else { return };
        if *down != id {
            return;
        }
        *at = x;
        if *kind == Kind::Navigation {
            let key = hit_nav(x, self.width);
            self.press(key);
        }
    }
    fn up(&mut self, id: i32) {
        let Some((_, kind, x)) = self.finger.take_if(|f| f.0 == id) else { return };
        match kind {
            Kind::Status => self.actions.push(Action::Panel),
            Kind::Navigation => self.actions.extend(hit_nav(x, self.width).map(Action::Nav)),
            Kind::Volume => {}
        }
        self.press(None);
    }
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

fn act(action: Action) {
    thread::spawn(move || match action {
        Action::Panel => run_command("azulejo-shell", &["panel"]),
        Action::Nav(NavKey::Start) => run_command("azulejo-shell", &["home"]),
        Action::Nav(NavKey::Search) => run_command("azulejo-shell", &["search"]),
        // Such a program knows no Back: it goes out of the way.
        Action::Nav(NavKey::Back) => run_command("wlrctl", &["toplevel", "minimize", "state:focused"]) && run_command("azulejo-shell", &["home"]),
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
    // Without it nobody could tell when a bar would be there twice.
    let _windows: Windows = globals.bind(&qh, 1..=3, ())?;

    let mut state = State { scale: 1, ..State::default() };
    queue.roundtrip(&mut state)?;
    queue.roundtrip(&mut state)?;

    let folders = app_folders();
    let mut shown: [Option<Bar>; 3] = Default::default();
    let mut turn = 0;
    let mut front: Option<String> = None;
    let mut wanted = Bars::default();
    let mut status: Status = read_status();
    let mut last_poll = Instant::now();
    let mut keys = Listener::default();
    keys.connect();
    let mut volume: Option<(Volume, Instant)> = None;

    loop {
        if state.front() != front.as_deref() {
            front = state.front().map(String::from);
            let next = bars(front.as_deref(), |id| is_installed(&folders, id));
            if next != wanted {
                println!("azulejo-chrome: status bar {}, navigation bar {}", next.status, next.navigation);
            }
            wanted = next;
        }
        let mut stale = [false, std::mem::take(&mut state.pressed_changed), false];
        if last_poll.elapsed() >= POLL_INTERVAL {
            last_poll = Instant::now();
            keys.connect();
            let next = read_status();
            stale[0] = next != status;
            status = next;
        }
        if let Some(v) = keys.read() {
            volume = Some((v, Instant::now()));
            stale[2] = true;
        }
        volume = volume.filter(|(_, at)| at.elapsed() < VOLUME_TIME);
        let over_app = front.as_deref().is_some_and(|f| !f.is_empty() && f != START);

        for (i, kind) in KINDS.into_iter().enumerate() {
            let want = [wanted.status, wanted.navigation, over_app && volume.is_some()][i];
            let closed = shown[i].as_ref().is_some_and(|b| state.places[&b.turn].closed);
            if let Some(gone) = shown[i].take_if(|_| !want || closed) {
                state.places.remove(&gone.turn);
                state.surfaces.retain(|s| s.2 != gone.turn);
                if state.finger.is_some_and(|f| f.1 == kind) {
                    state.finger = None;
                    state.press(None);
                }
            }
            if want && shown[i].is_none() {
                turn += 1;
                let bar = Bar::new(&compositor, &shell, &qh, kind, turn);
                state.places.insert(turn, Place { stale: true, ..Place::default() });
                state.surfaces.push((bar.surface.id(), kind, turn));
                shown[i] = Some(bar);
            }
            let Some(bar) = &mut shown[i] else { continue };
            let (scale, pressed) = (state.scale, state.pressed);
            let place = state.places.get_mut(&bar.turn).expect("one for each bar");
            place.stale |= stale[i];
            if !place.stale {
                continue;
            }
            let drawn = bar.draw(&shm, &qh, place, scale, |buf, w, h, scale| match kind {
                Kind::Status => draw_status_bar(buf, w, h, scale, &status),
                Kind::Navigation => draw_nav_bar(buf, w, h, scale, pressed),
                Kind::Volume => draw_volume(buf, w, h, scale, volume.map_or(0, |v| v.0.percent)),
            })?;
            place.stale = !drawn;
            if let (true, Kind::Navigation, Some((w, _))) = (drawn, kind, place.size) {
                state.width = w;
            }
        }
        state.actions.drain(..).for_each(act);

        connection.flush()?;
        if queue.dispatch_pending(&mut state)? > 0 {
            continue;
        }
        if let Some(read) = queue.prepare_read() {
            let mut wait = POLL_INTERVAL.saturating_sub(last_poll.elapsed());
            if let Some((_, at)) = &volume {
                wait = wait.min(VOLUME_TIME.saturating_sub(at.elapsed()));
            }
            let fd = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // A negative one is left out.
            let mut fds = [fd(read.connection_fd().as_raw_fd()), fd(keys.fd().unwrap_or(-1))];
            // SAFETY: two valid entries.
            unsafe { libc::poll(fds.as_mut_ptr(), 2, wait.as_millis() as i32 + 1) };
            if fds[0].revents != 0 {
                match read.read() {
                    Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    r => {
                        r?;
                    }
                }
            }
        }
        queue.dispatch_pending(&mut state)?;
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Windows, ()> for State {
    fn event(s: &mut Self, _: &Windows, e: windows::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let windows::Event::Toplevel { toplevel } = e {
            s.windows.insert(toplevel.id(), Window::default());
        }
    }
    event_created_child!(State, Windows, [windows::EVT_TOPLEVEL_OPCODE => (WindowHandle, ())]);
}

impl Dispatch<WindowHandle, ()> for State {
    fn event(s: &mut Self, handle: &WindowHandle, e: window::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let w = s.windows.entry(handle.id()).or_default();
        match e {
            window::Event::AppId { app_id } => w.app = app_id,
            window::Event::State { state } => {
                w.active = state.chunks_exact(4).any(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) == ACTIVATED);
            }
            window::Event::Closed => {
                s.windows.remove(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(s: &mut Self, _: &WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Scale { factor } = e {
            s.scale = factor.max(1);
            s.places.values_mut().for_each(|p| p.stale = true);
        }
    }
}

impl Dispatch<LayerSurface, u32> for State {
    fn event(s: &mut Self, role: &LayerSurface, e: layer::Event, turn: &u32, _: &Connection, _: &QueueHandle<Self>) {
        match e {
            layer::Event::Configure { serial, width, height } => {
                role.ack_configure(serial);
                if let Some(p) = s.places.get_mut(turn).filter(|_| width > 0 && height > 0) {
                    (p.size, p.stale) = (Some((width, height)), true);
                }
            }
            layer::Event::Closed => {
                if let Some(p) = s.places.get_mut(turn) {
                    p.closed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, (u32, usize)> for State {
    fn event(s: &mut Self, _: &WlBuffer, e: wl_buffer::Event, (turn, i): &(u32, usize), _: &Connection, _: &QueueHandle<Self>) {
        if let (wl_buffer::Event::Release, Some(p)) = (e, s.places.get_mut(turn)) {
            p.busy[*i] = false;
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(s: &mut Self, seat: &WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(has) } = e {
            // What goes says nothing any more, also when another one comes.
            if !has.contains(Capability::Touch) {
                s.touch = None;
            } else if s.touch.is_none() {
                s.touch = Some(seat.get_touch(qh, ()));
            }
            if !has.contains(Capability::Pointer) {
                s.pointer = None;
            } else if s.pointer.is_none() {
                s.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<WlTouch, ()> for State {
    fn event(s: &mut Self, _: &WlTouch, e: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_touch::Event::Down { id, surface, x, .. } => {
                if let Some(kind) = s.kind(&surface) {
                    s.down(id, kind, x);
                }
            }
            wl_touch::Event::Motion { id, x, .. } => s.moved(id, x),
            wl_touch::Event::Up { id, .. } => s.up(id),
            wl_touch::Event::Cancel => {
                s.finger = None;
                s.press(None);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(s: &mut Self, _: &WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        const POINTER: i32 = -1;
        match e {
            wl_pointer::Event::Enter { surface, surface_x, .. } => s.pointer_at = s.kind(&surface).map(|k| (k, surface_x)),
            wl_pointer::Event::Leave { .. } => {
                s.pointer_at = None;
                s.finger = None;
                s.press(None);
            }
            wl_pointer::Event::Motion { surface_x, .. } => {
                if let Some(at) = &mut s.pointer_at {
                    at.1 = surface_x;
                }
                s.moved(POINTER, surface_x);
            }
            wl_pointer::Event::Button { button: BTN_LEFT, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => {
                if let Some((kind, x)) = s.pointer_at {
                    s.down(POINTER, kind, x);
                }
            }
            wl_pointer::Event::Button { button: BTN_LEFT, .. } => s.up(POINTER),
            _ => {}
        }
    }
}

delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlRegion);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: LayerShell);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlSurface);
