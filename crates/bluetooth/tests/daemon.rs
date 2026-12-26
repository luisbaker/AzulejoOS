// SPDX-License-Identifier: MIT
//! Hermetic Unix socket integration tests for `azulejo-btd`.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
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

fn spawn_btd(runtime_dir: &Path, sysfs_dir: &Path, fake_btctl: Option<&Path>) -> RunningDaemon {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_azulejo-btd"));
    cmd.env("AZULEJO_BLUETOOTH_DIR", runtime_dir)
        .env("AZULEJO_BLUETOOTH_SYSFS", sysfs_dir)
        .env("AZULEJO_BLUETOOTH_STORE", runtime_dir.with_file_name("kept/power"))
        .env("AZULEJO_BLUETOOTH_POLL_MS", "60000");
    if let Some(bin) = fake_btctl {
        cmd.env("AZULEJO_BLUETOOTHCTL", bin);
    }
    let child = cmd.spawn().expect("spawn azulejo-btd");
    let sock_path = runtime_dir.join("socket");
    let state_path = runtime_dir.join("state.json");
    wait_until("btd socket and state.json", || {
        (sock_path.exists() && state_path.exists()).then_some(())
    });
    RunningDaemon(child)
}

fn open_request(runtime_dir: &Path, req: Value) -> BufReader<UnixStream> {
    let mut stream = UnixStream::connect(runtime_dir.join("socket")).expect("connect btd");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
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

fn install_fake_bluetoothctl(dir: &Path) -> PathBuf {
    let state_file = dir.join("fake-bt.env");
    fs::write(
        &state_file,
        "POWERED=no\nDISCOVERING=no\nPAIRED=no\nTRUSTED=no\nCONNECTED=no\nPRESENT_DEV=yes\n",
    )
    .unwrap();

    let script_path = dir.join("fake-bluetoothctl");
    let script = format!(
        r#"#!/bin/sh
set -eu
STATE="{state}"
. "$STATE"

save() {{
  # Whole or not at all: another run may be reading it.
  cat > "$STATE.$$" <<EOF
POWERED=$POWERED
DISCOVERING=$DISCOVERING
PAIRED=$PAIRED
TRUSTED=$TRUSTED
CONNECTED=$CONNECTED
PRESENT_DEV=$PRESENT_DEV
EOF
  mv "$STATE.$$" "$STATE"
}}

if [ "${{1:-}}" = "--timeout" ] || [ "${{1:-}}" = "--agent" ]; then
  shift 2
fi

cmd="${{1:-}}"
arg="${{2:-}}"

case "$cmd" in
  show)
    echo "Controller 00:11:22:33:44:55 (public)"
    echo "	Name: azulejo"
    echo "	Powered: $POWERED"
    echo "	Discovering: $DISCOVERING"
    ;;
  devices)
    if [ "$PRESENT_DEV" = "yes" ]; then
      echo "Device 11:22:33:44:55:66 Studio Headphones"
    fi
    echo "Device AA:BB:CC:DD:EE:01 Trail Watch"
    ;;
  info)
    if [ "$arg" = "11:22:33:44:55:66" ] && [ "$PRESENT_DEV" = "yes" ]; then
      echo "Device 11:22:33:44:55:66 (public)"
      echo "	Name: Studio Headphones"
      echo "	Icon: audio-headphones"
      echo "	Paired: $PAIRED"
      echo "	Trusted: $TRUSTED"
      echo "	Connected: $CONNECTED"
      echo "	Battery Percentage: 0x55 (85)"
    elif [ "$arg" = "AA:BB:CC:DD:EE:01" ]; then
      echo "Device AA:BB:CC:DD:EE:01 (public)"
      echo "	Name: Trail Watch"
      echo "	Paired: yes"
      echo "	Trusted: yes"
      echo "	Connected: no"
    else
      echo "Device $arg not available"
      exit 1
    fi
    ;;
  power)
    if [ "$arg" = "on" ]; then
      POWERED=yes
    else
      POWERED=no
      DISCOVERING=no
    fi
    save
    ;;
  scan)
    if [ "$arg" = "on" ]; then
      DISCOVERING=yes
      save
      sleep 10
    else
      DISCOVERING=no
      save
    fi
    ;;
  pair)
    PAIRED=yes
    save
    ;;
  trust)
    TRUSTED=yes
    save
    ;;
  connect)
    CONNECTED=yes
    save
    ;;
  disconnect)
    CONNECTED=no
    save
    ;;
  remove)
    if [ "$arg" = "11:22:33:44:55:66" ]; then
      PRESENT_DEV=no
      PAIRED=no
      TRUSTED=no
      CONNECTED=no
      save
    fi
    ;;
  *)
    exit 1
    ;;
