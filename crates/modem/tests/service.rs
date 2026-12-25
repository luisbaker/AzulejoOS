// SPDX-License-Identifier: MIT
//! The whole service against the modem's simulator, one for each SIM.

#![cfg(target_os = "linux")]

use std::{
    env, fs, io::{BufRead, BufReader, Write}, os::unix::{fs::PermissionsExt, net::{UnixDatagram, UnixStream}},
    path::{Path, PathBuf}, process::{Child, Command}, time::{Duration, Instant},
};

use serde_json::{json, Value};

/// Ends with the test, however that ends.
struct Program(Child);
impl Drop for Program {
    fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
}

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = look() { return found }
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Phone { folder: PathBuf }

impl Phone {
    fn path(&self, name: &str) -> PathBuf { self.folder.join(name) }

    fn simulator(&self, name: &str, more: &[&str]) -> Program {
        let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../base/tools/sit-sim");
        let program = Command::new("python3").arg(tool).arg("--ipc").arg(self.path(name)).arg("--router").arg(self.path(&format!("{name}-at")))
            .arg("--transcript").arg(self.path(&format!("{name}.log"))).args(more).spawn().unwrap();
        until("the simulator", || self.path(name).exists().then_some(()));
        Program(program)
    }

    fn service(&self) -> Program {
        let _ = fs::remove_file(self.path("run/state.json"));
        let path = format!("{}:{}", self.path("bin").display(), env::var("PATH").unwrap());
        let program = Command::new(env!("CARGO_BIN_EXE_azulejo-modemd")).env("PATH", path).env("AZULEJO_MODEM_STATE", "none").env("CALLED", self.path("called"))
            .env("AZULEJO_MODEM_LINES", format!("{},{}", self.path("tray").display(), self.path("esim").display()))
            .env("AZULEJO_MODEM_RUN", self.path("run")).env("AZULEJO_MODEM_SAVED", self.path("saved/modem.json")).env("AZULEJO_MODEM_NET", self.path("net")).spawn().unwrap();
        until("ready", || self.state().filter(|s| s["modem"]["sms"] == true && s["modem"]["data"] == true));
        Program(program)
    }

    fn state(&self) -> Option<Value> { serde_json::from_slice(&fs::read(self.path("run/state.json")).ok()?).ok() }
    fn open(&self, asked: Value) -> BufReader<UnixStream> {
        let mut socket = UnixStream::connect(self.path("run/socket")).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        writeln!(socket, "{asked}").unwrap();
        BufReader::new(socket)
    }
    fn ask(&self, asked: Value) -> Value { line(&mut self.open(asked)) }
    fn log(&self, name: &str) -> Vec<Value> { fs::read_to_string(self.path(name)).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect() }
    fn called(&self) -> String { fs::read_to_string(self.path("called")).unwrap_or_default() }
    fn tell_modem(&self, what: &str) { UnixDatagram::unbound().unwrap().send_to(what.as_bytes(), self.path("control")).unwrap(); }
}

