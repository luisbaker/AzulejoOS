// SPDX-License-Identifier: MIT
//! The keyboard's place on the phone's screen, and its way to the text boxes.
//!
//! An ordinary window would take the focus from the box one writes in. So this
//! is a layer at the bottom edge that never has the focus: Slint draws into its
//! memory, and what it says goes out through `zwp_input_method_v2` (text) and
//! `zwp_virtual_keyboard_v1` (Backspace, Enter, the arrows). All on one thread.

use crate::layout::{EnterAction, FieldMode};
use slint::{
    platform::{
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, TargetPixel},
        EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent,
    },
    EventLoopError, LogicalPosition, PhysicalSize, PlatformError,
};
use std::{
    cell::RefCell,
    error::Error,
    fs::File,
    io::Write,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::fs::FileExt,
    },
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_keyboard::KeymapFormat,
        wl_output::{self, WlOutput},
        wl_pointer::{self, WlPointer},
        wl_registry::WlRegistry,
        wl_seat::{self, Capability, WlSeat},
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
        wl_touch::{self, WlTouch},
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{ContentHint, ContentPurpose};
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

/// As tall as `KeyboardWindow` in `ui/keyboard.slint`.
const HEIGHT: u32 = 272;
const BTN_LEFT: u32 = 0x110;
/// A box that says something this long after the keyboard was closed was touched again.
const CLOSED_FOR: Duration = Duration::from_millis(500);

/// Keys that aren't text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecialKey {
    BackSpace,
    Return,
    Left,
    Right,
    Up,
    Down,
}

impl SpecialKey {
    /// The kernel's number for it, as in the keymap below.
    fn code(self) -> u32 {
        match self {
            Self::BackSpace => 14,
            Self::Return => 28,
            Self::Up => 103,
            Self::Left => 105,
            Self::Right => 106,
            Self::Down => 108,
        }
    }
}

/// What the box in focus says of itself.
#[derive(Debug, Clone)]
pub struct InputState {
    pub active: bool,
    /// It has just got the focus.
    pub fresh: bool,
    /// Its text around the cursor, and the cursor's byte in it. Most apps never say.
    pub text: Option<(String, usize)>,
    pub field: FieldMode,
    pub enter: EnterAction,
}

#[derive(Debug, Clone)]
pub enum Command {
    Text(String),
    /// Only for a box that says its text: the others don't listen to it.
    Replace { delete_before: u32, text: String },
    Key(SpecialKey),
    /// Out of the way until a box is touched again.
    Hide,
}

type Job = Box<dyn FnOnce() + Send>;
type Listener = Box<dyn Fn(InputState)>;

/// What other threads left to do.
struct Jobs {
    all: Mutex<Vec<Job>>,
    quit: Mutex<bool>,
    wake: File,
}
impl Jobs {
    fn wake(&self) {
        let _ = (&self.wake).write_all(&1u64.to_ne_bytes());
    }
}

struct Proxied(Arc<Jobs>);
impl EventLoopProxy for Proxied {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        *self.0.quit.lock().unwrap() = true;
        self.0.wake();
        Ok(())
    }
    fn invoke_from_event_loop(&self, job: Job) -> Result<(), EventLoopError> {
        self.0.all.lock().unwrap().push(job);
        self.0.wake();
        Ok(())
    }
}

/// One pixel of the shared memory: 0xAARRGGBB.
#[repr(transparent)]
#[derive(Clone, Copy, Default)]
struct Pixel(u32);
impl TargetPixel for Pixel {
    fn blend(&mut self, c: PremultipliedRgbaColor) {
        let left = 255 - c.alpha as u32;
        let mix = |shift: u32, new: u8| (((self.0 >> shift) & 0xff) * left / 255 + new as u32).min(255) << shift;
        self.0 = 0xff00_0000 | mix(16, c.red) | mix(8, c.green) | mix(0, c.blue);
    }
    fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Pixel(0xff00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32)
    }
}

pub struct Board {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
    jobs: Arc<Jobs>,
    commands: RefCell<Vec<Command>>,
    listener: RefCell<Option<Listener>>,
    wayland: RefCell<Option<Wayland>>,
}

