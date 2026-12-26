// SPDX-License-Identifier: MIT
//! Hermetic Unix socket integration tests for `azulejo-sensord`.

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

use azulejo_sensors::ipc::{run_server, ServerConfig};
use serde_json::{json, Value};

fn wait_for_socket(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(Instant::now() < deadline, "timed out waiting for socket {path:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn request(socket: &Path, payload: &Value) -> Value {
    let mut stream = UnixStream::connect(socket).expect("connect to sensor socket");
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(stream, "{payload}").unwrap();
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).expect("valid JSON reply")
}

#[test]
fn sensors_ipc_status_subscribe_toggles_and_vibrate() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");
    let sys_root = tmp.path().join("sys");
    let dev_input = tmp.path().join("dev/input");

    // Populate simulated IIO light + accelerometer + timed LED vibrator
    let iio = sys_root.join("bus/iio/devices/iio:device0");
    fs::create_dir_all(&iio).unwrap();
    fs::write(iio.join("in_illuminance_input"), "320\n").unwrap();
    fs::write(iio.join("in_proximity_raw"), "10\n").unwrap();
    fs::write(iio.join("in_accel_x_raw"), "0\n").unwrap();
    fs::write(iio.join("in_accel_y_raw"), "9800\n").unwrap();
    fs::write(iio.join("in_accel_z_raw"), "0\n").unwrap();
    fs::write(iio.join("in_accel_scale"), "0.001\n").unwrap();

    let vib = sys_root.join("class/leds/vibrator");
    fs::create_dir_all(&vib).unwrap();
    fs::write(vib.join("duration"), "0\n").unwrap();
    fs::write(vib.join("activate"), "0\n").unwrap();

    let config = ServerConfig {
        run_dir: run_dir.clone(),
        sys_root,
        dev_input_root: dev_input,
        config_path: tmp.path().join("sensors.json"),
        modem_state_path: tmp.path().join("modem-state.json"),
        poll_interval: Duration::from_millis(40),
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = stop.clone();
    let handle = thread::spawn(move || run_server(config, stop_srv));

    let sock = run_dir.join("socket");
    wait_for_socket(&sock);

    // 1. Query status and verify atomic state.json
    let reply = request(&sock, &json!({ "action": "status" }));
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["result"]["present"], true);
    assert_eq!(reply["result"]["vibrator_available"], true);
    assert_eq!(reply["result"]["auto_brightness"], true);
    assert_eq!(reply["result"]["rotation_lock"], false);

    let state_json: Value =
        serde_json::from_str(&fs::read_to_string(run_dir.join("state.json")).unwrap()).unwrap();
    assert_eq!(state_json["present"], true);

    // 2. Open subscriber stream and confirm initial snapshot arrives
    let mut sub = UnixStream::connect(&sock).unwrap();
    sub.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(sub, "{}", json!({ "action": "subscribe" })).unwrap();
    let mut reader = BufReader::new(sub);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let ack: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ack["ok"], true);
    assert_eq!(ack["result"]["subscribed"], true);

    line.clear();
    reader.read_line(&mut line).unwrap();
    let init_evt: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(init_evt["event"], "status");
    assert_eq!(init_evt["status"]["auto_brightness"], true);

    // 3. Toggle auto-brightness and rotation-lock, verify subscriber gets updated snapshot
    let r1 = request(&sock, &json!({ "action": "set-auto-brightness", "enabled": false }));
    assert_eq!(r1["ok"], true);
    assert_eq!(r1["result"]["auto_brightness"], false);

    let r2 = request(&sock, &json!({ "action": "set-rotation-lock", "enabled": true }));
    assert_eq!(r2["ok"], true);
    assert_eq!(r2["result"]["rotation_lock"], true);

    // Read subscriber events until rotation_lock == true arrives
    let mut saw_update = false;
    for _ in 0..5 {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let evt: Value = serde_json::from_str(&line).unwrap();
        if evt["status"]["auto_brightness"] == false && evt["status"]["rotation_lock"] == true {
            saw_update = true;
            break;
        }
    }
    assert!(saw_update, "subscriber did not receive updated state snapshot");

    // 4. Trigger vibration and check simulated LED sysfs files
    let vib_reply = request(&sock, &json!({ "action": "vibrate", "pattern": "tap" }));
    assert_eq!(vib_reply["ok"], true);
    assert_eq!(fs::read_to_string(vib.join("duration")).unwrap().trim(), "15");
    assert_eq!(fs::read_to_string(vib.join("activate")).unwrap().trim(), "1");

    // 5. Invalid pattern and unknown action return explicit errors
    let bad_pat = request(&sock, &json!({ "action": "vibrate", "pattern": "earthquake" }));
    assert_eq!(bad_pat["ok"], false);
    let bad_act = request(&sock, &json!({ "action": "explode" }));
    assert_eq!(bad_act["ok"], false);

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap().unwrap();
}

#[test]
fn sensors_ipc_gracefully_handles_missing_hardware() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");

    let config = ServerConfig {
        run_dir: run_dir.clone(),
        sys_root: tmp.path().join("missing-sys"),
        dev_input_root: tmp.path().join("missing-dev"),
        config_path: tmp.path().join("missing.json"),
        modem_state_path: tmp.path().join("missing-modem.json"),
        poll_interval: Duration::from_millis(40),
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = stop.clone();
    let handle = thread::spawn(move || run_server(config, stop_srv));

    let sock = run_dir.join("socket");
    wait_for_socket(&sock);

    let status = request(&sock, &json!({ "action": "status" }));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["present"], false);
    assert_eq!(status["result"]["vibrator_available"], false);

    let vib = request(&sock, &json!({ "action": "vibrate", "pattern": "tap" }));
    assert_eq!(vib["ok"], false);

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap().unwrap();
}
