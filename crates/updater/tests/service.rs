// SPDX-License-Identifier: MIT
//! Hermetic Unix socket integration tests for `azulejo-updated`.

#![cfg(unix)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

use azulejo_updater::verify;
use serde_json::{json, Value};

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for<T>(label: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn start_daemon(run_dir: &Path, extra_env: &[(&str, &str)]) -> Daemon {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_azulejo-updated"));
    cmd.env("AZULEJO_UPDATER_DIR", run_dir)
        .env("AZULEJO_DEVICE", "cheetah")
        .env("AZULEJO_VERSION", "0.2.0")
        .env("AZULEJO_SLOT", "a");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let child = cmd.spawn().expect("spawn azulejo-updated");
    let sock = run_dir.join("socket");
    let state = run_dir.join("state.json");
    // Files of the one before may still be there: only an answer says it's up.
    wait_for("updater socket and state.json", || {
        (state.exists() && UnixStream::connect(&sock).is_ok()).then_some(())
    });
    Daemon(child)
}

fn open_stream(run_dir: &Path, req: Value) -> BufReader<UnixStream> {
    let mut stream = UnixStream::connect(run_dir.join("socket")).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    writeln!(stream, "{req}").unwrap();
    BufReader::new(stream)
}

fn read_json(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn ask(run_dir: &Path, req: Value) -> Value {
    let mut r = open_stream(run_dir, req);
    read_json(&mut r)
}

fn read_state_file(run_dir: &Path) -> Value {
    let raw = fs::read_to_string(run_dir.join("state.json")).unwrap();
    serde_json::from_str(&raw).unwrap()
}

#[test]
fn full_ota_lifecycle_subscribe_and_rollback() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");
    let mut daemon = start_daemon(&run_dir, &[]);

    // Initial status matches state.json.
    let status = ask(&run_dir, json!({ "action": "status" }));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["device"], "cheetah");
    assert_eq!(status["result"]["active_slot"], "a");
    assert_eq!(status["result"]["state"]["state"], "idle");
    assert_eq!(read_state_file(&run_dir), status["result"]);

    // Subscribe receives confirmation and initial snapshot.
    let mut sub = open_stream(&run_dir, json!({ "action": "subscribe" }));
    assert_eq!(read_json(&mut sub)["result"]["subscribed"], true);
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "idle");

    // Prepare a real image payload and compute its SHA-256.
    let image_path: PathBuf = tmp.path().join("AzulejoOS-0.3.0.img");
    fs::write(&image_path, b"signed-azulejo-system-image-payload-0.3.0").unwrap();
    let (good_sha, good_size) = verify::hash_file(&image_path).unwrap();

    // Reject wrong device codename.
    let bad_dev = ask(
        &run_dir,
        json!({
            "action": "stage-manifest",
            "manifest": {
                "version": "0.3.0",
                "device": "wrong-phone",
                "channel": "stable",
                "image_url": "https://updates.azulejo.example/0.3.0.img",
                "sha256": good_sha,
                "size_bytes": good_size,
                "min_version": "0.2.0",
                "release_notes": "Wrong target"
            }
        }),
    );
    assert_eq!(bad_dev["ok"], false);

    // Stage a valid manifest.
    let staged = ask(
        &run_dir,
        json!({
            "action": "stage-manifest",
            "manifest": {
                "version": "0.3.0",
                "device": "cheetah",
                "channel": "stable",
                "image_url": "https://updates.azulejo.example/0.3.0.img",
                "sha256": good_sha,
                "size_bytes": good_size,
                "min_version": "0.2.0",
                "release_notes": "Stable release 0.3.0"
            }
        }),
    );
    assert_eq!(staged["ok"], true);
    assert_eq!(staged["result"]["state"]["state"], "available");
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "available");

    // Verify with a corrupted file fails cleanly.
    let bad_path = tmp.path().join("corrupt.img");
    fs::write(&bad_path, b"corrupted").unwrap();
    let verify_bad = ask(
        &run_dir,
        json!({ "action": "verify-file", "path": bad_path.to_str().unwrap() }),
    );
    assert_eq!(verify_bad["ok"], false);
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "failed");

    // Reset, re-stage, and verify with the good file + arm boot.
    assert_eq!(ask(&run_dir, json!({ "action": "reset" }))["ok"], true);
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "idle");

    assert_eq!(
        ask(
            &run_dir,
            json!({
                "action": "stage-manifest",
                "manifest": {
                    "version": "0.3.0",
                    "device": "cheetah",
                    "channel": "stable",
                    "image_url": "https://updates.azulejo.example/0.3.0.img",
                    "sha256": good_sha,
                    "size_bytes": good_size,
                    "min_version": "0.2.0",
                    "release_notes": "Stable release 0.3.0"
                }
            })
        )["ok"],
        true
    );
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "available");

    let verified = ask(
        &run_dir,
        json!({
            "action": "verify-file",
            "path": image_path.to_str().unwrap(),
            "arm_boot": true,
            "attempts": 2
        }),
    );
    assert_eq!(verified["ok"], true);
    assert_eq!(verified["result"]["state"]["state"], "boot_pending");
    assert_eq!(verified["result"]["state"]["data"]["attempts_left"], 2);
    assert_eq!(verified["result"]["rollback_pending"], true);
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "boot_pending");

    // First boot tick decrements attempts_left to 1.
    let tick1 = ask(&run_dir, json!({ "action": "boot-tick" }));
    assert_eq!(tick1["result"]["state"]["data"]["attempts_left"], 1);
    assert_eq!(read_json(&mut sub)["status"]["state"]["data"]["attempts_left"], 1);

    // Confirm boot marks slot B active and clears rollback_pending.
    let confirmed = ask(&run_dir, json!({ "action": "confirm-boot" }));
    assert_eq!(confirmed["ok"], true);
    assert_eq!(confirmed["result"]["active_slot"], "b");
    assert_eq!(confirmed["result"]["current_version"], "0.3.0");
    assert_eq!(confirmed["result"]["rollback_pending"], false);
    assert_eq!(confirmed["result"]["state"]["state"], "confirmed");
    assert_eq!(read_json(&mut sub)["status"]["state"]["state"], "confirmed");

    // Clean SIGTERM removes the socket.
    assert!(Command::new("kill")
        .arg(daemon.0.id().to_string())
        .status()
        .unwrap()
        .success());
    let exit = wait_for("daemon exit", || daemon.0.try_wait().unwrap());
    assert!(exit.success());
    assert!(!run_dir.join("socket").exists());
}