esac
"#,
        state = state_file.display()
    );

    fs::write(&script_path, script).unwrap();
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755)).unwrap();
    script_path
}

#[test]
fn absent_adapter_is_safe_noop() {
    let tmp = tempfile::tempdir().unwrap();
    let runtime_dir = tmp.path().join("run");
    let empty_sysfs = tmp.path().join("sysfs");
    fs::create_dir_all(&empty_sysfs).unwrap();

    let _daemon = spawn_btd(&runtime_dir, &empty_sysfs, None);

    let snap = read_state(&runtime_dir);
    assert_eq!(snap["present"], false);
    assert_eq!(snap["powered"], false);
    assert_eq!(snap["discovering"], false);
    assert_eq!(snap["connected"], 0);

    let status = ask(&runtime_dir, json!({ "action": "status" }));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["present"], false);

    let power = ask(&runtime_dir, json!({ "action": "power", "enabled": true }));
    assert_eq!(power["ok"], false);
}

#[test]
fn full_bluetooth_lifecycle_with_fake_bluez() {
    let tmp = tempfile::tempdir().unwrap();
    let runtime_dir = tmp.path().join("run");
    let sysfs_dir = tmp.path().join("sysfs");
    fs::create_dir_all(sysfs_dir.join("hci0")).unwrap();
    let fake_btctl = install_fake_bluetoothctl(tmp.path());

    let _daemon = spawn_btd(&runtime_dir, &sysfs_dir, Some(&fake_btctl));

    let status = ask(&runtime_dir, json!({ "action": "status" }));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["present"], true);
    assert_eq!(status["result"]["powered"], false);
    assert_eq!(status["result"]["devices"].as_array().unwrap().len(), 2);

    // Subscribe to live state snapshots.
    let mut sub = open_request(&runtime_dir, json!({ "action": "subscribe" }));
    let ack = read_json_line(&mut sub);
    assert_eq!(ack["ok"], true);
    assert_eq!(ack["result"]["subscribed"], true);
    let initial = read_json_line(&mut sub);
    assert_eq!(initial["powered"], false);

    // Scan while powered off is rejected.
    let scan_off_err = ask(&runtime_dir, json!({ "action": "scan", "enabled": true }));
    assert_eq!(scan_off_err["ok"], false);

    // Power on.
    let powered = ask(&runtime_dir, json!({ "action": "power", "enabled": true }));
    assert_eq!(powered["ok"], true);
    assert_eq!(powered["result"]["powered"], true);
    let sub_power = read_json_line(&mut sub);
    assert_eq!(sub_power["powered"], true);

    // Start and stop discovery.
    let scanning = ask(&runtime_dir, json!({ "action": "scan", "enabled": true }));
    assert_eq!(scanning["ok"], true);
    assert_eq!(scanning["result"]["discovering"], true);
    let sub_scan_on = read_json_line(&mut sub);
    assert_eq!(sub_scan_on["discovering"], true);

    let scan_stop = ask(&runtime_dir, json!({ "action": "scan", "enabled": false }));
    assert_eq!(scan_stop["ok"], true);
    assert_eq!(scan_stop["result"]["discovering"], false);
    let sub_scan_off = read_json_line(&mut sub);
    assert_eq!(sub_scan_off["discovering"], false);

    // Pair, connect, disconnect, and forget headphones.
    let paired = ask(
        &runtime_dir,
        json!({ "action": "pair", "address": "11:22:33:44:55:66" }),
    );
    assert_eq!(paired["ok"], true);
    let _ = read_json_line(&mut sub);

    let connected = ask(
        &runtime_dir,
        json!({ "action": "connect", "address": "11:22:33:44:55:66" }),
    );
    assert_eq!(connected["ok"], true);
    let sub_conn = read_json_line(&mut sub);
    // Connected device sorts first.
    let first_dev = &sub_conn["devices"][0];
    assert_eq!(first_dev["address"], "11:22:33:44:55:66");
    assert_eq!(first_dev["kind"], "audio");
    assert_eq!(first_dev["paired"], true);
    assert_eq!(first_dev["trusted"], true);
    assert_eq!(first_dev["connected"], true);
    assert_eq!(first_dev["battery"], 85);

    let disconnected = ask(
        &runtime_dir,
        json!({ "action": "disconnect", "address": "11:22:33:44:55:66" }),
    );
    assert_eq!(disconnected["ok"], true);
    let _ = read_json_line(&mut sub);

    let forgotten = ask(
        &runtime_dir,
        json!({ "action": "forget", "address": "11:22:33:44:55:66" }),
    );
    assert_eq!(forgotten["ok"], true);
    let sub_forgot = read_json_line(&mut sub);
    assert_eq!(sub_forgot["devices"].as_array().unwrap().len(), 1);
    assert_eq!(sub_forgot["devices"][0]["kind"], "watch");

    // Verify state.json reflects latest snapshot.
    let disk = read_state(&runtime_dir);
    assert_eq!((&disk["powered"], &disk["connected"]), (&json!(true), &json!(0)));
    let raw = fs::read_to_string(runtime_dir.join("state.json")).unwrap();
    assert!(!raw.contains("AA:BB") && !raw.contains("Watch"), "everybody can read it: {raw}");
    let mode = fs::metadata(runtime_dir.join("socket")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o660);

    // Invalid MAC address is rejected cleanly.
    let bad_mac = ask(
        &runtime_dir,
        json!({ "action": "pair", "address": "not-a-mac" }),
    );
    assert_eq!(bad_mac["ok"], false);
}

