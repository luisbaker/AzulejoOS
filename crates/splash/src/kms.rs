// SPDX-License-Identifier: MIT
//! The picture on the bare display, from early in the start until the session
//! asks for it. Letting go keeps the last picture on the glass, held only by
//! our open file, until the windows' first one takes its place.

use crate::{Look, Moment, Splash, SETTLE};
use drm::{
    buffer::{Buffer, DrmFourcc},
    control::{connector, crtc, dumbbuffer::DumbBuffer, framebuffer, ClipRect, Device as Control, ModeTypeFlags, PageFlipFlags},
    Device,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
        unix::{fs::{OpenOptionsExt, PermissionsExt}, net::{UnixListener, UnixStream}},
    },
    path::Path,
    time::Duration,
};

/// Nobody asked for the display in this time: something is wrong, or there is
/// no session yet. The start doesn't depend on us either way.
const LIMIT: Duration = Duration::from_secs(90);
/// The longest wait for the windows' first picture after letting go.
const HOLD: Duration = Duration::from_secs(30);
const FRAME: Duration = Duration::from_millis(16);
const SOCKET: &str = "/run/azulejo-splash.sock";
/// When the picture began, and its look: for `window`, which carries on.
const SHARED: &str = "/run/azulejo-splash";
/// The owner's look, kept where it can be read before their files can.
const KEPT: &str = "/var/lib/azulejo/splash";

/// The time since the phone started, the same for every program.
pub fn now() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the call fills in the timespec it is given.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Waits until one of these can be read, or for the time.
pub fn wait(fds: &[RawFd], time: Duration) {
    let mut polls: Vec<_> = fds.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    // Rounded up, or a wait of less than a millisecond would spin.
    let ms = time.as_micros().div_ceil(1000).min(60_000) as libc::c_int;
    // SAFETY: the pointer and the count are the vector's.
    unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as _, ms) };
}

pub fn shared() -> Option<(Duration, Look)> { parse(&fs::read_to_string(SHARED).ok()?) }
fn parse(s: &str) -> Option<(Duration, Look)> {
    let (ms, look) = s.trim().split_once(' ')?;
    Some((Duration::from_millis(ms.parse().ok()?), Look::from_line(look)?))
}

struct Card(File);
impl AsFd for Card { fn as_fd(&self) -> BorrowedFd<'_> { self.0.as_fd() } }
impl Device for Card {}
impl Control for Card {}

struct Screen {
    card: Card,
    crtc: crtc::Handle,
    buffers: Vec<(DumbBuffer, framebuffer::Handle)>,
    shown: usize,
    /// Changes pictures at the display's own pace. The simple driver of the
    /// first seconds can't, and takes copies of what changed instead.
    flips: bool,
    flipping: bool,
    splash: Splash,
    part: Vec<u32>,
}

impl Screen {
    fn find(look: Look, font: Option<&[u8]>) -> Option<Screen> {
        (0..8).find_map(|n| Screen::open(&format!("/dev/dri/card{n}"), look, font).ok())
    }

