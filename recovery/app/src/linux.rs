// SPDX-License-Identifier: MIT
//! The phone itself: its screen, touch and keys, loop devices, and the cable.

use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::{fd::{AsRawFd, FromRawFd}, unix::fs::{FileExt, OpenOptionsExt}},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

use evdev::{AbsoluteAxisCode as Abs, Device, EventSummary, KeyCode};

use crate::gpt::Part;

fn check(r: libc::c_int) -> io::Result<libc::c_int> { if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) } }

// ---------------------------------------------------------------- the screen
pub struct Screen { file: File, pub width: usize, pub height: usize, stride: usize, bytes: usize }

impl Screen {
    pub fn open() -> io::Result<Self> {
        let read = |f: &str| fs::read_to_string(format!("/sys/class/graphics/fb0/{f}")).map(|s| s.trim().to_string());
        let bad = |w: &str| io::Error::other(format!("fb0: {w}"));
        let number = |s: &str| s.parse::<usize>().map_err(|_| bad("sizes"));
        // The mode is what shows; the virtual size may be taller.
        let mode = read("modes").unwrap_or_default();
        let size = mode.lines().next().and_then(|m| Some(m.split(':').nth(1)?.split(['p', 'i', '-']).next()?.replace('x', ","))).filter(|s| s.contains(','));
        let size = match size { Some(s) => s, None => read("virtual_size")? };
        let (w, h) = size.split_once(',').ok_or_else(|| bad("size"))?;
        let bytes = number(&read("bits_per_pixel")?)? / 8;
        if bytes != 4 && bytes != 2 { return Err(bad("pixel format")) }
        // Keep the kernel's own text off it.
        if let Ok(tty) = OpenOptions::new().read(true).write(true).open("/dev/tty0") {
            const KDSETMODE: libc::c_ulong = 0x4B3A;
            // SAFETY: KDSETMODE takes a plain number.
            unsafe { libc::ioctl(tty.as_raw_fd(), KDSETMODE as _, 1) };
        }
        Ok(Screen { file: OpenOptions::new().write(true).open("/dev/fb0")?, width: number(w)?, height: number(h)?, stride: number(&read("stride")?)?, bytes })
    }
    /// Shows these rows of an RGB picture as wide as the screen.
    pub fn show(&self, picture: &[slint::Rgb8Pixel], rows: std::ops::Range<usize>) -> io::Result<()> {
        let mut line = vec![0; self.stride * rows.len()];
        for (out, y) in line.chunks_mut(self.stride).zip(rows.clone()) {
            for (o, p) in out.chunks_mut(self.bytes).zip(&picture[y * self.width..(y + 1) * self.width]) {
                if self.bytes == 4 { o.copy_from_slice(&[p.b, p.g, p.r, 255]) }
                else { o.copy_from_slice(&(u16::from(p.r >> 3) << 11 | u16::from(p.g >> 2) << 5 | u16::from(p.b >> 3)).to_le_bytes()) }
            }
        }
        self.file.write_all_at(&line, (rows.start * self.stride) as u64)
    }
}

// ------------------------------------------------------------ touch and keys
#[derive(Debug)]
pub enum Input { Up, Down, Power, /** Parts of the screen, 0 to 1, and whether the finger is down. */ Touch(f32, f32, bool) }

