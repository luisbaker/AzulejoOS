// SPDX-License-Identifier: MIT
//! Hermetic Unix domain socket integration tests for `azulejo-audiod`.

#![cfg(unix)]

use azulejo_audio::{
    policy::SpeakerProtection,
    profile::AudioProfile,
    service::{AudioService, NullBackend, ServicePaths, UnixServer},
};
use serde_json::{json, Value};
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
    time::Duration,
};

struct TestHarness {
    _dir: tempfile::TempDir,
    paths: ServicePaths,
    shutdown: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestHarness {
    fn start(profile: AudioProfile, protection: SpeakerProtection) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = ServicePaths {
            run_dir: dir.path().join("run"),
            saved_path: dir.path().join("saved/settings.json"),
            modem_state_path: dir.path().join("modem/state.json"),
            alarm_state_path: dir.path().join("alarms/state.json"),
        };
        let backend = NullBackend {
            protection,
            present: true,
            applied: Vec::new(),
        };
        let service = AudioService::new(profile, backend, paths.clone()).unwrap();
        let mut server = UnixServer::bind(service).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&shutdown);
        let handle = thread::spawn(move || server.run_until(stop));

        Self {
            _dir: dir,
            paths,
            shutdown,
            handle: Some(handle),
        }
    }

    fn request(&self, req: Value) -> Value {
        let mut stream = UnixStream::connect(self.paths.socket_path()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        writeln!(stream, "{req}").unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn read_state_file(&self) -> Value {
        let text = fs::read_to_string(self.paths.state_path()).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn write_modem_state(&self, body: &str) {
        let path: &Path = &self.paths.modem_state_path;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, body).unwrap();
        fs::rename(&tmp, path).unwrap();
    }
}

impl Drop for TestHarness {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn cheetah_profile() -> AudioProfile {
    AudioProfile::from_json(include_str!("../../../device/cheetah/audio.json")).unwrap()
}

#[test]
fn socket_status_volume_ringer_route_mute_and_atomic_state_json() {
    let h = TestHarness::start(cheetah_profile(), SpeakerProtection::Verified);

    // Initial status matches atomic state.json.
    let status = h.request(json!({"action": "status"}));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["present"], true);
    assert_eq!(status["result"]["device"], "cheetah");
    assert_eq!(status["result"]["card"], "aoc-snd-card");
    assert_eq!(status["result"]["profile"], "HiFi");
    assert_eq!(status["result"]["route"], "speaker");
    assert_eq!(status["result"]["speaker_protection"], "verified");
    assert_eq!(h.read_state_file(), status["result"]);

    // set-volume on all streams.
    let r = h.request(json!({"action": "set-volume", "stream": "media", "level": 42}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["volumes"]["media"], 42);
    assert_eq!(h.read_state_file()["volumes"]["media"], 42);

    let r = h.request(json!({"action": "set-volume", "stream": "alarm", "level": 90}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["volumes"]["alarm"], 90);

    // set-ringer to silent; alarm remains 90.
    let r = h.request(json!({"action": "set-ringer", "mode": "silent"}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["ringer"], "silent");
    assert_eq!(r["result"]["volumes"]["alarm"], 90);

    // set-route and set-mute.
    let r = h.request(json!({"action": "set-route", "route": "earpiece"}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["route"], "earpiece");

    let r = h.request(json!({"action": "set-mute", "muted": true}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["muted"], true);

    // volume-step up adjusts media and unmutes.
    let r = h.request(json!({"action": "volume-step", "direction": "up", "step": 8}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["volumes"]["media"], 50);
    assert_eq!(r["result"]["muted"], false);

    // A key counts also at the end of the scale, where the volume stays.
    let keys = r["result"]["keys"].as_u64().unwrap();
    h.request(json!({"action": "set-volume", "stream": "media", "level": 100}));
    let r = h.request(json!({"action": "volume-step", "direction": "up"}));
    assert_eq!((&r["result"]["volumes"]["media"], &r["result"]["keys"]), (&json!(100), &json!(keys + 1)));

    // The owner's group and root, nobody else.
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(h.paths.socket_path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o660);
    for bad in [json!({"action": "set-volume", "stream": "media", "level": -1}), json!({"action": "set-volume", "stream": "?", "level": 1}), json!({"action": "set-ringer", "mode": "loud"}), json!([1])] {
        assert_eq!(h.request(bad)["ok"], false);
    }

    // Invalid actions return structured errors.
    let err = h.request(json!({"action": "bogus"}));
    assert_eq!(err["ok"], false);
}

#[test]
fn speaker_protection_missing_refuses_speaker_route_over_socket() {
    let h = TestHarness::start(cheetah_profile(), SpeakerProtection::Missing);

    let status = h.request(json!({"action": "status"}));
    assert_eq!(status["ok"], true);
    assert_eq!(status["result"]["speaker_protection"], "missing");
    assert_ne!(status["result"]["route"], "speaker");

    let refused = h.request(json!({"action": "set-route", "route": "speaker"}));
    assert_eq!(refused["ok"], false);
    assert!(refused["error"]
        .as_str()
        .unwrap_or_default()
        .contains("speaker protection"));
}

#[test]
fn subscribe_streams_live_updates_and_modem_watcher_tracks_calls() {
    let h = TestHarness::start(cheetah_profile(), SpeakerProtection::Verified);

    let mut sub = UnixStream::connect(h.paths.socket_path()).unwrap();
    sub.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(sub, r#"{{"action":"subscribe"}}"#).unwrap();
    let mut reader = BufReader::new(sub);

    // First line: subscribe ack.
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let ack: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ack["ok"], true);
    assert_eq!(ack["result"]["subscribed"], true);

    // Second line: initial snapshot.
    line.clear();
    reader.read_line(&mut line).unwrap();
    let snap: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(snap["profile"], "HiFi");
    assert_eq!(snap["call_active"], false);

    // Simulate incoming call via modem state.json.
    h.write_modem_state(r#"{"calls": [{"state": "ringing-in"}]}"#);
    line.clear();
    reader.read_line(&mut line).unwrap();
    let ringing: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ringing["ringing"], true);
    assert_eq!(ringing["call_active"], false);

    // Simulate answered call: switches to Voice Call + earpiece.
    h.write_modem_state(r#"{"calls": [{"state": "active"}]}"#);
    line.clear();
    reader.read_line(&mut line).unwrap();
    let active: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(active["call_active"], true);
    assert_eq!(active["profile"], "Voice Call");
    assert_eq!(active["route"], "earpiece");

    // Simulate call end: restores HiFi + speaker.
    h.write_modem_state(r#"{"calls": []}"#);
    line.clear();
    reader.read_line(&mut line).unwrap();
    let ended: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ended["call_active"], false);
    assert_eq!(ended["profile"], "HiFi");
    assert_eq!(ended["route"], "speaker");
}