    fn open(path: &str, look: Look, font: Option<&[u8]>) -> io::Result<Screen> {
        let card = Card(OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path)?);
        // The first to open a card is its master already; anyone else's is left alone.
        card.acquire_master_lock()?;
        let none = |what: &str| io::Error::other(format!("{path}: {what}"));
        let resources = card.resource_handles()?;
        let connector = resources.connectors().iter().filter_map(|&c| card.get_connector(c, false).ok())
            .find(|c| c.state() == connector::State::Connected && !c.modes().is_empty()).ok_or_else(|| none("no screen"))?;
        let encoder = connector.current_encoder().or(connector.encoders().first().copied()).ok_or_else(|| none("no encoder"))?;
        let encoder = card.get_encoder(encoder)?;
        let crtc = encoder.crtc().or_else(|| resources.filter_crtcs(encoder.possible_crtcs()).first().copied()).ok_or_else(|| none("no output"))?;
        // The mode that is on already needs no change of the display's timing.
        let mode = card.get_crtc(crtc).ok().and_then(|c| c.mode())
            .or_else(|| connector.modes().iter().find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED)).copied())
            .unwrap_or(connector.modes()[0]);
        let (width, height) = mode.size();
        let simple = card.get_driver()?.name().to_string_lossy().contains("simple");
        let mut buffers = Vec::new();
        for _ in 0..if simple { 1 } else { 2 } {
            let mut b = card.create_dumb_buffer((width.into(), height.into()), DrmFourcc::Xrgb8888, 32)?;
            card.map_dumb_buffer(&mut b)?.fill(0);
            let fb = card.add_framebuffer(&b, 24, 32)?;
            buffers.push((b, fb));
        }
        let splash = Splash::new(width.into(), height.into(), look, font);
        let part = vec![0; splash.area.width * splash.area.height];
        let mut screen = Screen { card, crtc, buffers, shown: 0, flips: !simple, flipping: false, splash, part };
        // The new driver's first picture is the moment itself, not black.
        screen.paint(0, &Moment::at(now().saturating_sub(shared().map_or(now(), |s| s.0)), look.still))?;
        screen.card.set_crtc(crtc, Some(screen.buffers[0].1), (0, 0), &[connector.handle()], Some(mode))?;
        println!("{path}: {width}x{height}{}", if simple { ", the simple driver" } else { "" });
        Ok(screen)
    }

    fn paint(&mut self, buffer: usize, moment: &Moment) -> io::Result<()> {
        self.splash.draw(moment, &mut self.part);
        let area = self.splash.area;
        let b = &mut self.buffers[buffer].0;
        let pitch = b.pitch() as usize;
        let mut map = self.card.map_dumb_buffer(b)?;
        for (y, row) in self.part.chunks(area.width).enumerate() {
            let at = (area.y + y) * pitch + area.x * 4;
            for (o, p) in map[at..at + area.width * 4].as_chunks_mut::<4>().0.iter_mut().zip(row) { *o = p.to_le_bytes() }
        }
        Ok(())
    }

    fn show(&mut self, moment: &Moment) -> io::Result<()> {
        self.finish(Duration::from_millis(100));
        if self.flips {
            let next = (self.shown + 1) % self.buffers.len();
            self.paint(next, moment)?;
            match self.card.page_flip(self.crtc, self.buffers[next].1, PageFlipFlags::EVENT, None) {
                Ok(()) => { (self.shown, self.flipping) = (next, true); return Ok(()) }
                Err(e) if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::EOPNOTSUPP)) => {
                    println!("no page flips: {e}");
                    self.flips = false;
                }
                // Still busy with the last one: this moment is skipped.
                Err(e) if e.raw_os_error() == Some(libc::EBUSY) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        self.paint(self.shown, moment)?;
        let a = self.splash.area;
        let clip = ClipRect::new(a.x as u16, a.y as u16, (a.x + a.width) as u16, (a.y + a.height) as u16);
        match self.card.dirty_framebuffer(self.buffers[self.shown].1, &[clip]) {
            // A display that reads the memory all the time has nothing to be told.
            Err(e) if !matches!(e.raw_os_error(), Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL)) => Err(e),
            _ => Ok(()),
        }
    }

    /// Waits for the display to have taken the last picture.
    fn finish(&mut self, longest: Duration) {
        if !self.flipping { return }
        wait(&[self.card.0.as_raw_fd()], longest);
        if self.card.receive_events().is_ok_and(|mut e| e.next().is_some()) { self.flipping = false }
    }

    /// Whether our picture is still the one on the glass.
    fn ours(&self) -> bool {
        self.card.get_crtc(self.crtc).is_ok_and(|c| c.framebuffer().is_some_and(|f| self.buffers.iter().any(|b| b.1 == f)))
    }
}

/// Keeps the kernel's own text off the screen, or lets it back.
fn text(on: bool) {
    const KDSETMODE: libc::c_ulong = 0x4B3A;
    if let Ok(tty) = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open("/dev/tty0") {
        // SAFETY: KDSETMODE takes a plain number.
        unsafe { libc::ioctl(tty.as_raw_fd(), KDSETMODE as _, libc::c_int::from(!on)) };
    }
}

