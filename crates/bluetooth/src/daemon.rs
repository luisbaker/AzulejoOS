// SPDX-License-Identifier: MIT
//! Unix domain socket IPC daemon for `azulejo-btd`.

#![cfg(unix)]

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::backend::BluetoothBackend;
use crate::state::{write_state_atomic, BluetoothState};

const MAX_LINE_BYTES: u64 = 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_POLL_MS: u64 = 5000;

/// Runtime configuration for `azulejo-btd`.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub runtime_dir: PathBuf,
    pub poll_interval: Duration,
}

impl DaemonConfig {
    pub fn from_env() -> Self {
        let runtime_dir = std::env::var_os("AZULEJO_BLUETOOTH_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/run/azulejo-bluetooth"));
        let poll_ms = std::env::var("AZULEJO_BLUETOOTH_POLL_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&ms| ms >= 100)
            .unwrap_or(DEFAULT_POLL_MS);
        Self {
            runtime_dir,
            poll_interval: Duration::from_millis(poll_ms),
        }
    }

    pub fn socket_path(&self) -> PathBuf {
        self.runtime_dir.join("socket")
    }

    pub fn state_path(&self) -> PathBuf {
        self.runtime_dir.join("state.json")
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
enum Request {
    Status,
    Subscribe,
    Power { enabled: bool },
    Scan { enabled: bool },
    Pair { address: String },
    Connect { address: String },
    Disconnect { address: String },
    Forget { address: String },
}

struct SharedState {
    backend: Box<dyn BluetoothBackend>,
    state: BluetoothState,
    state_path: PathBuf,
    subscribers: Vec<UnixStream>,
}

impl SharedState {
    fn apply_state(&mut self, next: BluetoothState) -> io::Result<()> {
        if self.state == next {
            return Ok(());
        }
        self.state = next;
        write_state_atomic(&self.state_path, &self.state)?;
        let line = format!(
            "{}\n",
            serde_json::to_string(&self.state)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?
        );
        self.subscribers.retain_mut(|stream| {
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            stream.write_all(line.as_bytes()).is_ok()
        });
        Ok(())
    }
}

fn ok_reply(result: Value) -> Value {
    json!({ "ok": true, "result": result })
}

fn err_reply(reason: &str) -> Value {
    json!({ "ok": false, "error": reason })
}

fn write_json_line(stream: &mut UnixStream, value: &Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    bytes.push(b'\n');
    stream.write_all(&bytes)
}

fn handle_connection(mut stream: UnixStream, shared: Arc<Mutex<SharedState>>) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let mut line = Vec::new();
    let read_res = {
        let mut reader = BufReader::new(&stream);
        reader.by_ref().take(MAX_LINE_BYTES + 1).read_until(b'\n', &mut line)
    };
    if read_res.is_err() || line.is_empty() {
        return;
    }
    if line.len() as u64 > MAX_LINE_BYTES || line.last() != Some(&b'\n') {
        let _ = write_json_line(&mut stream, &err_reply("Invalid or oversized request frame"));
        return;
    }

    let request: Request = match serde_json::from_slice(&line) {
        Ok(req) => req,
        Err(_) => {
            let _ = write_json_line(&mut stream, &err_reply("Invalid request"));
            return;
        }
    };

    match request {
        Request::Status => {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(fresh) = guard.backend.refresh() {
                let _ = guard.apply_state(fresh);
            }
            let reply = ok_reply(json!(guard.state));
            drop(guard);
            let _ = write_json_line(&mut stream, &reply);
        }
        Request::Subscribe => {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            if write_json_line(&mut stream, &ok_reply(json!({ "subscribed": true }))).is_err() {
                return;
            }
            let snap = json!(guard.state);
            if write_json_line(&mut stream, &snap).is_err() {
                return;
            }
            guard.subscribers.push(stream);
        }
        Request::Power { enabled } => {
            let reply = execute_action(&shared, |b| b.set_power(enabled));
            let _ = write_json_line(&mut stream, &reply);
        }
        Request::Scan { enabled } => {
            let reply = execute_action(&shared, |b| b.set_scan(enabled));
            let _ = write_json_line(&mut stream, &reply);
        }
        Request::Pair { address } => {
            let reply = execute_action(&shared, |b| b.pair(&address));
            let _ = write_json_line(&mut stream, &reply);
        }
        Request::Connect { address } => {
            let reply = execute_action(&shared, |b| b.connect(&address));
            let _ = write_json_line(&mut stream, &reply);
        }
        Request::Disconnect { address } => {
            let reply = execute_action(&shared, |b| b.disconnect(&address));
            let _ = write_json_line(&mut stream, &reply);
        }
        Request::Forget { address } => {
            let reply = execute_action(&shared, |b| b.forget(&address));
            let _ = write_json_line(&mut stream, &reply);
        }
    }
}

fn execute_action(
    shared: &Arc<Mutex<SharedState>>,
    op: impl FnOnce(&mut dyn BluetoothBackend) -> Result<BluetoothState, String>,
) -> Value {
    let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
    match op(guard.backend.as_mut()) {
        Ok(next) => {
            if let Err(err) = guard.apply_state(next) {
                return err_reply(&format!("Failed to persist Bluetooth state: {err}"));
            }
            ok_reply(json!(guard.state))
        }
        Err(reason) => err_reply(&reason),
    }
}

/// The owner's group may talk to it, as with the other services.
fn set_socket_group(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let name = std::env::var("AZULEJO_BLUETOOTH_GROUP").unwrap_or_else(|_| "wheel".into());
    let (Ok(name), Ok(path)) = (std::ffi::CString::new(name), std::ffi::CString::new(path.as_os_str().as_bytes())) else { return };
    unsafe {
        let group = libc::getgrnam(name.as_ptr());
        if !group.is_null() {
            libc::chown(path.as_ptr(), u32::MAX, (*group).gr_gid);
        }
    }
}

fn prepare_runtime_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
    Ok(())
}

/// Runs the Bluetooth daemon accept loop and background state poller.
pub fn run(config: DaemonConfig, mut backend: Box<dyn BluetoothBackend>) -> io::Result<()> {
    prepare_runtime_dir(&config.runtime_dir)?;
    let initial = backend.refresh().unwrap_or_else(|_| BluetoothState::absent());
    write_state_atomic(&config.state_path(), &initial)?;

    let socket_path = config.socket_path();
    let _ = fs::remove_file(&socket_path);
    let listener = UnixListener::bind(&socket_path)?;
    let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o660));
    set_socket_group(&socket_path);

    let shared = Arc::new(Mutex::new(SharedState {
        backend,
        state: initial,
        state_path: config.state_path(),
        subscribers: Vec::new(),
    }));

    let poll_shared = Arc::clone(&shared);
    let poll_interval = config.poll_interval;
    thread::spawn(move || loop {
        thread::sleep(poll_interval);
        let mut guard = poll_shared.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(fresh) = guard.backend.refresh() {
            let _ = guard.apply_state(fresh);
        }
    });

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let state = Arc::clone(&shared);
                thread::spawn(move || handle_connection(stream, state));
            }
            Err(err) => {
                eprintln!("azulejo-btd: accept error: {err}");
            }
        }
    }
    Ok(())
}