#[test]
fn boot_rollback_persists_across_restarts() {
    let tmp = tempfile::tempdir().unwrap();
    let run_dir = tmp.path().join("run");
    let image_path = tmp.path().join("AzulejoOS-0.3.0.img");
    fs::write(&image_path, b"azulejo-image-for-rollback-test").unwrap();
    let (sha, size) = verify::hash_file(&image_path).unwrap();

    // Stage, verify, and arm with 2 boot attempts.
    {
        let _daemon = start_daemon(&run_dir, &[]);
        assert_eq!(
            ask(
                &run_dir,
                json!({
                    "action": "stage-manifest",
                    "manifest": {
                        "version": "0.3.0",
                        "device": "cheetah",
                        "channel": "stable",
                        "image_url": "https://updates.azulejo.example/0.3.0.img",
                        "sha256": sha,
                        "size_bytes": size,
                        "min_version": "0.2.0",
                        "release_notes": "Rollback test"
                    }
                })
            )["ok"],
            true
        );
        assert_eq!(
            ask(
                &run_dir,
                json!({
                    "action": "verify-file",
                    "path": image_path.to_str().unwrap(),
                    "arm_boot": true,
                    "attempts": 2
                })
            )["ok"],
            true
        );
    }

    // Boot 1 without confirmation: attempts_left drops from 2 -> 1.
    {
        let _daemon = start_daemon(&run_dir, &[("AZULEJO_UPDATER_BOOT_TICK", "1")]);
        let st = ask(&run_dir, json!({ "action": "status" }))["result"].clone();
        assert_eq!(st["state"]["state"], "boot_pending");
        assert_eq!(st["state"]["data"]["attempts_left"], 1);
    }

    // Boot 2 without confirmation: attempts_left drops from 1 -> 0 -> rolled_back.
    {
        let _daemon = start_daemon(&run_dir, &[("AZULEJO_UPDATER_BOOT_TICK", "1")]);
        let st = ask(&run_dir, json!({ "action": "status" }))["result"].clone();
        assert_eq!(st["state"]["state"], "rolled_back");
        assert_eq!(st["rollback_pending"], false);
        assert_eq!(st["active_slot"], "a");
        assert_eq!(st["current_version"], "0.2.0");
    }
}