/// The service: draws until `release` asks for the display, or the limit.
pub fn run() -> io::Result<()> {
    let start = now();
    let look = fs::read_to_string(KEPT).ok().and_then(|s| Look::from_line(&s)).unwrap_or_default();
    let font = crate::font();
    fs::write(SHARED, format!("{} {}\n", start.as_millis(), look.line()))?;
    let _ = fs::remove_file(SOCKET);
    let door = UnixListener::bind(SOCKET)?;
    door.set_nonblocking(true)?;
    fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o666))?;
    text(false);

    let mut screen: Option<Screen> = None;
    let mut last = None;
    let mut asked: Option<(UnixStream, Duration, Moment)> = None;
    while now() - start < LIMIT {
        let t = now();
        if asked.is_none() {
            if let Ok((who, _)) = door.accept() { asked = Some((who, t, Moment::at(t - start, look.still))) }
        }
        // Asked just as the real driver came: one more try, so that the glass isn't black.
        let late = asked.as_ref().is_some_and(|(_, since, _)| t - *since > Duration::from_millis(300));
        if screen.is_none() && !late {
            screen = Screen::find(look, font.as_deref());
            last = None;
        }
        let Some(s) = &mut screen else {
            if late { break }
            let pause = Duration::from_millis(50);
            if asked.is_some() { std::thread::sleep(pause) } else { wait(&[door.as_raw_fd()], pause) }
            continue;
        };
        let (moment, quiet) = match &asked {
            None => (Moment::at(t - start, look.still), Moment::quiet(t - start, look.still)),
            Some((_, since, from)) => (from.settle((t - *since).as_secs_f32() / SETTLE.as_secs_f32()), Duration::ZERO),
        };
        if last.as_ref() != Some(&moment) {
            if let Err(e) = s.show(&moment) {
                // The real driver has taken the simple one's place, most likely.
                println!("the display went away: {e}");
                screen = None;
                wait(&[door.as_raw_fd()], Duration::from_millis(20));
                continue;
            }
            last = Some(moment);
        }
        if asked.as_ref().is_some_and(|(_, since, _)| now() - *since >= SETTLE) && last == Some(Moment::rest()) { break }
        let rest = if quiet.is_zero() { FRAME.saturating_sub(now() - t) } else { quiet.min(Duration::from_millis(100)) };
        // While at rest a lost card shows only when asked about.
        if !quiet.is_zero() && !s.ours() { screen = None }
        if asked.is_some() { std::thread::sleep(rest) } else { wait(&[door.as_raw_fd()], rest) }
    }

    let _ = fs::remove_file(SOCKET);
    drop(door);
    let Some((who, ..)) = asked else {
        println!("nobody asked for the display");
        text(true);
        return Ok(());
    };
    if let Some(s) = &mut screen {
        s.finish(Duration::from_millis(100));
        if let Err(e) = s.card.release_master_lock() { println!("letting go: {e}") }
    }
    drop(who); // the answer
    println!("let go after {} ms", (now() - start).as_millis());
    let since = now();
    while screen.as_ref().is_some_and(Screen::ours) && now() - since < HOLD { std::thread::sleep(Duration::from_millis(50)) }
    println!("the windows are there after {} ms more", (now() - since).as_millis());
    keep(look)
}

/// Remembers the owner's look for the next start.
fn keep(old: Look) -> io::Result<()> {
    let new = fs::read_dir("/home")?.flatten().filter_map(|home| {
        // Their file, read as root: a pipe can't hold us up, and it's only so long.
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(home.path().join(".config/azulejo/start.json")).ok()?;
        let mut text = String::new();
        file.metadata().ok()?.is_file().then_some(())?;
        file.take(1 << 20).read_to_string(&mut text).ok()?;
        Look::from_settings(&text)
    }).next();
    match new {
        Some(new) if new != old => {
            fs::create_dir_all(Path::new(KEPT).parent().unwrap())?;
            fs::write(KEPT, new.line() + "\n")
        }
        _ => Ok(()),
    }
}

/// The session's side: returns when the display is free. Never waits long,
/// and not at all without the service.
pub fn release() {
    let Ok(mut door) = UnixStream::connect(SOCKET) else { return };
    let _ = door.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = door.write_all(b"\n");
    let _ = door.read(&mut [0]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_window_carries_on_from_the_same_moment() {
        let look = Look { accent: 0xC24A14, still: true };
        assert_eq!(parse(&format!("2345 {}\n", look.line())), Some((Duration::from_millis(2345), look)));
        assert_eq!(parse("x"), None);
        assert_eq!(parse("12 blue"), None);
    }
}
