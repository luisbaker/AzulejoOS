// SPDX-License-Identifier: MIT
//! Hermetic Unix socket integration tests for `azulejo-alarmd`.

#![cfg(unix)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use azulejo_alarms::{
    ipc::{now_epoch_s, run_server, ServerConfig},
    rtc::read_wakealarm,
};
use serde_json::{json, Value};

fn wait_for_socket(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(Instant::now() < deadline, "timed out waiting for socket {path:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn request(socket: &Path, payload: &Value) -> Value {
    let mut stream = UnixStream::connect(socket).expect("connect to alarms socket");
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(stream, "{payload}").unwrap();
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).expect("valid JSON reply")
}

#[test]
fn alarms_ipc_set_rtc_fire_snooze_dismiss_and_cancel() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");
    let store_path = tmp.path().join("alarms.json");
    let rtc_path = tmp.path().join("wakealarm");
    fs::write(&rtc_path, "").unwrap();

    let config = ServerConfig {
        run_dir: run_dir.clone(),
        store_path: store_path.clone(),
        rtc_path: rtc_path.clone(),
        tick_interval: Duration::from_millis(40),
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = stop.clone();
    let handle = thread::spawn(move || run_server(config, stop_srv));

    let sock = run_dir.join("socket");
    wait_for_socket(&sock);

    // 1. Initial status shows RTC available and no alarms
    let st = request(&sock, &json!({ "action": "status" }));
    assert_eq!(st["ok"], true);
    assert_eq!(st["result"]["rtc_available"], true);
    assert_eq!(st["result"]["alarms"].as_array().unwrap().len(), 0);

    // 2. Open subscriber stream
    let mut sub = UnixStream::connect(&sock).unwrap();
    sub.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    writeln!(sub, "{}", json!({ "action": "subscribe" })).unwrap();
    let mut reader = BufReader::new(sub);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["ok"], true);
    line.clear();
    reader.read_line(&mut line).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["event"], "status");

    // 3. Schedule a future waking alarm and a non-waking earlier calendar reminder
    let now = now_epoch_s();
    let wake_epoch = now + 3600;
    let cal_epoch = now + 1800;

    let r_cal = request(
        &sock,
        &json!({
            "action": "set",
            "id": "cal-1",
            "owner": "azulejo.calendar",
            "trigger_epoch_s": cal_epoch,
            "label": "Dentist",
            "wake_device": false,
            "snooze_s": 120
        }),
    );
    assert_eq!(r_cal["ok"], true);

    let r_wake = request(
        &sock,
        &json!({
            "action": "set",
            "id": "clk-1",
            "owner": "azulejo.clock",
            "trigger_epoch_s": wake_epoch,
            "label": "Morning",
            "wake_device": true,
            "snooze_s": 300
        }),
    );
    assert_eq!(r_wake["ok"], true);
    assert_eq!(r_wake["result"]["next_wake_epoch_s"], wake_epoch);
    assert_eq!(read_wakealarm(&rtc_path).as_deref(), Some(wake_epoch.to_string().as_str()));

    // 4. Schedule an alarm due immediately (in the past) and wait for subscriber to see it ringing
    let r_due = request(
        &sock,
        &json!({
            "action": "set",
            "id": "due-1",
            "owner": "azulejo.clock",
            "trigger_epoch_s": now.saturating_sub(1),
            "label": "Timer done",
            "wake_device": true,
            "snooze_s": 600
        }),
    );
    assert_eq!(r_due["ok"], true);

    let mut saw_ringing = false;
    for _ in 0..15 {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let evt: Value = serde_json::from_str(&line).unwrap();
        if evt["status"]["ringing"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|a| a["id"] == "due-1"))
        {
            saw_ringing = true;
            break;
        }
    }
    assert!(saw_ringing, "subscriber did not receive ringing alarm event");

    // 5. Snooze the ringing alarm -> moves back to alarms and becomes the earliest wakealarm
    let r_snooze = request(&sock, &json!({ "action": "snooze", "id": "due-1", "snooze_s": 600 }));
    assert_eq!(r_snooze["ok"], true);
    let snoozed_epoch = r_snooze["result"]["alarm"]["trigger_epoch_s"].as_u64().unwrap();
    assert!(snoozed_epoch >= now + 595 && snoozed_epoch <= now + 610);
    assert_eq!(read_wakealarm(&rtc_path).as_deref(), Some(snoozed_epoch.to_string().as_str()));

    // 6. Cancel snoozed alarm -> RTC switches back to clk-1
    let r_cancel = request(&sock, &json!({ "action": "cancel", "id": "due-1" }));
    assert_eq!(r_cancel["ok"], true);
    assert_eq!(read_wakealarm(&rtc_path).as_deref(), Some(wake_epoch.to_string().as_str()));

    // 7. Verify atomic state.json matches
    let read = || -> Value { serde_json::from_str(&fs::read_to_string(run_dir.join("state.json")).unwrap()).unwrap() };
    let mut state_json = read();
    // Written on the service's next round, just after the answer.
    for _ in 0..100 {
        if state_json["next_wake_epoch_s"] == wake_epoch { break }
        std::thread::sleep(std::time::Duration::from_millis(20));
        state_json = read();
    }
    assert_eq!(state_json["next_wake_epoch_s"], wake_epoch);
    assert_eq!(state_json["rtc_available"], true);

    // 8. Stop server and confirm alarms.json persisted on disk
    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap().unwrap();
    assert!(store_path.exists());
}

