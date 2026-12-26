// SPDX-License-Identifier: MIT
//! Hermetic Unix socket integration tests for `azulejo-notifyd`.

#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

struct RunningDaemon(Child);

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(val) = check() {
            return val;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn spawn_daemon(
    runtime_dir: &Path,
    audio_sock: Option<&Path>,
    haptic_sock: Option<&Path>,
) -> RunningDaemon {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_azulejo-notifyd"));
    cmd.env("AZULEJO_NOTIFICATIONS_DIR", runtime_dir);
    if let Some(sock) = audio_sock {
        cmd.env("AZULEJO_AUDIO_SOCKET", sock);
    }
    if let Some(sock) = haptic_sock {
        cmd.env("AZULEJO_HAPTIC_SOCKET", sock);
    }
    let child = cmd.spawn().expect("spawn azulejo-notifyd");
    let sock_path = runtime_dir.join("socket");
    let state_path = runtime_dir.join("state.json");
    wait_until("notifyd socket and state.json", || {
        (UnixStream::connect(&sock_path).is_ok() && state_path.exists()).then_some(())
    });
    RunningDaemon(child)
}

fn open_request(runtime_dir: &Path, req: Value) -> BufReader<UnixStream> {
    let mut stream = UnixStream::connect(runtime_dir.join("socket")).expect("connect notifyd");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    writeln!(stream, "{req}").unwrap();
    BufReader::new(stream)
}

fn read_json_line(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    reader.read_line(&mut line).expect("read reply line");
    serde_json::from_str(&line).expect("parse reply json")
}

fn ask(runtime_dir: &Path, req: Value) -> Value {
    let mut reader = open_request(runtime_dir, req);
    read_json_line(&mut reader)
}

fn read_state(runtime_dir: &Path) -> Value {
    let raw = fs::read_to_string(runtime_dir.join("state.json")).expect("read state.json");
    serde_json::from_str(&raw).expect("parse state.json")
}

#[test]
fn full_notification_lifecycle_subscribe_and_reboot_persistence() {
    let tmp = tempfile::tempdir().unwrap();
    let runtime_dir: PathBuf = tmp.path().join("run");

    // Set up fake audio and haptic hook listeners to verify trigger hooks.
    let audio_sock = tmp.path().join("audio.sock");
    let haptic_sock = tmp.path().join("haptic.sock");
    let audio_listener = UnixListener::bind(&audio_sock).unwrap();
    let haptic_listener = UnixListener::bind(&haptic_sock).unwrap();
    audio_listener.set_nonblocking(true).unwrap();
    haptic_listener.set_nonblocking(true).unwrap();

    let daemon = spawn_daemon(&runtime_dir, Some(&audio_sock), Some(&haptic_sock));

    // Initial status and state.json are empty.
    let status = ask(&runtime_dir, json!({ "action": "status" }));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["unread_total"], 0);
    assert_eq!(status["result"]["quiet_hours"], false);

    // Subscribe to live state snapshots.
    let mut sub = open_request(&runtime_dir, json!({ "action": "subscribe" }));
    let ack = read_json_line(&mut sub);
    assert_eq!(ack["ok"], true);
    assert_eq!(ack["result"]["subscribed"], true);
    let initial_snap = read_json_line(&mut sub);
    assert_eq!(initial_snap["unread_total"], 0);

    // Post a message notification: triggers both audio and haptic hooks.
    let posted = ask(
        &runtime_dir,
        json!({
            "action": "post",
            "app_id": "messages",
            "title": "Luis",
            "body": "On my way",
            "category": "message",
            "priority": "normal",
            "private_on_lock": true,
            "timestamp_s": 1700000100
        }),
    );
    assert_eq!(posted["ok"], true);
    let n1_id = posted["result"]["notification"]["id"].as_u64().unwrap();
    assert_eq!(posted["result"]["alert"]["sound"], true);
    assert_eq!(posted["result"]["alert"]["vibrate"], true);
    assert_eq!(posted["result"]["alert"]["suppressed_by_quiet_hours"], false);

    // Subscriber receives updated snapshot with per-app unread count.
    let snap1 = read_json_line(&mut sub);
    assert_eq!(snap1["unread_total"], 1);
    assert_eq!(snap1["unread_by_app"]["messages"], 1);

    // Verify audio and haptic hook sockets received the trigger events.
    let audio_event = wait_until("audio hook event", || {
        audio_listener.accept().ok().map(|(stream, _)| {
            let mut r = BufReader::new(stream);
            read_json_line(&mut r)
        })
    });
    assert_eq!(audio_event["action"], "play-cue");
    assert_eq!(audio_event["id"], n1_id);

    let haptic_event = wait_until("haptic hook event", || {
        haptic_listener.accept().ok().map(|(stream, _)| {
            let mut r = BufReader::new(stream);
            read_json_line(&mut r)
        })
    });
    assert_eq!(haptic_event["action"], "vibrate");
    assert_eq!(haptic_event["id"], n1_id);

    // Enable quiet hours and verify normal alert is suppressed while alarm breaks through.
    let qh = ask(
        &runtime_dir,
        json!({ "action": "set-quiet-hours", "enabled": true }),
    );
    assert_eq!(qh["ok"], true);
    assert_eq!(qh["result"]["quiet_hours"], true);
    let snap_qh = read_json_line(&mut sub);
    assert_eq!(snap_qh["quiet_hours"], true);

    let suppressed = ask(
        &runtime_dir,
        json!({
            "action": "post",
            "app_id": "mail",
            "title": "Newsletter",
            "body": "Weekly digest",
            "category": "app",
            "priority": "normal"
        }),
    );
    assert_eq!(suppressed["result"]["alert"]["sound"], false);
    assert_eq!(suppressed["result"]["alert"]["vibrate"], false);
    assert_eq!(
        suppressed["result"]["alert"]["suppressed_by_quiet_hours"],
        true
    );
    let _ = read_json_line(&mut sub);

    let alarm = ask(
        &runtime_dir,
        json!({
            "action": "post",
            "app_id": "clock",
            "title": "07:00 Alarm",
            "category": "alarm",
            "priority": "normal"
        }),
    );
    assert_eq!(alarm["result"]["alert"]["sound"], true);
    assert_eq!(alarm["result"]["alert"]["vibrate"], true);
    assert_eq!(alarm["result"]["alert"]["suppressed_by_quiet_hours"], false);
    let snap_alarm = read_json_line(&mut sub);
    assert_eq!(snap_alarm["unread_total"], 3);

    // Mark messages as read.
    let marked = ask(
        &runtime_dir,
        json!({ "action": "mark-read", "app_id": "messages" }),
    );
    assert_eq!(marked["result"]["marked"], 1);
    let snap_read = read_json_line(&mut sub);
    assert_eq!(snap_read["unread_total"], 2);
    assert!(snap_read["unread_by_app"].get("messages").is_none());

    // Restart daemon and verify persistence across reboot.
    drop(sub);
    drop(daemon);
    let _restarted = spawn_daemon(&runtime_dir, None, None);

    let persisted_state = read_state(&runtime_dir);
    assert_eq!(persisted_state["quiet_hours"], true);
    assert_eq!(persisted_state["unread_total"], 2);
    assert_eq!(persisted_state["notifications"].as_array().unwrap().len(), 3);

    // Dismiss one notification and clear the rest.
    let dismissed = ask(&runtime_dir, json!({ "action": "dismiss", "id": n1_id }));
    assert_eq!(dismissed["result"]["dismissed"], true);

    let cleared = ask(&runtime_dir, json!({ "action": "clear" }));
    assert_eq!(cleared["result"]["cleared"], 2);

    let final_state = read_state(&runtime_dir);
    assert_eq!(final_state["unread_total"], 0);
    assert_eq!(final_state["notifications"].as_array().unwrap().len(), 0);

    // Invalid requests return structured error replies.
    let bad = ask(&runtime_dir, json!({ "action": "unknown-verb" }));
    assert_eq!(bad["ok"], false);
    let empty_app = ask(
        &runtime_dir,
        json!({ "action": "post", "app_id": "  ", "title": "Hi" }),
    );
    assert_eq!(empty_app["ok"], false);
}

