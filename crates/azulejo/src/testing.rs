// SPDX-License-Identifier: MIT
//! Drives an app without a screen: real touches at real places, and pictures.
//! One test function per test file: a process has one platform.

use std::{cell::RefCell, collections::VecDeque, path::Path, rc::Rc, sync::{Arc, Mutex}, time::{Duration, Instant}};

use i_slint_backend_testing::{ElementHandle, ElementQuery, ElementRoot};
use slint::{
    platform::{software_renderer::{MinimalSoftwareWindow, RepaintBufferType}, EventLoopProxy, Platform, PointerEventButton, WindowAdapter, WindowEvent},
    ComponentHandle, EventLoopError, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer,
};

type Job = Box<dyn FnOnce() + Send>;
type Queue = Arc<Mutex<VecDeque<Job>>>;

struct Headless { window: Rc<MinimalSoftwareWindow>, start: Instant, queue: Queue }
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
    fn duration_since_start(&self) -> Duration { self.start.elapsed() }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> { Some(Box::new(Proxy(self.queue.clone()))) }
}

pub struct Driver { window: Rc<MinimalSoftwareWindow>, queue: Queue, pixels: RefCell<SharedPixelBuffer<Rgb8Pixel>> }

/// Call first, before the app's window is made. Keeps files in a new folder.
pub fn start(home: &Path) -> Driver {
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME"] {
        std::env::set_var(var, home.join(var));
    }
    let (w, h) = (480, 952);
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let queue = Queue::default();
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), start: Instant::now(), queue: queue.clone() })).expect("one platform per process");
    window.set_size(PhysicalSize::new(w, h));
    Driver { window, queue, pixels: RefCell::new(SharedPixelBuffer::new(w, h)) }
}

impl Driver {
    /// Lets time pass: timers, animations and events from other threads.
    pub fn wait(&self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            while let Some(job) = { let j = self.queue.lock().unwrap().pop_front(); j } { job() }
            slint::platform::update_timers_and_animations();
            self.window.draw_if_needed(|r| {
                let mut p = self.pixels.borrow_mut();
                let w = p.width() as usize;
                r.render(p.make_mut_slice(), w);
            });
            if Instant::now() >= end { break }
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    /// Visible elements with this accessible label.
    pub fn all(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) -> Vec<ElementHandle> {
        ElementQuery::from_root(ui).match_descendants().match_accessible_label(label).find_all().into_iter().filter(|e| {
            let (p, s) = (e.absolute_position(), e.size());
            s.width > 0. && s.height > 0. && p.x + s.width > 1. && p.x < 479. && p.y + s.height > 1. && p.y < 951.
        }).collect()
    }
    pub fn shows(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) -> bool { !self.all(ui, label).is_empty() }

    /// Touches the middle of an element, as a finger would.
    pub fn tap(&self, ui: &(impl ComponentHandle + ElementRoot + 'static), label: &str) {
        let found = self.all(ui, label);
        let e = found.first().unwrap_or_else(|| panic!("nothing on the screen is called {label:?}"));
        let (p, s) = (e.absolute_position(), e.size());
        self.touch(p.x + s.width / 2., p.y + s.height / 2.);
    }
    pub fn touch(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.window.dispatch_event(WindowEvent::PointerMoved { position });
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button });
        self.wait(30);
        self.window.dispatch_event(WindowEvent::PointerReleased { position, button });
        self.window.dispatch_event(WindowEvent::PointerExited);
        self.wait(400);
    }
    pub fn swipe(&self, from: (f32, f32), to: (f32, f32)) {
        let button = PointerEventButton::Left;
        let at = |i: f32| LogicalPosition::new(from.0 + (to.0 - from.0) * i / 8., from.1 + (to.1 - from.1) * i / 8.);
        self.window.dispatch_event(WindowEvent::PointerPressed { position: at(0.), button });
        for i in 1..=8 {
            self.window.dispatch_event(WindowEvent::PointerMoved { position: at(i as f32) });
            self.wait(16);
        }
        self.window.dispatch_event(WindowEvent::PointerReleased { position: at(8.), button });
        self.window.dispatch_event(WindowEvent::PointerExited);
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
