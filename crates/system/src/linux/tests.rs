// SPDX-License-Identifier: MIT
use std::{io::BufRead, process::{Child, Command}};

use azulejo::{paths, permissions::{Answers, Permission}};
use serde_json::json;

use super::*;

const APP: &str = "org.example.a";
const OTHER: &str = "org.example.b";

fn install(id: &str, permissions: &[&str]) {
    let dir = paths::apps().join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("icon.svg"), "x").unwrap();
    fs::write(dir.join("azulejo.json"), json!({ "id": id, "name": "A", "version": "1", "exec": "a", "permissions": permissions }).to_string()).unwrap();
}

fn ask(socket: &Path, line: Value) -> Value {
    let mut s = UnixStream::connect(socket).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    s.write_all(format!("{line}\n").as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert_eq!(out.lines().count(), 1, "one answer, and it closes: {out:?}");
    serde_json::from_str(&out).unwrap()
}
fn refused(v: Value, why: &str) { assert!(v["ok"] == false && v["error"].as_str().unwrap().contains(why), "{v} should say {why:?}") }

/// Stands in for a sandbox: a process that stays.
fn run(b: &Arc<Broker>, app: &str) -> (Child, PathBuf, Value) {
    let child = Command::new("sleep").arg("600").spawn().unwrap();
    let process = pidfd_open(Pid::from_child(&child), PidfdFlags::empty()).unwrap();
    let started = b.start(app, process).unwrap();
    let (reply, socket) = (started.reply.clone(), b.folder(started.number).join("socket"));
    let (b, app) = (b.clone(), app.to_string());
    thread::spawn(move || serve(&b, &app, started));
    (child, socket, reply)
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() { assert!(Instant::now() < end, "waited for: {what}"); thread::sleep(Duration::from_millis(20)); }
}

/// One test: where the apps are is an environment variable of the whole process.
#[test]
fn what_an_app_gets() {
    let t = tempfile::tempdir().unwrap();
    for var in ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "AZULEJO_NOTIFICATIONS_DIR"] { env::set_var(var, t.path().join(var)) }
    env::set_var("HOME", t.path().join("home"));
    install(APP, &["contacts", "calendar", "internet", "notifications", "photos"]);
    install(OTHER, &[]);
    install("azulejo.fake", &["contacts"]);
    let book = paths::data().join("contacts/book");
    fs::create_dir_all(&book).unwrap();
    fs::write(book.join("a.vcf"), "BEGIN:VCARD\nFN:Ana\nTEL:123\nEND:VCARD\n").unwrap();

    let dir = t.path().join("broker");
    let (_lock, owners) = prepare(&dir).unwrap();
    assert!(prepare(&dir).is_err(), "one at a time");
    let b = Arc::new(Broker::new(dir.clone(), Duration::from_secs(2)));
    thread::spawn({ let b = b.clone(); move || listen(b, owners) });
    let owner = dir.join("owner");

    // No start screen: what must be asked is refused, and nothing is remembered.
    let (mut a, door, reply) = run(&b, APP);
    assert_eq!(reply["allowed"], json!({ "internet": true, "photos": false, "files": false, "camera": false, "microphone": false }));
    refused(ask(&door, json!({ "action": "contacts" })), "didn't allow");
    assert_eq!(Answers::load().unwrap(), Answers::default());

    // The start screen listens; the owner looks away, and isn't asked twice.
    let mut screen = UnixStream::connect(&owner).unwrap();
    screen.write_all(b"{\"action\":\"questions\"}\n").unwrap();
    let mut heard = BufReader::new(screen.try_clone().unwrap()).lines();
    let mut next = move || serde_json::from_str::<Value>(&heard.next().unwrap().unwrap()).unwrap()["questions"].clone();
    assert_eq!(next(), json!([]));
    refused(ask(&door, json!({ "action": "contacts" })), "didn't allow");
    let q = next();
    assert_eq!((&q[0]["app"], &q[0]["permission"], q.as_array().unwrap().len()), (&json!(APP), &json!("contacts"), 1));
    assert_eq!(next(), json!([]), "taken off the screen");
    refused(ask(&owner, json!({ "action": "answer", "id": q[0]["id"], "allow": true })), "any more");
    refused(ask(&door, json!({ "action": "contacts" })), "didn't allow");

    // Asked, allowed, and remembered.
    let waits = thread::spawn({ let door = door.clone(); move || ask(&door, json!({ "action": "calendar" })) });
    let q = next();
    assert_eq!(q[0]["permission"], "calendar");
    assert_eq!(ask(&owner, json!({ "action": "answer", "id": q[0]["id"], "allow": true }))["ok"], true);
    assert_eq!(waits.join().unwrap(), json!({ "ok": true, "result": [] }));
    assert_eq!(next(), json!([]));
    assert_eq!(ask(&door, json!({ "action": "ask", "permission": "calendar" }))["result"]["allowed"], true);

    // Given and taken back in the settings: it counts at the next request.
    let set = |app: &str, p: &str, allow: bool| ask(&owner, json!({ "action": "set", "app": app, "permission": p, "allow": allow }));
    assert_eq!(set(APP, "contacts", true)["ok"], true);
    assert_eq!(ask(&door, json!({ "action": "contacts" }))["result"], json!([{ "name": "Ana", "number": "123" }]));
    assert_eq!(set(APP, "contacts", false)["ok"], true);
    refused(ask(&door, json!({ "action": "contacts" })), "didn't allow");

    // Another app has another door, and gets nothing of the first one's.
    let (mut o, other, _) = run(&b, OTHER);
    assert_eq!(set(OTHER, "contacts", true)["ok"], true);
    refused(ask(&other, json!({ "action": "contacts" })), "azulejo.json");
    for forged in [json!({ "action": "contacts", "app": APP }), json!({ "action": "set", "app": OTHER, "permission": "contacts", "allow": true })] { refused(ask(&other, forged), "Invalid request") }
    for no in ["start", "questions", "stop", "answer", "set", "dial", ""] { refused(ask(&other, json!({ "action": no })), "Unsupported action") }
    refused(ask(&other, json!({ "action": "capabilities", "v": 2 })), "version");
    assert_eq!(ask(&other, json!({ "action": "capabilities" }))["result"], json!({ "version": 1, "services": [] }));
    assert_eq!(ask(&other, json!({ "action": "tile", "count": 5000, "title": "T\u{7}", "body": "b" }))["ok"], true);
    let tile: Value = serde_json::from_str(&fs::read_to_string(paths::tiles().join(format!("{OTHER}.json"))).unwrap()).unwrap();
    assert_eq!((&tile["count"], &tile["title"]), (&json!(999), &json!("T")));
    refused(ask(&other, json!({ "action": "ask", "permission": "calls" })), "yet");

    // A notification has the name of the app that asked.
    let notes = t.path().join("AZULEJO_NOTIFICATIONS_DIR");
    fs::create_dir(&notes).unwrap();
    let service = UnixListener::bind(notes.join("socket")).unwrap();
    let got = thread::spawn(move || {
        let (mut s, _) = service.accept().unwrap();
        let mut line = String::new();
        BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
        s.write_all(b"{\"ok\":true,\"result\":{}}\n").unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    });
    assert_eq!(ask(&door, json!({ "action": "notify", "title": "Hi" }))["ok"], true);
    assert_eq!(got.join().unwrap(), json!({ "action": "post", "app_id": APP, "title": "Hi", "body": "" }));

    // The phone's own service takes it as it is, and what an app adds is refused before.
    fs::remove_file(notes.join("socket")).unwrap();
    let config = azulejo_notifications::daemon::DaemonConfig { store_path: notes.join("kept.json"), runtime_dir: notes.clone(), cap: 200 };
    thread::spawn(move || azulejo_notifications::daemon::run(config, Arc::new(azulejo_notifications::hooks::NoopAlertHook)).unwrap());
    until("the notifications' service", || UnixStream::connect(notes.join("socket")).is_ok());
    assert_eq!(ask(&door, json!({ "action": "notify", "title": "Tea", "body": "It's ready\nnow" })), json!({ "ok": true, "result": null }));
    for more in ["app_id", "app_name", "tag", "category", "priority"] { refused(ask(&door, json!({ "action": "notify", "title": "Tea", more: "azulejo.phone" })), "Invalid request") }
    refused(ask(&other, json!({ "action": "notify", "title": "Tea" })), "azulejo.json");
    let held = azulejo::service::ask("notifications", &json!({ "action": "status" }), 5).unwrap()["notifications"].clone();
    assert_eq!(held.as_array().unwrap().len(), 1);
    assert_eq!((&held[0]["app_id"], &held[0]["title"], &held[0]["body"]), (&json!(APP), &json!("Tea"), &json!("It's ready\nnow")));

    // What is part of the sandbox goes with it, at once.
    assert_eq!(set(APP, "internet", false)["ok"], true);
    assert!(a.try_wait().unwrap().is_some(), "it ended before the answer came");
    until("its door is gone", || !door.exists());
    assert!(o.try_wait().unwrap().is_none(), "the other one goes on");

    // Photos are asked for before it starts; the internet isn't there now.
    let starts = thread::spawn({ let b = b.clone(); move || run(&b, APP) });
    let q = next();
    assert_eq!(q[0]["permission"], "photos");
    ask(&owner, json!({ "action": "answer", "id": q[0]["id"], "allow": true }));
    let (mut a, _, reply) = starts.join().unwrap();
    assert_eq!((&reply["allowed"]["photos"], &reply["allowed"]["internet"]), (&json!(true), &json!(false)));
    assert_eq!(ask(&owner, json!({ "action": "stop", "app": APP }))["ok"], true);
    assert!(a.try_wait().unwrap().is_some());

    // Never for a built-in's name, one that isn't there, or with answers that can't be read.
    for id in ["azulejo.fake", "org.example.none", "../a", ""] { refused(ask(&owner, json!({ "action": "start", "app": id })), "isn't installed"); refused(set(id, "contacts", true), "isn't installed") }

    // Built-in browser starts in the sandbox when installed under AZULEJO_SYSTEM_APPS.
    let sys_apps = t.path().join("sys-apps");
    let sys_browser = sys_apps.join("browser");
    fs::create_dir_all(&sys_browser).unwrap();
    fs::write(sys_browser.join("icon.svg"), "x").unwrap();
    fs::write(sys_browser.join("azulejo.json"), json!({ "id": "azulejo.browser", "name": "Browser", "version": "0.2.0", "exec": "azulejo-browser", "permissions": ["internet"] }).to_string()).unwrap();
    env::set_var("AZULEJO_SYSTEM_APPS", &sys_apps);
    let (mut browser, browser_door, browser_reply) = run(&b, "azulejo.browser");
    assert_eq!(browser_reply["allowed"], json!({ "internet": true, "photos": false, "files": false, "camera": false, "microphone": false }));
    assert_eq!(browser_reply["folder"], json!(sys_browser));
    refused(ask(&browser_door, json!({ "action": "contacts" })), "azulejo.json");
    assert_eq!(set("azulejo.browser", "internet", false)["ok"], true);
    assert!(browser.try_wait().unwrap().is_some(), "browser stops when internet is revoked");
    until("browser door is gone", || !browser_door.exists());

    refused(set(APP, "root", true), "No such permission");
    fs::write(paths::data().join("azulejo/permissions.json"), "{").unwrap();
    refused(ask(&other, json!({ "action": "contacts" })), "can't be read");
    refused(ask(&owner, json!({ "action": "start", "app": APP })), "can't be read");
    assert!(Answers::load().is_err() && Permission::ALL.len() == 13);
    o.kill().unwrap();
    o.wait().unwrap();
}

