// SPDX-License-Identifier: MIT
//! The same picture over the windows, from the session's start until the start
//! screen has drawn itself. Touches go through it.

use crate::{kms::{now, shared, wait}, Look, Moment, Splash};
use std::{error::Error, fs::File, os::fd::{AsFd, AsRawFd, FromRawFd}, time::Duration};
use wayland_client::{
    event_created_child,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_buffer::{self, WlBuffer}, wl_callback::{self, WlCallback}, wl_compositor::WlCompositor, wl_output::{self, WlOutput}, wl_region::WlRegion,
        wl_registry::WlRegistry, wl_shm::{Format, WlShm}, wl_shm_pool::WlShmPool, wl_surface::WlSurface},
    delegate_noop, Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols_wlr::{
    foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
        zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager},
    },
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1 as LayerShell},
        zwlr_layer_surface_v1::{self as layer, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1 as LayerSurface},
    },
};

/// The start screen's name among the windows.
const START: &str = "azulejo.start";
const LIMIT: Duration = Duration::from_secs(20);
const FADE: Duration = Duration::from_millis(120);
/// Leave the screen dark while the system takes the display back.
const SHUTDOWN_LIMIT: Duration = Duration::from_secs(2);

#[derive(Default)]
struct State { scale: i32, size: Option<(u32, u32)>, waiting: bool, there: bool, closed: bool, busy: [bool; 2] }

/// Two pictures in memory that the windows' program shares.
struct Pictures { splash: Splash, buffers: [WlBuffer; 2], file: File, part: Vec<u32>, width: usize, height: usize, scale: i32 }

