// SPDX-License-Identifier: MIT
//! Drives an app without a screen: real touches at real places, and pictures.
//! One test function per test file: a process has one platform.

use std::{cell::{Cell, RefCell}, collections::VecDeque, path::Path, rc::Rc, sync::{Arc, Mutex}, time::Duration};

use i_slint_backend_testing::{ElementHandle, ElementQuery, ElementRoot};
use slint::{
    platform::{software_renderer::{MinimalSoftwareWindow, RepaintBufferType}, EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent},
    ComponentHandle, EventLoopError, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer,
};

type Job = Box<dyn FnOnce() + Send>;
type Queue = Arc<Mutex<VecDeque<Job>>>;

struct Headless { window: Rc<MinimalSoftwareWindow>, time: Rc<Cell<Duration>>, queue: Queue }
struct Proxy(Queue);
impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> { Ok(()) }
    fn invoke_from_event_loop(&self, job: Job) -> Result<(), EventLoopError> {
        self.0.lock().unwrap().push_back(job);
        Ok(())
    }
}
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> { Ok(self.window.clone()) }
    fn duration_since_start(&self) -> Duration { self.time.get() }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> { Some(Box::new(Proxy(self.queue.clone()))) }
}

pub struct Driver { time: Rc<Cell<Duration>>, window: Rc<MinimalSoftwareWindow>, queue: Queue, pixels: RefCell<SharedPixelBuffer<Rgb8Pixel>> }

/// Call first, before the app's window is made. Keeps files in a new folder.
pub fn start(home: &Path) -> Driver {
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "HOME"] {
        std::env::set_var(var, home.join(var));
    }
    let (w, h) = (480, 992);   // the screen without the status bar
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let (queue, time) = (Queue::default(), Rc::<Cell<Duration>>::default());
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), time: time.clone(), queue: queue.clone() })).expect("one platform per process");
    window.set_size(PhysicalSize::new(w, h));
    Driver { time, window, queue, pixels: RefCell::new(SharedPixelBuffer::new(w, h)) }
}

impl Driver {
    /// The user's settings for the next window, as `{"light":true}`.
    pub fn settings(&self, json: &str) {
        let file = crate::paths::start_settings();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, json).unwrap();
    }

    /// Lets time pass: timers, animations and events from other threads. The
    /// window's own clock goes in steps of 8 ms, however slow this computer is,
    /// so what a motion shows after 40 ms is always the same.
    pub fn wait(&self, ms: u64) {
        for step in 0..=ms.div_ceil(8) {
            if step > 0 {
                std::thread::sleep(Duration::from_millis(8));
                self.time.set(self.time.get() + Duration::from_millis(8));
            }
            while let Some(job) = { let j = self.queue.lock().unwrap().pop_front(); j } { job() }
            slint::platform::update_timers_and_animations();
            self.window.draw_if_needed(|r| {
                let mut p = self.pixels.borrow_mut();
                let w = p.width() as usize;
                r.render(p.make_mut_slice(), w);
            });
        }
    }

    /// Visible elements with this accessible label.
    pub fn all(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) -> Vec<ElementHandle> {
        ElementQuery::from_root(ui).match_descendants().match_accessible_label(label).find_all().into_iter().filter(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            s.width > 0. && s.height > 0. && p.x + s.width > 1. && p.x < 479. && p.y + s.height > 1. && p.y < 991.
        }).collect()
    }
    pub fn shows(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) -> bool { !self.all(ui, label).is_empty() }

    /// Where a text is now, from the left and the top: the innermost element, as
    /// what it stands on may have the same label.
    pub fn place(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) -> (f32, f32) {
        let found = self.all(ui, label);
        let p = found.last().unwrap_or_else(|| panic!("nothing on the screen is called {label:?}")).absolute_position();
        (p.x, p.y)
    }

    /// Touches the middle of what shows of an element, as a finger would, and waits for what follows.
    pub fn tap(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) {
        self.tap_only(ui, label);
        self.wait(400);
    }
    /// The same without waiting, to see how a motion begins.
    pub fn tap_only(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) {
        let found = self.all(ui, label);
        let e = found.first().unwrap_or_else(|| panic!("nothing on the screen is called {label:?}"));
        let (p, s) = (e.absolute_position(), e.size());
        let (x, y) = ((p.x.max(0.) + (p.x + s.width).min(480.)) / 2., p.y + s.height / 2.);
        self.press(x, y);
        self.wait(30);
        self.release(x, y);
    }
    pub fn touch(&self, x: f32, y: f32) {
        self.press(x, y);
        self.wait(30);
        self.release(x, y);
        self.wait(400);
    }
    pub fn press(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.window.dispatch_event(WindowEvent::PointerMoved { position });
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button });
    }
    /// Moves the finger that is down.
    pub fn drag(&self, from: (f32, f32), to: (f32, f32)) {
        for i in 1..=8 {
            let i = i as f32 / 8.;
            self.window.dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(from.0 + (to.0 - from.0) * i, from.1 + (to.1 - from.1) * i) });
            self.wait(16);
        }
    }
    pub fn release(&self, x: f32, y: f32) {
        self.window.dispatch_event(WindowEvent::PointerReleased { position: LogicalPosition::new(x, y), button: PointerEventButton::Left });
        self.window.dispatch_event(WindowEvent::PointerExited);
    }
    pub fn swipe(&self, from: (f32, f32), to: (f32, f32)) {
        self.press(from.0, from.1);
        self.drag(from, to);
        self.release(to.0, to.1);
        self.wait(400);
    }
    pub fn keys(&self, text: &str) {
        for c in text.chars() {
            let text: slint::SharedString = c.into();
            self.window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            self.window.dispatch_event(WindowEvent::KeyReleased { text });
        }
        self.wait(60);
    }
    /// Holds a finger on the middle of an element, as for a menu.
    pub fn hold(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) {
        let e = self.all(ui, label).into_iter().next().unwrap_or_else(|| panic!("nothing on the screen is called {label:?}"));
        let (p, s) = (e.absolute_position(), e.size());
        let (x, y) = (p.x + s.width / 2., p.y + s.height / 2.);
        self.press(x, y);
        self.wait(600);
        self.release(x, y);
        self.wait(300);
    }
    /// Waits for what another thread does.
    #[track_caller]
    pub fn until(&self, what: &str, f: impl Fn() -> bool) {
        for _ in 0..400 {
            self.wait(16);
            if f() { return }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never: {what}");
    }
    /// The phone's Back gesture.
    pub fn back(&self) { self.keys("\u{1b}"); self.wait(350); }

    /// A picture (PPM), when AZULEJO_SHOTS names a folder.
    pub fn shot(&self, name: &str) {
        let Some(dir) = std::env::var_os("AZULEJO_SHOTS") else { return };
        self.window.request_redraw();
        self.wait(20);
        let p = self.pixels.borrow();
        let mut out = format!("P6\n{} {}\n255\n", p.width(), p.height()).into_bytes();
        out.extend(p.as_slice().iter().flat_map(|c| [c.r, c.g, c.b]));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
    }
}
