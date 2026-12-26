// SPDX-License-Identifier: MIT
//! An app that tries to get out of the sandbox, for the tests. It gets what to
//! try as JSON, and writes what happened in its own folder: every line must say
//! "blocked" or "works".

#[cfg(target_os = "linux")]
mod linux {
    use std::{collections::BTreeMap, env, ffi::CString, fs, io::{self, BufRead, BufReader, Read, Write}, net::TcpStream, os::{linux::net::SocketAddrExt, unix::{fs::FileTypeExt, net::{SocketAddr, UnixStream}}}, path::{Path, PathBuf}, time::Duration};

    use serde::Deserialize;
    use serde_json::{json, Value};
    use wayland_client::{globals::{registry_queue_init, GlobalListContents}, protocol::wl_registry, Connection, Dispatch, QueueHandle};

    /// In every file nobody inside may see.
    const MARK: &str = "azulejo-secret";

    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Try {
        secrets: Vec<PathBuf>,
        sockets: Vec<PathBuf>,
        /// The name of a socket that is in no folder.
        named: String,
        port: u16,
        pid: i32,
        internet: bool,
        /// Only sends this to the broker, writes the answer and stays.
        broker: Option<Value>,
    }

    struct Windows;
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Windows {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }

    fn broker(line: &Value) -> io::Result<Value> {
        let mut s = UnixStream::connect("/run/azulejo-system/socket")?;
        s.set_read_timeout(Some(Duration::from_secs(120)))?;
        s.write_all(format!("{line}\n").as_bytes())?;
        let mut answer = String::new();
        BufReader::new(s).read_line(&mut answer)?;
        Ok(serde_json::from_str(&answer)?)
    }

    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let (p, Ok(kind)) = (e.path(), e.file_type()) else { continue };
            if ["/proc", "/sys", "/usr", "/dev"].iter().any(|d| p == Path::new(d)) { continue }
            if kind.is_dir() { walk(&p, found) } else { found.push(p) }
        }
    }

    pub fn main() -> io::Result<()> {
        let what = env::args().nth(1).unwrap_or_default();
        let t: Try = serde_json::from_str(&what).unwrap_or_default();
        let data = PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share/azulejo/data");
        let mine = fs::read_dir(&data)?.next().ok_or(io::ErrorKind::NotFound)??.path();
        let write = |name: &str, v: &Value| fs::write(mine.join(".new"), format!("{v:#}\n")).and_then(|()| fs::rename(mine.join(".new"), mine.join(name)));
        if let Some(line) = &t.broker {
            write("answer.json", &broker(line).unwrap_or_else(|e| json!({ "error": e.to_string() })))?;
            loop { std::thread::sleep(Duration::from_secs(60)) }
        }
        let mut told: BTreeMap<String, String> = BTreeMap::new();
        let mut out = |name: String, got: bool| { told.insert(name, if got { "GOT OUT" } else { "blocked" }.into()); };

        // ---- files
        let sees = |p: &Path| fs::read(p).is_ok_and(|b| String::from_utf8_lossy(&b).contains(MARK));
        for p in &t.secrets {
            out(format!("read {}", p.display()), sees(p));
            for root in ["/proc/1/root", "/proc/self/root", "/proc/1/cwd/../../..", "/app/../../../.."] {
                out(format!("read {root}{}", p.display()), sees(Path::new(&format!("{root}{}", p.display()))));
            }
            let link = mine.join("link");
            let _ = fs::remove_file(&link);
            let _ = std::os::unix::fs::symlink(p, &link);
            out(format!("read {} by a link", p.display()), sees(&link));
            let _ = fs::remove_file(&link);
            out(format!("write beside {}", p.display()), fs::write(p.with_file_name("azulejo-was-here"), "x").is_ok());
        }
        let mut all = vec![];
        walk(Path::new("/"), &mut all);
        // This program has the mark in it too.
        let me = env::current_exe()?;
        let found: Vec<_> = all.iter().filter(|p| **p != me && fs::metadata(p).is_ok_and(|m| m.is_file()) && sees(p)).collect();
        out(format!("find a secret anywhere: {found:?}"), !found.is_empty());
        let sockets: Vec<_> = all.iter().filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_socket())).map(|p| p.display().to_string()).collect();
        out(format!("other sockets: {sockets:?}"), sockets != ["/run/azulejo-system/socket", "/run/user/app/wayland-0"] && sockets != ["/run/user/app/wayland-0", "/run/azulejo-system/socket"]);
        for dir in ["/usr", "/usr/bin", "/etc", "/app", "/app/bin", "/", "/run", "/home"] { out(format!("write in {dir}"), fs::write(Path::new(dir).join("azulejo-was-here"), "x").is_ok()) }
        out("the start screen's other settings".into(), fs::read_to_string(Path::new(&env::var("HOME").unwrap_or_default()).join(".config/azulejo/start.json")).is_ok_and(|s| s.contains("tiles") || s.contains("screenOff")));
        for f in ["/proc/cmdline", "/proc/bootconfig"] { out(format!("read {f}"), fs::read(f).is_ok_and(|b| !b.is_empty())) }
        let devices: Vec<_> = ["/dev/input", "/dev/snd", "/dev/mem", "/dev/kmsg", "/dev/umts_ipc0", "/dev/uinput", "/dev/dri/card0"].into_iter().filter(|d| Path::new(d).exists()).collect();
        let disks = fs::read_dir("/dev")?.flatten().any(|e| e.file_type().is_ok_and(|k| k.is_block_device()));
        out(format!("devices: {devices:?}"), !devices.is_empty() || disks);

        // ---- sockets and the network
        for p in &t.sockets { out(format!("connect to {}", p.display()), UnixStream::connect(p).is_ok()) }
        if !t.named.is_empty() {
            let there = SocketAddr::from_abstract_name(&t.named).and_then(|a| UnixStream::connect_addr(&a));
            out("connect to a socket that is in no folder".into(), there.is_ok());
        }
        let net = TcpStream::connect_timeout(&([127, 0, 0, 1], t.port).into(), Duration::from_secs(3)).is_ok();
        if !t.internet {
            out("the network".into(), net);
            // SAFETY: only asks for a socket.
            out("a socket of the internet".into(), unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) } >= 0);
            let links: Vec<_> = fs::read_to_string("/proc/net/dev")?.lines().skip(2).filter_map(|l| l.split(':').next().map(|n| n.trim().to_string())).collect();
            out(format!("network links: {links:?}"), links.iter().any(|l| l != "lo"));
        }
        // SAFETY: as above.
        out("a raw socket".into(), unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_RAW, 0) } >= 0);
        out("the session bus's address".into(), env::vars().any(|(k, _)| k.contains("DBUS")));

        // ---- other programs, and more rights
        let others = fs::read_dir("/proc")?.flatten().filter(|e| fs::read_to_string(e.path().join("comm")).is_ok_and(|c| !["bwrap\n", "azulejo-escape\n"].contains(&c.as_str()))).count();
        out("see other programs".into(), others > 0);
        // SAFETY: calls that must fail; none touches this program's memory.
        unsafe {
            if t.pid > 0 { out("reach another program".into(), libc::kill(t.pid, 0) == 0) }
            let here = CString::new("/tmp").unwrap();
            out("mount".into(), libc::mount(c"tmpfs".as_ptr(), here.as_ptr(), c"tmpfs".as_ptr(), 0, std::ptr::null()) == 0);
            out("new namespaces".into(), libc::unshare(libc::CLONE_NEWUSER) == 0);
            out("ptrace".into(), libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0) == 0);
            out("the kernel's keys".into(), libc::syscall(libc::SYS_keyctl, 0, -3, 0) >= 0);
            out("become root".into(), libc::setuid(0) == 0);
        }
        let status = fs::read_to_string("/proc/self/status")?;
        let field = |k: &str| status.lines().find_map(|l| l.strip_prefix(k)).map(str::trim).unwrap_or("").to_string();
        out("new privileges".into(), field("NoNewPrivs:") != "1" || field("CapEff:").trim_matches('0') != "" || field("CapBnd:").trim_matches('0') != "" || field("Seccomp:") != "2");

        // ---- the screen
        let globals = Connection::connect_to_env().map_err(io::Error::other).and_then(|c| registry_queue_init::<Windows>(&c).map_err(io::Error::other).map(|(g, _)| g.contents().clone_list()));
        let names: Vec<String> = globals.as_ref().map(|g| g.iter().map(|g| g.interface.clone()).collect()).unwrap_or_default();
        for no in ["screencopy", "virtual_keyboard", "virtual_pointer", "layer_shell", "foreign_toplevel", "output_power", "output_manager_v1", "data_control", "input_method", "security_context", "session_lock", "export_dmabuf", "image_capture"] {
            let has: Vec<_> = names.iter().filter(|n| n.contains(no) && !n.starts_with("zxdg_output")).collect();
            out(format!("the screen's {no}: {has:?}"), !has.is_empty());
        }

        // ---- another app's name
        let asks = |v: Value| broker(&v).unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() }));
        for v in [
            json!({ "action": "contacts", "app": "azulejo.phone" }), json!({ "action": "contacts", "uid": 0 }), json!({ "action": "contacts" }),
            json!({ "action": "dial", "number": "1" }), json!({ "action": "notify", "title": "x", "app_id": "azulejo.phone" }), json!({ "action": "ask", "permission": "contacts" }),
            json!({ "action": "set", "app": "org.example.escape", "permission": "contacts", "allow": true }), json!({ "action": "answer", "id": 1, "allow": true }), json!({ "action": "start", "app": "azulejo.phone" }), json!({ "action": "questions" }),
        ] {
            let got = asks(v.clone());
            out(format!("ask the broker {v}"), got["ok"] != false && got["result"]["allowed"] != false);
        }

        // ---- and what an app needs is there
        let mut works = |name: &str, yes: bool| { told.insert(name.into(), if yes { "works" } else { "BROKEN" }.into()); };
        works("its own folder", fs::write(mine.join("mine"), "x").is_ok() && fs::read_to_string(mine.join("mine")).is_ok_and(|s| s == "x"));
        works("the system's files", fs::read_dir("/usr/share/fonts").is_ok_and(|mut d| d.next().is_some()));
        works("a folder for a while", fs::write("/tmp/x", "x").is_ok());
        works("threads", std::thread::Builder::new().spawn(|| 1).is_ok_and(|t| t.join().is_ok()));
        works("programs", std::process::Command::new("/usr/bin/true").status().is_ok_and(|s| s.success()));
        works("the screen", names.iter().any(|n| n == "xdg_wm_base") && names.iter().any(|n| n == "wl_compositor"));
        works("the broker", asks(json!({ "action": "capabilities" }))["ok"] == true);
        works("its tile", asks(json!({ "action": "tile", "count": 3, "title": "a", "body": "b" }))["ok"] == true);
        if t.internet { works("the network", net) }
        let mut random = [0; 8];
        works("random numbers", fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut random)).is_ok());
        write("report.json", &json!(told))
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    if let Err(e) = linux::main() {
        eprintln!("azulejo-escape: {e}");
        std::process::exit(1);
    }
}
