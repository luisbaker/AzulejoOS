// SPDX-License-Identifier: MIT
//! The whole recovery on a made-up phone: a folder with the same names.
//! One test: a process has one screen.
use std::{cell::RefCell, fs, io::{Cursor, Read, Seek, SeekFrom, Write}, net::TcpStream, path::Path, rc::Rc, time::{Duration, Instant}};

use azulejo_recovery::{gpt::Table, menu::{End, Menu}, online::{Image, Net, Network, Refused}, server, system::{Incoming, Phone}, Screen, Shared, Stage};
use i_slint_backend_testing::ElementHandle;
use sha2::{Digest, Sha256};
use slint::{platform::{software_renderer::{MinimalSoftwareWindow, RepaintBufferType}, Platform, PointerEventButton, WindowAdapter, WindowEvent}, ComponentHandle, LogicalPosition, PhysicalSize, PlatformError, Rgb8Pixel};

const SPACE: u64 = 40 << 30; // sparse
struct Pc(Rc<MinimalSoftwareWindow>, Instant);
impl Platform for Pc {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> { Ok(self.0.clone()) }
    fn duration_since_start(&self) -> Duration { self.1.elapsed() }
}

fn partition(root: &Path, dev: &str, name: &str, bytes: u64, ro: u8) {
    let d = root.join("sys/class/block").join(dev);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("uevent"), format!("DEVNAME={dev}\nPARTNAME={name}\n")).unwrap();
    fs::write(d.join("size"), format!("{}\n", bytes / 512)).unwrap();
    fs::write(d.join("ro"), format!("{ro}\n")).unwrap();
}
fn image(fill: u8, mib: usize) -> Vec<u8> {
    let mut v = vec![fill; mib << 20];
    v[1024..2048].fill(0);
    v[1028..1032].copy_from_slice(&((mib << 8) as u32).to_le_bytes());
    v[1048..1052].copy_from_slice(&2u32.to_le_bytes());
    v[1080..1082].copy_from_slice(&[0x53, 0xef]);
    v[1144..1158].copy_from_slice(b"omamobile-root");
    v
}
fn sum(b: &[u8]) -> String { Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect() }
fn http(port: u16, method: &str, path: &str, headers: &str, body: &[u8]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n", body.len()).unwrap();
    let _ = s.write_all(body);
    let mut r = Vec::new();
    let _ = s.read_to_end(&mut r);
    let r = String::from_utf8_lossy(&r).into_owned();
    (r.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), r.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default())
}

/// A made-up Wi-Fi network.
struct Home { image: Vec<u8>, tries: usize }
impl Net for Home {
    fn networks(&mut self) -> std::io::Result<Vec<Network>> {
        let n = |name: &str, note: &str, password, usable| Network { name: name.into(), note: note.into(), password, usable };
        Ok(vec![n("casa", "WPA2/WPA3, strong", true, true), n("escola", "company sign-in", true, false), n("cafe", "open", false, true)])
    }
    fn join(&mut self, n: &Network, password: &str) -> Result<(), Refused> {
        self.tries += 1;
        assert_eq!(n.name, "casa");
        if password == "Azul 12!" { Ok(()) } else { Err(Refused::WrongPassword) }
    }
    fn image(&mut self) -> std::io::Result<Image> {
        assert_eq!(self.tries, 2);
        Ok(Image { sha256: sum(&self.image), body: Box::new(Cursor::new(self.image.clone())) })
    }
}