struct Host(Rc<Board>);
impl Platform for Host {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.0.start.elapsed()
    }
    fn run_event_loop(&self) -> Result<(), PlatformError> {
        self.0.run().map_err(|e| PlatformError::Other(e.to_string()))
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxied(self.0.jobs.clone())))
    }
}

impl Board {
    /// Before any window is made: from here on Slint draws there. It fails when
    /// the session lacks something, or another keyboard is already in place.
    pub fn start() -> Result<Rc<Self>, Box<dyn Error>> {
        let wayland = Wayland::connect()?;
        // SAFETY: a new descriptor, owned only by `wake`.
        let wake = unsafe {
            let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            if fd < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            File::from_raw_fd(fd)
        };
        let board = Rc::new(Self {
            window: MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer),
            start: Instant::now(),
            jobs: Arc::new(Jobs { all: Default::default(), quit: Default::default(), wake }),
            commands: Default::default(),
            listener: Default::default(),
            wayland: RefCell::new(Some(wayland)),
        });
        slint::platform::set_platform(Box::new(Host(board.clone()))).map_err(|e| e.to_string())?;
        Ok(board)
    }

    pub fn listen(&self, heard: impl Fn(InputState) + 'static) {
        *self.listener.borrow_mut() = Some(Box::new(heard));
    }
    pub fn send(&self, command: Command) {
        self.commands.borrow_mut().push(command);
    }

    fn run(&self) -> Result<(), Box<dyn Error>> {
        let mut w = self.wayland.borrow_mut().take().ok_or("it runs already")?;
        loop {
            if *self.jobs.quit.lock().unwrap() {
                return Ok(());
            }
            let jobs = std::mem::take(&mut *self.jobs.all.lock().unwrap());
            jobs.into_iter().for_each(|job| job());
            slint::platform::update_timers_and_animations();

            if w.state.unavailable {
                return Err("another keyboard has this place".into());
            }
            for said in std::mem::take(&mut w.state.said) {
                w.heard(&said);
                if let Some(heard) = &*self.listener.borrow() {
                    heard(said);
                }
            }
            for event in std::mem::take(&mut w.state.touched) {
                self.window.dispatch_event(event);
            }
            for command in self.commands.take() {
                w.apply(command, self.start.elapsed().as_millis() as u32);
            }
            w.place(&self.window);
            w.draw(&self.window)?;
            w.connection.flush()?;
            if w.queue.dispatch_pending(&mut w.state)? > 0 || !self.commands.borrow().is_empty() {
                continue;
            }
            let wait = if w.shown.is_some() && self.window.has_active_animations() {
                Some(Duration::from_millis(16))
            } else {
                slint::platform::duration_until_next_timer_update()
            };
            w.wait(wait, &self.jobs.wake)?;
            w.queue.dispatch_pending(&mut w.state)?;
        }
    }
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
            let fd = libc::memfd_create(c"azulejo-keyboard".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            File::from_raw_fd(fd)
        };
        file.set_len(bytes as u64 * 2)?;
        let pool = shm.create_pool(file.as_fd(), (bytes * 2) as i32, qh, ());
        let all = [0, 1].map(|i| {
            pool.create_buffer((i * bytes) as i32, width as i32, height as i32, (width * 4) as i32, Format::Xrgb8888, qh, (turn, i))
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

struct Shown {
    surface: WlSurface,
    role: ZwlrLayerSurfaceV1,
    buffers: Option<Buffers>,
}
impl Drop for Shown {
    fn drop(&mut self) {
        self.buffers = None;
        self.role.destroy();
        self.surface.destroy();
    }
}

struct Wayland {
    connection: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    compositor: WlCompositor,
    shm: WlShm,
    shell: ZwlrLayerShellV1,
    method: ZwpInputMethodV2,
    keys: ZwpVirtualKeyboardV1,
    state: State,
    shown: Option<Shown>,
    pixels: Vec<Pixel>,
    /// Closed by the owner, while the box still has the focus.
    closed: Option<Instant>,
    active: bool,
}

impl Wayland {
    fn connect() -> Result<Self, Box<dyn Error>> {
        let connection = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let qh = queue.handle();
        let compositor = globals.bind(&qh, 4..=5, ())?;
        let shm = globals.bind(&qh, 1..=1, ())?;
        let shell = globals.bind(&qh, 1..=4, ())?;
        let _output: WlOutput = globals.bind(&qh, 2..=4, ())?;
        let seat: WlSeat = globals.bind(&qh, 1..=8, ())?;
        let methods: ZwpInputMethodManagerV2 = globals.bind(&qh, 1..=1, ())?;
        let keyboards: ZwpVirtualKeyboardManagerV1 = globals.bind(&qh, 1..=1, ())?;
        let method = methods.get_input_method(&seat, &qh, ());
        let keys = keyboards.create_virtual_keyboard(&seat, &qh, ());
        send_keymap(&keys)?;
        let mut state = State { scale: 1, ..State::default() };
        queue.roundtrip(&mut state)?;
        queue.roundtrip(&mut state)?;
        if state.unavailable {
            return Err("another keyboard has this place".into());
        }
        Ok(Self {
            connection, queue, qh, compositor, shm, shell, method, keys, state,
            shown: None, pixels: Vec::new(), closed: None, active: false,
        })
    }

    fn heard(&mut self, said: &InputState) {
        self.active = said.active;
        if said.fresh || self.closed.is_some_and(|at| at.elapsed() > CLOSED_FOR) {
            self.closed = None;
        }
    }

    fn apply(&mut self, command: Command, now: u32) {
        match command {
            Command::Text(text) => {
                self.method.commit_string(text);
                self.method.commit(self.state.serial);
            }
            Command::Replace { delete_before, text } => {
                self.method.delete_surrounding_text(delete_before, 0);
                self.method.commit_string(text);
                self.method.commit(self.state.serial);
            }
            Command::Key(key) => {
                self.keys.key(now, key.code(), 1);
                self.keys.key(now, key.code(), 0);
            }
            Command::Hide => self.closed = Some(Instant::now()),
        }
    }

    /// There while a box has the focus, and else gone.
    fn place(&mut self, window: &MinimalSoftwareWindow) {
        let wanted = self.active && self.closed.is_none();
        if wanted == self.shown.is_some() {
            return;
        }
        self.state.size = None;
        self.state.finger = None;
        if !wanted {
            window.dispatch_event(WindowEvent::PointerExited);
            self.shown = None;
            return;
        }
        let surface = self.compositor.create_surface(&self.qh, ());
        let role = self.shell.get_layer_surface(&surface, None, Layer::Top, "azulejo-keyboard".into(), &self.qh, ());
        role.set_anchor(Anchor::Bottom | Anchor::Left | Anchor::Right);
        role.set_size(0, HEIGHT);
        role.set_exclusive_zone(HEIGHT as i32);
        role.set_keyboard_interactivity(KeyboardInteractivity::None);
        surface.commit();
        self.state.turn += 1;
        self.state.busy = [false; 2];
        self.shown = Some(Shown { surface, role, buffers: None });
    }

    fn draw(&mut self, window: &MinimalSoftwareWindow) -> std::io::Result<()> {
        let (Some(shown), Some((w, h))) = (&mut self.shown, self.state.size) else { return Ok(()) };
        let scale = self.state.scale;
        let (width, height) = (w as usize * scale as usize, h as usize * scale as usize);
        if self.state.resized {
            self.state.resized = false;
            self.state.stale = true;
            window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale as f32 });
            window.set_size(PhysicalSize::new(width as u32, height as u32));
            if self.pixels.len() != width * height {
                self.pixels = vec![Pixel::default(); width * height];
                window.request_redraw();
            }
        }
        let pixels = &mut self.pixels;
        self.state.stale |= window.draw_if_needed(|r| {
            r.render(pixels, width);
        });
        let (true, Some(i)) = (self.state.stale, self.state.busy.iter().position(|b| !b)) else { return Ok(()) };
        if shown.buffers.as_ref().is_none_or(|b| (b.width, b.height) != (width, height)) {
            shown.buffers = Some(Buffers::new(&self.shm, &self.qh, width, height, self.state.turn)?);
        }
        let buffers = shown.buffers.as_ref().expect("just made");
        let bytes = width * height * 4;
        // SAFETY: `Pixel` is a `u32` and nothing else, and all of them are there.
        let raw = unsafe { std::slice::from_raw_parts(self.pixels.as_ptr().cast::<u8>(), bytes) };
        buffers.file.write_all_at(raw, (i * bytes) as u64)?;
        shown.surface.set_buffer_scale(scale);
        shown.surface.attach(Some(&buffers.all[i]), 0, 0);
        shown.surface.damage_buffer(0, 0, width as i32, height as i32);
        shown.surface.commit();
        self.state.busy[i] = true;
        self.state.stale = false;
        Ok(())
    }

    fn wait(&mut self, most: Option<Duration>, wake: &File) -> Result<(), Box<dyn Error>> {
        let Some(read) = self.queue.prepare_read() else { return Ok(()) };
        let mut fds = [read.connection_fd().as_raw_fd(), wake.as_raw_fd()].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // Rounded up, or it would turn without rest for the last part of a millisecond.
        let ms = most.map_or(-1, |d| d.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32);
        // SAFETY: two valid entries.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
        if fds[1].revents != 0 {
            let _ = std::io::Read::read(&mut &*wake, &mut [0; 8]);
        }
        if fds[0].revents != 0 {
            match read.read() {
                Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                r => {
                    r?;
                }
            }
        }
        Ok(())
    }
}

