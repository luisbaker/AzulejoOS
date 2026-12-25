// SPDX-License-Identifier: MIT
//! azulejo-recovery, started by hook.sh from the phone's boot memory.
//!   run      the recovery; the exit status says what to do next
//!            10 start the system, 11 restart, 12 fastboot, 13 power off
//!   check    draws the first screen in memory only, to prove that it can
//!   wanted   succeeds while volume up is held
//!   map      loop devices of the system to start: "SYSTEM DATA"; status 3
//!            when our partitions aren't on this phone

#[cfg(target_os = "linux")]
fn main() {
    use azulejo_recovery::{linux, system::Phone};
    let phone = Phone { root: "/".into() };
    let status = match std::env::args().nth(1).as_deref() {
        Some("run") => app::run(phone).unwrap_or_else(|e| { linux::log(&format!("recovery: {e}")); 1 }),
        Some("check") => app::check(phone).unwrap_or_else(|e| { eprintln!("check: {e}"); 1 }),
        Some("wanted") => i32::from(!linux::wanted()),
        Some("map") => match phone.table() {
            None => 3,
            Some(_) => match if phone.installed() { phone.map() } else { Err(std::io::Error::other("no whole system")) } {
                Ok(m) => { println!("{} {}", m.system.display(), m.data.display()); 0 }
                Err(e) => { linux::log(&format!("map: {e}")); 1 }
            },
        },
        _ => { eprintln!("usage: recovery run | check | wanted | map"); 2 }
    };
    std::process::exit(status);
}
#[cfg(not(target_os = "linux"))]
fn main() { eprintln!("The recovery runs on the phone. On a PC, run its tests."); }

#[cfg(target_os = "linux")]
mod app {
    use azulejo_recovery::{linux::{self, Input}, menu::{End, Menu}, new_code, online::Net, server, system::Phone, wireless::Wireless, Screen, Shared};
    use slint::{platform::{software_renderer::{MinimalSoftwareWindow, RepaintBufferType}, Platform, PointerEventButton, WindowAdapter, WindowEvent}, ComponentHandle, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel};
    use std::{rc::Rc, thread, time::{Duration, Instant}};

    struct Phones { window: Rc<MinimalSoftwareWindow>, start: Instant }
    impl Platform for Phones {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> { Ok(self.window.clone()) }
        fn duration_since_start(&self) -> Duration { self.start.elapsed() }
    }

    /// The window, and how much bigger it is than the layout: 480 wide on
    /// every phone.
    fn window(width: usize, height: usize) -> Result<(Rc<MinimalSoftwareWindow>, f32), Box<dyn std::error::Error>> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        slint::platform::set_platform(Box::new(Phones { window: window.clone(), start: Instant::now() }))?;
        let scale = width as f32 / 480.;
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
        window.set_size(PhysicalSize::new(width as u32, height as u32));
        Ok((window, scale))
    }

    pub fn check(phone: Phone) -> Result<i32, Box<dyn std::error::Error>> {
        const SIZE: (usize, usize) = (1440, 3120);
        let (window, _) = window(SIZE.0, SIZE.1)?;
        let ui = Screen::new()?;
        let _menu = Menu::new(ui.clone_strong(), phone, Shared::new(new_code()?), None);
        ui.show()?;
        let mut picture = vec![Rgb8Pixel::default(); SIZE.0 * SIZE.1];
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|r| { r.render(&mut picture, SIZE.0); });
        // The heading's place: white there means its letters were drawn.
        let white = picture[SIZE.0 * 230..SIZE.0 * 400].iter().filter(|p| p.r > 200 && p.g > 200 && p.b > 200).count();
        println!("{white} white points in the heading");
        Ok(i32::from(white < 1000))
    }

    pub fn run(phone: Phone) -> Result<i32, Box<dyn std::error::Error>> {
        let screen = linux::Screen::open()?;
        let (window, scale) = window(screen.width, screen.height)?;

        let shared = Shared::new(new_code()?);
        // Also for the root shell on the cable, where the glass is broken.
        azulejo_recovery::system::write_private("/run/azulejo-code".as_ref(), &format!("{}\n", shared.code))?;
        thread::spawn(|| if let Err(e) = linux::dhcp_server("usb0") { linux::log(&format!("dhcp: {e}")) });
        let (p, s) = (phone.clone(), shared.clone());
        thread::spawn(move || loop {
            match linux::listen("172.16.42.1:80", "usb0").map_err(Into::into).and_then(|l| tiny_http::Server::from_listener(l, None)) {
                Ok(http) => server::serve(http, p.clone(), s.clone(), "172.16.42.1", Duration::from_secs(180)),
                Err(e) => linux::log(&format!("page: {e}")), // the cable's network isn't up yet
            }
            thread::sleep(Duration::from_secs(3));
        });

        let ui = Screen::new()?;
        let net = phone.disk("super").and_then(|d| Wireless::new(d.path)).map(|w| Box::new(w) as Box<dyn Net>);
        let menu = Menu::new(ui.clone_strong(), phone, shared, net);
        ui.show()?;
        let input = linux::input();
        let mut picture = vec![Rgb8Pixel::default(); screen.width * screen.height];
        let mut held = false;
        linux::log("recovery on the screen");
        loop {
            let event = input.recv_timeout(Duration::from_millis(if window.has_active_animations() { 8 } else { 60 }));
            for e in event.into_iter().chain(input.try_iter()) {
                match e {
                    Input::Up => menu.step(-1),
                    Input::Down => menu.step(1),
                    Input::Power => menu.press(),
                    Input::Touch(x, y, down) => {
                        let position = LogicalPosition::new(x * 480., y * screen.height as f32 / scale);
                        let button = PointerEventButton::Left;
                        window.dispatch_event(WindowEvent::PointerMoved { position });
                        if down && !held { window.dispatch_event(WindowEvent::PointerPressed { position, button }) }
                        if !down { window.dispatch_event(WindowEvent::PointerReleased { position, button }); window.dispatch_event(WindowEvent::PointerExited) }
                        held = down;
                    }
                }
            }
            menu.refresh();
            slint::platform::update_timers_and_animations();
            let mut rows = 0..0;
            window.draw_if_needed(|r| {
                let d = r.render(&mut picture, screen.width);
                let (top, size) = (d.bounding_box_origin().y.max(0) as usize, d.bounding_box_size().height as usize);
                rows = top..(top + size).min(screen.height);
            });
            if !rows.is_empty() { screen.show(&picture, rows)? }
            if let Some(end) = menu.ended() {
                return Ok(match end { End::Start => 10, End::Restart => 11, End::Fastboot => 12, End::PowerOff => 13 });
            }
        }
    }
}