impl Pictures {
    fn new(shm: &WlShm, qh: &QueueHandle<State>, (w, h): (u32, u32), scale: i32, look: crate::Look, font: Option<&[u8]>) -> std::io::Result<Self> {
        let (width, height) = (w as usize * scale as usize, h as usize * scale as usize);
        let bytes = width * height * 4;
        // SAFETY: a plain call with a constant name; the file is ours alone.
        let fd = unsafe { libc::memfd_create(c"azulejo-splash".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 { return Err(std::io::Error::last_os_error()) }
        // SAFETY: just made, and owned by nothing else.
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(bytes as u64 * 2)?;
        let pool = shm.create_pool(file.as_fd(), bytes as i32 * 2, qh, ());
        let buffers = [0, 1].map(|n| pool.create_buffer((n * bytes) as i32, width as i32, height as i32, width as i32 * 4, Format::Argb8888, qh, n));
        pool.destroy();
        let splash = Splash::new(width, height, look, font);
        let part = vec![0; splash.area.width * splash.area.height];
        let new = Pictures { splash, buffers, file, part, width, height, scale };
        for n in 0..2 { new.fill(n, 255)? }
        Ok(new)
    }
    fn write(&self, n: usize, at: usize, pixels: &[u32]) -> std::io::Result<()> {
        use std::os::unix::fs::FileExt;
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        self.file.write_all_at(&bytes, ((n * self.width * self.height + at) * 4) as u64)
    }
    /// All black, this solid.
    fn fill(&self, n: usize, solid: u32) -> std::io::Result<()> {
        let rows = vec![solid << 24; self.width * 64];
        (0..self.height).step_by(64).try_for_each(|y| self.write(n, y * self.width, &rows[..self.width * 64.min(self.height - y)]))
    }
    fn paint(&mut self, n: usize, moment: &Moment, solid: u32) -> std::io::Result<()> {
        self.splash.draw(moment, &mut self.part);
        if solid < 255 {
            self.fill(n, solid)?;
            for p in &mut self.part { *p = fade(*p, solid) }
        }
        let a = self.splash.area;
        (0..a.height).try_for_each(|y| self.write(n, (a.y + y) * self.width + a.x, &self.part[y * a.width..(y + 1) * a.width]))
    }
}

/// Every part of the colour times `solid` of 255, as the windows' program wants it.
fn fade(p: u32, solid: u32) -> u32 { [24, 16, 8, 0].iter().fold(0, |o, s| o | ((p >> s & 255) * solid / 255) << s) }

pub fn run() -> Result<(), Box<dyn Error>> {
    // Without the first part there is nothing to carry on.
    let Some((start, look)) = shared() else { return Ok(()) };
    show(Some(start), look)
}

pub fn shutdown(look: Look) -> Result<(), Box<dyn Error>> {
    show(None, look)
}

fn show(boot: Option<Duration>, look: Look) -> Result<(), Box<dyn Error>> {
    let began = now();
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let qh = queue.handle();
    let compositor: WlCompositor = globals.bind(&qh, 4..=5, ())?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let _output: WlOutput = globals.bind(&qh, 2..=2, ())?;
    let shell: LayerShell = globals.bind(&qh, 1..=4, ())?;
    let _windows: Option<Manager> = if boot.is_some() { Some(globals.bind(&qh, 1..=3, ())?) } else { None };
    let mut state = State { scale: 1, ..State::default() };
    queue.roundtrip(&mut state)?; // the screen's scale

    let surface = compositor.create_surface(&qh, ());
    if boot.is_some() {
        let nothing = compositor.create_region(&qh, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
    }
    let role = shell.get_layer_surface(&surface, None, Layer::Overlay, "azulejo-splash".into(), &qh, ());
    role.set_anchor(Anchor::all());
    role.set_exclusive_zone(-1);
    role.set_keyboard_interactivity(KeyboardInteractivity::None);
    surface.commit();

    let font = crate::font();
    let mut pictures: Option<Pictures> = None;
    let mut last = None;
    let mut fading: Option<Duration> = None;
    let limit = if boot.is_some() { LIMIT } else { SHUTDOWN_LIMIT };
    while !state.closed && now() - began < limit {
        let t = now();
        if state.there && fading.is_none() { fading = Some(t) }
        // Reduced motion fades too: that is what it has in place of the rest.
        let solid = fading.map_or(255, |f| 255 - ((t - f).as_secs_f32() / FADE.as_secs_f32() * 255.0).min(255.0) as u32);
        if solid == 0 { break }
        if let Some(size) = state.size.filter(|_| !state.waiting) {
            if pictures.as_ref().is_none_or(|p| p.scale != state.scale || (p.width, p.height) != (size.0 as usize * p.scale as usize, size.1 as usize * p.scale as usize)) {
                if let Some(old) = pictures.take() { old.buffers.iter().for_each(WlBuffer::destroy) }
                state.busy = [false; 2];
                pictures = Some(Pictures::new(&shm, &qh, size, state.scale, look, font.as_deref())?);
                last = None;
            }
            let p = pictures.as_mut().expect("made above");
            let moment = match boot {
                Some(start) => Moment::at(t.saturating_sub(start), look.still),
                None => Moment::shutdown(t - began, look.still),
            };
            let next = (moment, solid);
            if last.as_ref() != Some(&next) {
                if let Some(n) = state.busy.iter().position(|b| !b) {
                    p.paint(n, &next.0, solid)?;
                    let a = p.splash.area;
                    surface.set_buffer_scale(p.scale);
                    surface.attach(Some(&p.buffers[n]), 0, 0);
                    if solid < 255 || last.is_none() { surface.damage_buffer(0, 0, p.width as i32, p.height as i32) }
                    else { surface.damage_buffer(a.x as i32, a.y as i32, a.width as i32, a.height as i32) }
                    surface.frame(&qh, ());
                    surface.commit();
                    (state.busy[n], state.waiting) = (true, true);
                    last = Some(next);
                }
            }
        }
        connection.flush()?;
        if queue.dispatch_pending(&mut state)? > 0 { continue }
        if let Some(read) = queue.prepare_read() {
            // Until something moves, or the windows' program says something.
            let quiet = match boot {
                Some(start) if fading.is_none() => Moment::quiet(now().saturating_sub(start), look.still),
                None if now() - began >= Duration::from_millis(450) => Duration::from_millis(500),
                _ => Duration::ZERO,
            };
            let idle = if state.waiting || state.size.is_none() { Duration::from_millis(500) } else { quiet.max(Duration::from_millis(8)) };
            let fd = read.connection_fd().as_raw_fd();
            wait(&[fd], idle);
            match read.read() {
                Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                r => { r?; }
            }
        }
        queue.dispatch_pending(&mut state)?;
    }
    role.destroy();
    surface.destroy();
    connection.flush()?;
    if boot.is_some() {
        println!("azulejo-splash: {} after {} ms", if state.there { "the start screen is there" } else { "stopped waiting" }, (now() - began).as_millis());
    }
    Ok(())
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlOutput, ()> for State {
    fn event(s: &mut Self, _: &WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Scale { factor } = e { s.scale = factor.max(1) }
    }
}
impl Dispatch<WlBuffer, usize> for State {
    fn event(s: &mut Self, _: &WlBuffer, e: wl_buffer::Event, n: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e { s.busy[*n] = false }
    }
}
impl Dispatch<WlCallback, ()> for State {
    fn event(s: &mut Self, _: &WlCallback, e: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_callback::Event::Done { .. } = e { s.waiting = false }
    }
}
impl Dispatch<LayerSurface, ()> for State {
    fn event(s: &mut Self, role: &LayerSurface, e: layer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            layer::Event::Configure { serial, width, height } => {
                role.ack_configure(serial);
                if width > 0 && height > 0 { s.size = Some((width, height)) }
            }
            layer::Event::Closed => s.closed = true,
            _ => {}
        }
    }
}
impl Dispatch<Manager, ()> for State {
    fn event(_: &mut Self, _: &Manager, _: manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    event_created_child!(State, Manager, [manager::EVT_TOPLEVEL_OPCODE => (Handle, ())]);
}
impl Dispatch<Handle, ()> for State {
    // A window is listed when it has its first picture.
    fn event(s: &mut Self, _: &Handle, e: handle::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let handle::Event::AppId { app_id } = e { s.there |= app_id == START }
    }
}
delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlRegion);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: LayerShell);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlSurface);

#[cfg(test)]
mod tests {
    #[test]
    fn a_fade_keeps_the_colour_under_its_solidity() {
        assert_eq!(super::fade(0xFF0072CE, 255), 0xFF0072CE);
        assert_eq!(super::fade(0xFFFFFFFF, 128), 0x80808080);
        assert_eq!(super::fade(0xFF0072CE, 0), 0);
    }
}