#[test]
fn off_stays_off_over_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let runtime_dir = tmp.path().join("run");
    let sysfs_dir = tmp.path().join("sysfs");
    fs::create_dir_all(sysfs_dir.join("hci0")).unwrap();
    let fake_btctl = install_fake_bluetoothctl(tmp.path());
    let kept = fs::read_to_string(tmp.path().join("fake-bt.env")).unwrap();

    for on in [false, true] {
        let daemon = spawn_btd(&runtime_dir, &sysfs_dir, Some(&fake_btctl));
        let set = ask(&runtime_dir, json!({ "action": "power", "enabled": on }));
        assert_eq!(set["result"]["powered"], on);
        drop(daemon);
        let _ = fs::remove_file(runtime_dir.join("socket"));
        let _ = fs::remove_file(runtime_dir.join("state.json"));

        // The adapter comes up the other way round.
        let other = if on { "POWERED=no" } else { "POWERED=yes" };
        fs::write(tmp.path().join("fake-bt.env"), kept.replace("POWERED=no", other)).unwrap();
        let daemon = spawn_btd(&runtime_dir, &sysfs_dir, Some(&fake_btctl));
        assert_eq!(ask(&runtime_dir, json!({ "action": "status" }))["result"]["powered"], on);
        drop(daemon);
        let _ = fs::remove_file(runtime_dir.join("socket"));
        let _ = fs::remove_file(runtime_dir.join("state.json"));
    }
}