#[test]
fn tags_limits_private_files_and_a_broken_store() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let dir: PathBuf = tmp.path().join("run");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("notifications.json"), "{\"next_id\": 4, \"notif").unwrap();
    let _daemon = spawn_daemon(&dir, None, None);
    assert!(dir.join("notifications.bad").exists(), "set aside, not lost");

    let post = |tag: &str, title: &str| ask(&dir, json!({ "action": "post", "app_id": "org.example.a", "tag": tag, "title": title, "body": "a secret" }));
    assert_eq!(post("one", "First")["ok"], true);
    assert_eq!(post("one", "Second")["ok"], true);
    assert_eq!(post("two", "Third")["ok"], true);
    let state = ask(&dir, json!({ "action": "status" }))["result"].clone();
    assert_eq!(state["unread_by_app"]["org.example.a"], 2);
    assert_eq!(state["notifications"][1]["title"], "Second");

    let public = fs::read_to_string(dir.join("state.json")).unwrap();
    assert!(!public.contains("secret") && !public.contains("Second"), "{public}");
    let mode = fs::metadata(dir.join("notifications.json")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "what they say is for the service alone");

    let gone = ask(&dir, json!({ "action": "dismiss", "app_id": "org.example.a", "tags": ["one", "none"] }));
    assert_eq!(gone["result"]["count"], 1);
    for bad in [
        json!({ "action": "dismiss" }),
        json!({ "action": "dismiss", "app_id": "org.example.a" }),
        json!({ "action": "post", "app_id": "org.example.a", "title": "x".repeat(500) }),
        json!({ "action": "post", "app_id": "org.example.a", "title": "x", "tag": "a\nb" }),
        json!({ "action": "post", "app_id": "org.example.a", "title": "x", "category": "nonsense" }),
    ] {
        assert_eq!(ask(&dir, bad.clone())["ok"], false, "{bad}");
    }
    assert_eq!(read_state(&dir)["unread_total"], 1);
}