#[test]
fn recovery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    partition(root, "sda30", "userdata", SPACE, 0);
    partition(root, "sda5", "efs", 4096, 1);
    fs::create_dir_all(root.join("dev")).unwrap();
    let disk = fs::File::create(root.join("dev/sda30")).unwrap();
    #[cfg(windows)] // sparse, or 40 GB would really be written
    std::process::Command::new("fsutil").args(["sparse", "setflag"]).arg(root.join("dev/sda30")).status().unwrap();
    disk.set_len(SPACE).unwrap();
    fs::write(root.join("dev/sda5"), vec![7; 4096]).unwrap();
    let phone = Phone { root: root.into() };

    // ---- the installer, by itself
    assert!(phone.erases_all());
    for (what, bad) in [("not a system", vec![1; 8192]), ("empty", vec![]), ("another ext4", { let mut i = image(1, 1); i[1144] = b'x'; i })] {
        assert!(Incoming::open(Cursor::new(bad)).is_err(), "{what}");
    }
    assert!(phone.table().is_none(), "looking at a file writes nothing");
    let good = image(0xA1, 9);
    let e = phone.install(Incoming::open(Cursor::new(&good)).unwrap(), &sum(b"x"), |_, _| {}).unwrap_err();
    assert!(e.to_string().contains("checksum"), "{e}");
    assert!(!phone.installed(), "a wrong sum leaves nothing that looks whole");
    let cut = &good[..5 << 20];
    assert!(phone.install(Incoming::open(Cursor::new(cut)).unwrap(), &sum(cut), |_, _| {}).is_err(), "cut off");
    assert!(!phone.installed());

    assert!(!phone.erases_all(), "the space is laid out already: nothing more to erase");

    // ---- the page and the screen, on a phone as new
    disk.set_len(0).unwrap();
    disk.set_len(SPACE).unwrap();
    assert!(phone.erases_all());
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Pc(window.clone(), Instant::now()))).unwrap();
    window.set_size(PhysicalSize::new(480, 1040));
    let shared = Shared::new("123456".into());
    let ui = Screen::new().unwrap();
    let menu = Menu::new(ui.clone_strong(), phone.clone(), shared.clone(), Some(Box::new(Home { image: image(0xC3, 7), tries: 0 })));
    ui.show().unwrap();
    let picture = RefCell::new(vec![Rgb8Pixel::default(); 480 * 1040]);
    let wait = |ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            menu.refresh();
            slint::platform::update_timers_and_animations();
            window.draw_if_needed(|r| { r.render(&mut picture.borrow_mut(), 480); });
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let shot = |name: &str| if let Some(d) = std::env::var_os("AZULEJO_SHOTS") {
        window.request_redraw(); wait(20);
        let mut out = b"P6\n480 1040\n255\n".to_vec();
        out.extend(picture.borrow().iter().flat_map(|c| [c.r, c.g, c.b]));
        fs::create_dir_all(&d).unwrap();
        fs::write(Path::new(&d).join(format!("{name}.ppm")), out).unwrap();
    };
    let tap = |label: &str| {
        let e = ElementHandle::find_by_accessible_label(&ui, label).next().unwrap_or_else(|| panic!("no {label:?} on the screen"));
        let (p, s) = (e.absolute_position(), e.size());
        let (position, button) = (LogicalPosition::new(p.x + s.width / 2., p.y + s.height / 2.), PointerEventButton::Left);
        assert!(position.y > 146. && position.y < 1040., "{label} is off the screen");
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        wait(20);
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        window.dispatch_event(WindowEvent::PointerExited);
        wait(40);
    };
    wait(50);
    shot("1-home");
    assert!(ElementHandle::find_by_accessible_label(&ui, "start AzulejoOS").next().is_none(), "nothing to start yet");
    tap("install over USB");
    assert!(ui.get_text().contains("erases everything") && !ui.get_text().contains("123456"));
    shot("2-install");
    tap("back"); tap("more"); shot("3-more"); tap("information"); shot("4-info"); tap("back");

    let http_server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = http_server.server_addr().to_ip().unwrap().port();
    let host = format!("127.0.0.1:{port}");
    { let (p, s, h) = (phone.clone(), shared.clone(), host.clone()); std::thread::spawn(move || server::serve(http_server, p, s, &h, Duration::from_secs(20))); }
    let with = |code: &str, more: &str| format!("Host: {host}\r\nX-Code: {code}\r\n{more}");
    let ok = with("123456", "");
    assert_eq!(http(port, "GET", "/", &format!("Host: {host}\r\n"), b"").0, 200);
    assert_eq!(http(port, "GET", "/", "Host: evil.example\r\n", b"").0, 403);
    assert_eq!(http(port, "GET", "/api/logs", &with("000000", ""), b"").0, 401);
    assert!(http(port, "GET", "/api/radio", &ok, b"").1.contains("\"efs\""));
    assert_eq!(http(port, "GET", "/api/radio/efs", &ok, b"").1.len(), 4096);
    assert_eq!(http(port, "GET", "/api/radio/userdata", &ok, b"").0, 404, "only the radio's parts");
    let usb = format!("Host: {host}\r\nX-Azulejo-USB: install\r\n");
    let grant = || http(port, "POST", "/api/install-session", &usb, b"");
    assert_eq!(grant().0, 403, "the install screen is closed");
    assert_eq!(http(port, "PUT", "/api/install", &ok, b"").0, 403, "diagnostics cannot install");
    let put = |body: Vec<u8>, s: String, token: &str| {
        let h = format!("Host: {host}\r\nX-Install-Token: {token}\r\nX-Sha256: {s}\r\n");
        std::thread::spawn(move || http(port, "PUT", "/api/install", &h, &body))
    };
    let finish = |t: std::thread::JoinHandle<(u16, String)>| { while !t.is_finished() { wait(20) } wait(40); t.join().unwrap() };

    tap("install over USB");
    assert_eq!(http(port, "POST", "/api/install-session", &format!("Host: {host}\r\n"), b"").0, 403);
    let (status, token) = grant();
    assert_eq!(status, 200);
    assert_eq!(token.len(), 64);
    assert_eq!(http(port, "GET", "/api/radio", &with(&token, ""), b"").0, 401);
    // Said no on the phone.
    let t = put(good.clone(), sum(&good), &token);
    while !matches!(shared.stage(), Stage::Ask { .. }) { wait(10) }
    wait(40);
    shot("5-confirm");
    menu.press(); // Power, on the first choice: no
    let r = finish(t);
    assert_eq!(r.0, 400, "{r:?}");
    assert!(phone.table().is_none(), "refusing does not touch the partition table");
    assert_eq!(finish(put(Vec::new(), sum(&good), &token)).0, 403, "session cannot be reused");
    tap("install over USB");
    let (status, token) = grant();
    assert_eq!(status, 200);
    tap("back");
    assert_eq!(finish(put(Vec::new(), sum(&good), &token)).0, 403, "leaving the install screen revokes the session");
    // Yes.
    tap("install over USB");
    let (status, token) = grant();
    assert_eq!(status, 200);
    let t = put(good.clone(), sum(&good), &token);
    while !matches!(shared.stage(), Stage::Ask { .. }) { wait(10) }
    wait(40);
    menu.step(1); menu.press();
    let r = finish(t);
    assert_eq!(r, (200, "ok".into()));
    shot("6-installed");
    assert!(phone.setup_pending() && !phone.installed());
    assert!(!root.join("run/azulejo-system/etc/omamobile/firstboot.conf").exists());
    let write = |words: &str| for c in words.chars() {
        let key = |label: &str| ElementHandle::find_by_accessible_label(&ui, label).next().is_some();
        if c == ' ' { tap("space"); continue }
        if !key(&c.to_string()) { tap(if c.is_ascii_uppercase() { "ABC" } else if c.is_ascii_lowercase() { "abc" } else { "#+=" }) }
        tap(&c.to_string());
    };
    tap("back");
    tap("set up AzulejoOS");
    write("ana"); tap("done");
    write("2580"); tap("done");
    write("2580"); tap("done");
    tap("Europe/Lisbon");
    let table = phone.table().unwrap();
    assert!(table.ready() && !table.setup_pending() && phone.installed());
    let mut f = fs::File::open(root.join("dev/sda30")).unwrap();
    let mut read = |name: &str, n: usize| { let mut v = vec![0; n]; f.seek(SeekFrom::Start(table.part(name).unwrap().offset())).unwrap(); f.read_exact(&mut v).unwrap(); v };
    assert!(read("system", good.len()) == good, "written whole");
    assert!(read("data", 4096).iter().all(|b| *b == 0));
    let conf = fs::read_to_string(root.join("run/azulejo-system/etc/omamobile/firstboot.conf")).unwrap();
    assert!(conf.contains("USERNAME=ana\n") && conf.contains("PASSWORD_HASH=$6$") && conf.contains("CREDENTIAL=pin\n") && !conf.contains("2580"), "{conf}");

    // ---- an update replaces the system, compressed, and keeps the data
    { let mut w = fs::OpenOptions::new().write(true).open(root.join("dev/sda30")).unwrap(); w.seek(SeekFrom::Start(table.part("data").unwrap().offset())).unwrap(); w.write_all(b"my photos").unwrap(); }
    let new = image(0xB2, 6);
    let small = ruzstd::encoding::compress_to_vec(&new[..], ruzstd::encoding::CompressionLevel::Fastest);
    assert!(!phone.erases_all());
    phone.install(Incoming::open(&small[..]).unwrap(), &sum(&small), |_, _| {}).unwrap();
    assert!(!phone.installed(), "not started before it is ready");
    phone.finish("USERNAME=ana\n").unwrap();
    phone.ready().unwrap();
    assert!(phone.installed() && read("system", new.len()) == new && &read("data", 9) == b"my photos");
    assert_eq!(fs::read(root.join("dev/sda5")).unwrap(), vec![7; 4096], "the radio's parts are untouched");

    // ---- over Wi-Fi, typed on the screen
    let until = |heading: &str| { for _ in 0..200 { if ui.get_heading() == heading { return } wait(20) } panic!("{heading:?} didn't come, but {:?}: {}", ui.get_heading(), ui.get_text()) };
    menu.refresh();
    if ElementHandle::find_by_accessible_label(&ui, "back").next().is_some() { tap("back") }
    tap("install over Wi-Fi");
    for _ in 0..200 { if ElementHandle::find_by_accessible_label(&ui, "casa").next().is_some() { break } wait(20) }
    shot("9-networks");
    tap("escola"); assert!(ui.get_text().contains("sign-in")); tap("networks");
    for _ in 0..200 { if ElementHandle::find_by_accessible_label(&ui, "casa").next().is_some() { break } wait(20) }
    tap("casa"); write("short"); tap("done"); assert!(ui.get_text().contains("at least 8"));
    write("wrongone"); assert_eq!(ui.get_typed(), "********"); tap("show"); assert_eq!(ui.get_typed(), "wrongone"); shot("10-keyboard");
    tap("done");
    for _ in 0..200 { if ui.get_text().contains("wasn't accepted") { break } wait(20) }
    write("Azul 12!"); tap("done"); until("your name");
    write("anaa"); tap("delete"); menu.step(3); menu.press(); until("your PIN"); // from "delete" to "done", by the buttons
    write("2580"); tap("done"); write("2581"); tap("done"); assert!(ui.get_text().contains("weren't the same"));
    write("2580"); tap("done"); write("2580"); tap("done"); until("time"); shot("11-time");
    tap("Europe/Lisbon"); until("install?"); shot("12-replace"); assert!(ui.get_text().contains("Your things stay"));
    tap("yes, install"); until("installed");
    assert!(phone.installed() && read("system", 7 << 20) == image(0xC3, 7) && &read("data", 9) == b"my photos");
    let conf = fs::read_to_string(root.join("run/azulejo-system/etc/omamobile/firstboot.conf")).unwrap();
    assert!(conf.contains("USERNAME=ana\n") && conf.contains("TIMEZONE=Europe/Lisbon"), "{conf}");

    // ---- too big, protected, and starting
    let mut big = image(1, 1); big[1028..1032].copy_from_slice(&(5u32 << 20).to_le_bytes());
    assert!(phone.install(Incoming::open(Cursor::new(big)).unwrap(), "", |_, _| {}).is_err());
    assert!(phone.installed(), "a refused one harms nothing");
    fs::write(root.join("sys/class/block/sda30/ro"), "1\n").unwrap();
    assert!(phone.install(Incoming::open(Cursor::new(&good)).unwrap(), &sum(&good), |_, _| {}).is_err());
    fs::write(root.join("sys/class/block/sda30/ro"), "0\n").unwrap();
    partition(root, "sdb1", "userdata", SPACE, 0);
    assert!(phone.disk("userdata").is_none(), "two of a name: never guess");
    fs::remove_dir_all(root.join("sys/class/block/sdb1")).unwrap();
    tap("back"); shot("8-ready");
    tap("start AzulejoOS");
    assert_eq!(menu.ended(), Some(End::Start));
    let _ = Table::new(SPACE, &mut Cursor::new(vec![1; 99]));
}

#[test]
fn dhcp() {
    let mut q = vec![0; 240];
    q[..3].copy_from_slice(&[1, 1, 6]);
    q[4..8].copy_from_slice(&[9, 8, 7, 6]);
    q[236..240].copy_from_slice(&[99, 130, 83, 99]);
    let ask = |k: u8| { let mut v = q.clone(); v.extend([53, 1, k, 255]); server::dhcp(&v) };
    let a = ask(1).unwrap();
    assert_eq!((a[0], &a[4..8], &a[16..20], a[242]), (2, &[9, 8, 7, 6][..], &[172, 16, 42, 2][..], 2));
    assert_eq!(ask(3).unwrap()[242], 5);
    assert!(ask(7).is_none() && server::dhcp(&q[..100]).is_none());
    q.extend([53, 200, 1]);
    assert!(server::dhcp(&q).is_none(), "a length past the end");
}