fn line(from: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    from.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

#[test]
fn a_day_with_the_phone() {
    let temp = tempfile::tempdir().unwrap();
    let phone = Phone { folder: temp.path().into() };
    for folder in ["bin", "net/rmnet0/statistics"] { fs::create_dir_all(phone.path(folder)).unwrap() }
    for name in ["ip", "ping", "resolvectl"] {
        fs::write(phone.path("bin").join(name), format!("#!/bin/sh\necho {name} \"$@\" >> \"$CALLED\"\n")).unwrap();
        fs::set_permissions(phone.path("bin").join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let control = phone.path("control");
    let _tray = phone.simulator("tray", &["--no-sim"]);
    let _esim = phone.simulator("esim", &["--imsi-plmn", "20801", "--control", control.to_str().unwrap()]);
    let service = phone.service();

    let state = phone.state().unwrap();
    let m = &state["modem"];
    assert_eq!([&m["registration"], &m["network"], &m["tech"], &m["calls_by"], &m["radio"], &state["main"], &state["data"]["sim"]],
        [&json!("home"), &json!("4G"), &json!("LTE"), &json!("volte"), &json!("on"), &json!(1), &json!(1)]);
    until("a route", || phone.called().contains("route replace default dev rmnet0 metric 700").then_some(()));
    until("names", || phone.called().contains("resolvectl dns rmnet0 192.0.2.53 192.0.2.54").then_some(()));
    assert!(phone.called().contains("addr replace 192.0.2.2/32 dev rmnet0"));
    assert!(phone.called().contains("-6 addr replace 2001:db8::2/64 dev rmnet0 nodad") && phone.called().contains("-6 route replace default dev rmnet0"));

    // Out: dialled, answered, a tone, ended.
    let mut listening = phone.open(json!({ "action": "subscribe" }));
    assert_eq!(line(&mut listening)["result"]["subscribed"], true);
    assert_eq!(line(&mut listening)["status"]["calls"], json!([]));
    let call = phone.ask(json!({ "action": "dial", "number": "+1 202 555 0199" }))["result"]["call"].clone();
    let mut wait = |state: &str| loop { let e = line(&mut listening); if e["status"]["calls"][0]["state"] == state { break } };
    wait("active");
    assert_eq!(phone.ask(json!({ "action": "dtmf", "id": call, "keys": "5" }))["ok"], true);
    assert_eq!(phone.ask(json!({ "action": "hangup", "id": call }))["ok"], true);
    wait("terminated");
    phone.ask(json!({ "action": "delete-call", "id": call }));
    assert!(phone.ask(json!({ "action": "dial", "number": "112" }))["error"].as_str().unwrap().contains("Emergency"));

    // In.
    phone.tell_modem("ring");
    wait("ringing-in");
    assert!(!fs::read_to_string(phone.path("run/state.json")).unwrap().contains("555"));
    let call = phone.ask(json!({ "action": "status" }))["result"]["calls"][0].clone();
    assert_eq!(call["number"], "+12025550123");
    phone.ask(json!({ "action": "accept", "id": call["id"] }));
    wait("active");
    phone.tell_modem("remote-hangup");
    wait("terminated");

    // Messages, both ways, and one that's still there after a restart.
    let sent = phone.ask(json!({ "action": "sms-send", "number": "+12025550199", "text": "Olá ".repeat(50), "request_id": "a".repeat(32) }));
    assert_eq!(sent["result"], json!({ "state": "sent", "error": "", "completed": 3 }));
    phone.tell_modem("sms");
    until("a message", || phone.state().filter(|s| s["sms"]["unread"] == 1));
    drop(service);
    let mut service = phone.service();
    let list = phone.ask(json!({ "action": "sms-list" }))["result"].clone();
    assert_eq!((list.as_array().unwrap().len(), &list[0]["text"]), (1, &json!("hello")));
    phone.ask(json!({ "action": "sms-delete", "id": list[0]["id"] }));
    assert_eq!(phone.ask(json!({ "action": "sms-list" }))["result"], json!([]));
    let mode = |name: &str| fs::metadata(phone.path(name)).unwrap().permissions().mode() & 0o777;
    assert_eq!([mode("run/socket"), mode("run/state.json"), mode("saved/texts"), mode(&format!("saved/texts/{}.out", "a".repeat(32)))], [0o660, 0o644, 0o700, 0o600]);

    // Told to stop, it leaves nothing behind, a call neither.
    until("the route again", || (phone.called().matches("-4 route replace").count() == 2).then_some(()));
    phone.tell_modem("ring");
    until("a call", || phone.state().filter(|s| s["calls"][0]["state"] == "ringing-in"));
    assert!(Command::new("kill").arg(service.0.id().to_string()).status().unwrap().success());
    let end = until("the end", || service.0.try_wait().unwrap());
    assert!(end.success() && !phone.path("run/socket").exists() && phone.called().contains("route del default dev rmnet0"));

    let (tray, esim) = (phone.log("tray.log"), phone.log("esim.log"));
    let bad: Vec<&Value> = tray.iter().chain(&esim).filter(|l| !l["violation"].is_null()).collect();
    assert!(bad.is_empty(), "{bad:?}");
    let asked = |log: &[Value], id: u16| log.iter().filter(|l| l["type"] == "req" && l["id"] == id).count();
    assert_eq!([asked(&tray, 0x0740), asked(&esim, 0x0740), asked(&esim, 0x0d00), asked(&esim, 0x0d1d), asked(&esim, 0x0d03)], [2, 0, 1, 1, 2]);
}