/// The few keys that aren't text, for the box's own program.
fn send_keymap(keys: &ZwpVirtualKeyboardV1) -> std::io::Result<()> {
    const KEYMAP: &str = concat!(
        "xkb_keymap {\n",
        "xkb_keycodes \"azulejo\" { minimum = 8; maximum = 255;",
        " <BKSP> = 22; <RTRN> = 36; <UP> = 111; <LEFT> = 113; <RGHT> = 114; <DOWN> = 116; };\n",
        "xkb_types \"azulejo\" { type \"ONE_LEVEL\" { modifiers = none; map[none] = Level1; level_name[Level1] = \"Any\"; }; };\n",
        "xkb_compatibility \"azulejo\" { interpret.useModMapMods = AnyLevel; interpret.repeat = False; };\n",
        "xkb_symbols \"azulejo\" {",
        " key <BKSP> { [ BackSpace ] }; key <RTRN> { [ Return ] }; key <UP> { [ Up ] };",
        " key <LEFT> { [ Left ] }; key <RGHT> { [ Right ] }; key <DOWN> { [ Down ] }; };\n",
        "};\n\0"
    );
    // SAFETY: a constant name, and a new descriptor owned only here.
    let fd = unsafe {
        let fd = libc::memfd_create(c"azulejo-keymap".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        OwnedFd::from_raw_fd(fd)
    };
    let mut file = File::from(fd);
    file.write_all(KEYMAP.as_bytes())?;
    keys.keymap(KeymapFormat::XkbV1 as u32, file.as_fd(), KEYMAP.len() as u32);
    Ok(())
}

#[derive(Default)]
struct State {
    // ---- the box
    active: Option<bool>,
    on: bool,
    text: Option<(String, usize)>,
    kind: Option<(ContentHint, ContentPurpose)>,
    serial: u32,
    unavailable: bool,
    said: Vec<InputState>,
    // ---- the screen
    scale: i32,
    size: Option<(u32, u32)>,
    resized: bool,
    /// The memory has something newer than the screen.
    stale: bool,
    busy: [bool; 2],
    /// Goes up with each new surface, so that an old one's buffers aren't taken for new ones.
    turn: u32,
    // ---- fingers
    touched: Vec<WindowEvent>,
    touch: Option<WlTouch>,
    pointer: Option<WlPointer>,
    /// The one that counts, and where it is.
    finger: Option<(i32, LogicalPosition)>,
    at: LogicalPosition,
}

impl State {
    fn press(&mut self, position: LogicalPosition) {
        self.touched.push(WindowEvent::PointerMoved { position });
        self.touched.push(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    }
    fn release(&mut self, position: LogicalPosition) {
        self.touched.push(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        self.touched.push(WindowEvent::PointerExited);
    }
}

fn kind_of(hint: ContentHint, purpose: ContentPurpose) -> (FieldMode, EnterAction) {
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

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwpInputMethodV2, ()> for State {
    fn event(s: &mut Self, _: &ZwpInputMethodV2, event: zwp_input_method_v2::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use zwp_input_method_v2::Event;
        match event {
            Event::Activate => {
                s.active = Some(true);
                (s.text, s.kind) = (None, None);
            }
            Event::Deactivate => s.active = Some(false),
            Event::SurroundingText { text, cursor, .. } => {
                let at = (cursor as usize).min(text.len());
                s.text = Some((text, at));
            }
            Event::ContentType { hint, purpose } => {
                let hint = if let WEnum::Value(h) = hint { h } else { ContentHint::None };
                let purpose = if let WEnum::Value(p) = purpose { p } else { ContentPurpose::Normal };
                s.kind = Some((hint, purpose));
            }
            Event::Done => {
                s.serial = s.serial.wrapping_add(1);
                let fresh = s.active == Some(true);
                if let Some(on) = s.active.take() {
                    s.on = on;
                }
                let (field, enter) = s.kind.map_or((FieldMode::Normal, EnterAction::NewLine), |(h, p)| kind_of(h, p));
                s.said.push(InputState { active: s.on, fresh, text: s.text.clone(), field, enter });
            }
            Event::Unavailable => s.unavailable = true,
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(s: &mut Self, _: &WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Scale { factor } = e {
            s.resized |= s.scale != factor.max(1);
            s.scale = factor.max(1);
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(s: &mut Self, role: &ZwlrLayerSurfaceV1, e: zwlr_layer_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zwlr_layer_surface_v1::Event::Configure { serial, width, height } = e {
            role.ack_configure(serial);
            if width > 0 {
                s.size = Some((width, if height > 0 { height } else { HEIGHT }));
                s.resized = true;
            }
        }
    }
}

impl Dispatch<WlBuffer, (u32, usize)> for State {
    fn event(s: &mut Self, _: &WlBuffer, e: wl_buffer::Event, &(turn, i): &(u32, usize), _: &Connection, _: &QueueHandle<Self>) {
        if matches!(e, wl_buffer::Event::Release) && turn == s.turn {
            s.busy[i] = false;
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
            wl_touch::Event::Down { id, x, y, .. } => {
                // The second thumb comes before the first has gone: that key counts too.
                if let Some((_, at)) = s.finger.take() {
                    s.release(at);
                }
                let at = LogicalPosition::new(x as f32, y as f32);
                s.finger = Some((id, at));
                s.press(at);
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                if let Some((down, at)) = &mut s.finger {
                    if *down == id {
                        *at = LogicalPosition::new(x as f32, y as f32);
                        let position = *at;
                        s.touched.push(WindowEvent::PointerMoved { position });
                    }
                }
            }
            wl_touch::Event::Up { id, .. } => {
                if let Some((_, at)) = s.finger.take_if(|(down, _)| *down == id) {
                    s.release(at);
                }
            }
            wl_touch::Event::Cancel => {
                s.finger = None;
                s.touched.push(WindowEvent::PointerExited);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(s: &mut Self, _: &WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_pointer::Event::Enter { surface_x: x, surface_y: y, .. } | wl_pointer::Event::Motion { surface_x: x, surface_y: y, .. } => {
                s.at = LogicalPosition::new(x as f32, y as f32);
                s.touched.push(WindowEvent::PointerMoved { position: s.at });
            }
            wl_pointer::Event::Leave { .. } => s.touched.push(WindowEvent::PointerExited),
            wl_pointer::Event::Button { button: BTN_LEFT, state: WEnum::Value(state), .. } => {
                let (position, button) = (s.at, PointerEventButton::Left);
                s.touched.push(if state == wl_pointer::ButtonState::Pressed {
                    WindowEvent::PointerPressed { position, button }
                } else {
                    WindowEvent::PointerReleased { position, button }
                });
            }
            _ => {}
        }
    }
}

delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: ZwlrLayerShellV1);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore ZwpInputMethodManagerV2);
delegate_noop!(State: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ignore ZwpVirtualKeyboardV1);