pub fn input() -> mpsc::Receiver<Input> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut known = std::collections::HashSet::new();
        loop { // a touch panel may show up late
            for (path, d) in evdev::enumerate() {
                if known.insert(path) {
                    let tx = tx.clone();
                    thread::spawn(move || follow(d, tx));
                }
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
    rx
}

fn follow(mut d: Device, tx: mpsc::Sender<Input>) {
    let axes = d.get_abs_state().ok().filter(|_| d.supported_absolute_axes().is_some_and(|a| a.contains(Abs::ABS_MT_POSITION_X)));
    let part = |a: Abs, v: i32| axes.as_ref().map(|s| &s[a.0 as usize]).map_or(0., |i| (v - i.minimum) as f32 / (i.maximum - i.minimum).max(1) as f32);
    let (mut slot, mut x, mut y, mut down, mut was, mut moved) = (0, 0., 0., false, false, false);
    while let Ok(events) = d.fetch_events() {
        for e in events {
            let sent = match e.destructure() {
                EventSummary::Key(_, KeyCode::KEY_VOLUMEUP, 1) => tx.send(Input::Up),
                EventSummary::Key(_, KeyCode::KEY_VOLUMEDOWN, 1) => tx.send(Input::Down),
                EventSummary::Key(_, KeyCode::KEY_POWER, 1) => tx.send(Input::Power),
                EventSummary::AbsoluteAxis(_, Abs::ABS_MT_SLOT, v) => { slot = v; Ok(()) }
                EventSummary::AbsoluteAxis(_, a, v) if slot == 0 => {
                    match a {
                        Abs::ABS_MT_POSITION_X => { x = part(a, v); moved = true }
                        Abs::ABS_MT_POSITION_Y => { y = part(a, v); moved = true }
                        Abs::ABS_MT_TRACKING_ID => down = v >= 0,
                        _ => {}
                    }
                    Ok(())
                }
                EventSummary::Synchronization(..) if down != was || (down && moved) => { was = down; moved = false; tx.send(Input::Touch(x, y, down)) }
                _ => Ok(()),
            };
            if sent.is_err() { return }
        }
    }
}

/// Volume up held while the phone starts asks for the recovery.
pub fn wanted() -> bool {
    evdev::enumerate().any(|(_, d)| d.get_key_state().is_ok_and(|k| k.contains(KeyCode::KEY_VOLUMEUP)))
}

// -------------------------------------------------------------- loop devices
pub struct Map { pub system: PathBuf, pub data: PathBuf }

#[repr(C)]
struct LoopInfo { device: u64, inode: u64, rdevice: u64, offset: u64, size_limit: u64, number: u32, encrypt_type: u32, encrypt_key_size: u32, flags: u32, file_name: [u8; 64], crypt_name: [u8; 64], encrypt_key: [u8; 32], init: [u64; 2] }
#[repr(C)]
struct LoopConfig { fd: u32, block_size: u32, info: LoopInfo, reserved: [u64; 8] }

fn attach(dev: &Path, part: &Part) -> io::Result<PathBuf> {
    const CTL_GET_FREE: libc::c_ulong = 0x4C82;
    const CONFIGURE: libc::c_ulong = 0x4C0A;
    let back = OpenOptions::new().read(true).write(true).open(dev)?;
    let control = OpenOptions::new().read(true).write(true).open("/dev/loop-control")?;
    for _ in 0..5 {
        // SAFETY: LOOP_CTL_GET_FREE takes no argument.
        let n = check(unsafe { libc::ioctl(control.as_raw_fd(), CTL_GET_FREE as _) })?;
        let path = PathBuf::from(format!("/dev/loop{n}"));
        let lo = OpenOptions::new().read(true).write(true).open(&path)?;
        let info = LoopInfo { device: 0, inode: 0, rdevice: 0, offset: part.offset(), size_limit: part.bytes(), number: 0, encrypt_type: 0, encrypt_key_size: 0, flags: 0, file_name: [0; 64], crypt_name: [0; 64], encrypt_key: [0; 32], init: [0; 2] };
        let config = LoopConfig { fd: back.as_raw_fd() as u32, block_size: 4096, info, reserved: [0; 8] };
        // SAFETY: `config` has the kernel's struct loop_config layout and outlives the call.
        match check(unsafe { libc::ioctl(lo.as_raw_fd(), CONFIGURE as _, &config) }) {
            Ok(_) => return Ok(path),
            Err(e) if e.raw_os_error() == Some(libc::EBUSY) => continue, // someone took it first
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free loop device"))
}
fn detach(dev: &Path) -> io::Result<()> {
    const CLR_FD: libc::c_ulong = 0x4C01;
    let f = File::open(dev)?;
    // SAFETY: LOOP_CLR_FD takes no argument.
    check(unsafe { libc::ioctl(f.as_raw_fd(), CLR_FD as _) }).map(drop)
}
pub fn map(dev: &Path, system: &Part, data: &Part) -> io::Result<Map> {
    let system = attach(dev, system)?;
    match attach(dev, data) {
        Ok(data) => Ok(Map { system, data }),
        Err(e) => { let _ = detach(&system); Err(e) }
    }
}
pub fn unmap(m: &Map) -> io::Result<()> { detach(&m.system).and(detach(&m.data)) }

// ----------------------------------------------------------------- the cable
/// Keeps a socket to one network: with Wi-Fi on, nobody there may reach it.
fn only(socket: &impl AsRawFd, interface: &str) -> io::Result<()> {
    let name = CString::new(interface)?;
    // SAFETY: the option gets a live name and its true size.
    check(unsafe { libc::setsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE, name.as_ptr().cast(), name.as_bytes_with_nul().len() as _) }).map(drop)
}
pub fn listen(address: &str, interface: &str) -> io::Result<std::net::TcpListener> {
    let l = std::net::TcpListener::bind(address)?;
    only(&l, interface)?;
    Ok(l)
}

/// Answers DHCP on the USB network only.
pub fn dhcp_server(interface: &str) -> io::Result<()> {
    // SAFETY: a plain socket, owned by the UdpSocket made from it.
    let socket = unsafe { std::net::UdpSocket::from_raw_fd(check(libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0))?) };
    let on: libc::c_int = 1;
    only(&socket, interface)?;
    // SAFETY: each option gets a live value and its true size.
    unsafe {
        for o in [libc::SO_REUSEADDR, libc::SO_BROADCAST] { check(libc::setsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, o, (&raw const on).cast(), size_of_val(&on) as _))?; }
        let address = libc::sockaddr_in { sin_family: libc::AF_INET as _, sin_port: 67u16.to_be(), sin_addr: libc::in_addr { s_addr: 0 }, sin_zero: [0; 8] };
        check(libc::bind(socket.as_raw_fd(), (&raw const address).cast(), size_of_val(&address) as _))?;
    }
    let mut q = [0; 1500];
    loop {
        let (n, _) = socket.recv_from(&mut q)?;
        if let Some(a) = crate::server::dhcp(&q[..n]) { let _ = socket.send_to(&a, "255.255.255.255:68"); }
    }
}

pub fn log(words: &str) {
    if let Ok(mut k) = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open("/dev/kmsg") { let _ = k.write_all(format!("azulejo: {words}\n").as_bytes()); }
    eprintln!("azulejo: {words}");
}