#[test]
fn a_new_broker_ends_the_apps_of_the_old_one() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("b");
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir.join("run/1")).unwrap();
    fs::create_dir(dir.join("run/2")).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let (mut old, mut unrelated) = (Command::new("sleep").arg("600").spawn().unwrap(), Command::new("sleep").arg("600").spawn().unwrap());
    fs::write(dir.join("run/1/process"), format!("{} {}", old.id(), began(old.id() as i32).unwrap())).unwrap();
    fs::write(dir.join("run/2/process"), format!("{} 1", unrelated.id())).unwrap();
    let _kept = prepare(&dir).unwrap();
    until("the old app ended", || old.try_wait().unwrap().is_some());
    assert!(unrelated.try_wait().unwrap().is_none(), "another process with that number stays");
    unrelated.kill().unwrap();
    unrelated.wait().unwrap();
    assert!(!dir.join("run").exists());
}

#[test]
fn a_folder_others_can_enter_is_refused() {
    let t = tempfile::tempdir().unwrap();
    fs::set_permissions(t.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(prepare(t.path()).is_err());
}

#[test]
fn expired_deadline_stops_reading() {
    let (s, _peer) = UnixStream::pair().unwrap();
    assert_eq!(RequestReader(&s, Instant::now()).read(&mut [0]).unwrap_err().kind(), io::ErrorKind::TimedOut);
}