#[test]
fn alarms_ipc_gracefully_handles_missing_rtc() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");

    let config = ServerConfig {
        run_dir: run_dir.clone(),
        store_path: tmp.path().join("alarms.json"),
        rtc_path: tmp.path().join("missing-rtc-wakealarm"),
        tick_interval: Duration::from_millis(40),
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = stop.clone();
    let handle = thread::spawn(move || run_server(config, stop_srv));

    let sock = run_dir.join("socket");
    wait_for_socket(&sock);

    let st = request(&sock, &json!({ "action": "status" }));
    assert_eq!(st["ok"], true);
    assert_eq!(st["result"]["rtc_available"], false);

    // Scheduling still works cleanly even without RTC hardware
    let future = now_epoch_s() + 1200;
    let set = request(
        &sock,
        &json!({
            "action": "set",
            "id": "no-rtc-1",
            "owner": "azulejo.clock",
            "trigger_epoch_s": future,
            "label": "Test",
            "wake_device": true
        }),
    );
    assert_eq!(set["ok"], true);
    assert_eq!(set["result"]["next_wake_epoch_s"], future);

    // Dismissing a non-ringing alarm returns explicit error
    let bad_dismiss = request(&sock, &json!({ "action": "dismiss", "id": "no-rtc-1" }));
    assert_eq!(bad_dismiss["ok"], false);

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap().unwrap();
}

#[test]
fn an_owner_replaces_its_alarms_and_the_public_file_has_no_labels() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");
    let config = ServerConfig {
        run_dir: run_dir.clone(),
        store_path: tmp.path().join("alarms.json"),
        rtc_path: tmp.path().join("no-rtc"),
        tick_interval: Duration::from_millis(40),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let server = thread::spawn({ let stop = stop.clone(); move || run_server(config, stop) });
    let sock = run_dir.join("socket");
    wait_for_socket(&sock);

    let far = now_epoch_s() + 9000;
    let done = request(&sock, &json!({ "action": "replace", "owner": "app.one", "alarms": [
        { "id": "app.one/a", "trigger_epoch_s": far, "label": "A private matter" },
        { "id": "app.one/b", "label": "Every day", "repeat": { "hour": 7, "minute": 0, "days": [true, true, true, true, true, true, true] } },
    ] }));
    assert_eq!(done["ok"], true, "{done}");
    let status = request(&sock, &json!({ "action": "status" }));
    let alarms = status["result"]["alarms"].as_array().unwrap();
    assert_eq!(alarms.len(), 2);
    assert!(alarms.iter().any(|a| a["label"] == "A private matter"));

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let public = fs::read_to_string(run_dir.join("state.json")).unwrap();
        assert!(!public.contains("private matter"), "{public}");
        if public.contains("app.one/a") { break }
        assert!(Instant::now() < deadline, "the public file never changed");
        thread::sleep(Duration::from_millis(20));
    }

    for bad in [
        json!({ "action": "replace", "owner": "app.one" }),
        json!({ "action": "replace", "alarms": [] }),
        json!({ "action": "replace", "owner": "app.two", "alarms": [{ "id": "x" }] }),
        json!({ "action": "set", "id": "x", "owner": "app.two", "repeat": { "hour": 99, "minute": 0, "days": [true, true, true, true, true, true, true] } }),
        json!({ "action": "set", "id": "x", "owner": "app.two", "repeat": "daily" }),
    ] {
        assert_eq!(request(&sock, &bad)["ok"], false, "{bad}");
    }
    let empty = request(&sock, &json!({ "action": "replace", "owner": "app.one", "alarms": [] }));
    assert_eq!(empty["ok"], true);
    assert_eq!(request(&sock, &json!({ "action": "status" }))["result"]["alarms"], json!([]));
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap().unwrap();
}
