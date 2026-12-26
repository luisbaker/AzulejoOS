// SPDX-License-Identifier: MIT
//! Unix domain socket IPC daemon for `azulejo-notifyd`.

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

use crate::hooks::AlertHook;
use crate::store::{Category, NewNotification, NotificationStore, Priority, DEFAULT_CAP};

/// Maximum incoming IPC line size (1 MiB, per `docs/INTERNAL-API.md`).
const MAX_LINE_BYTES: u64 = 1024 * 1024;
/// Finite I/O timeout for IPC socket operations.
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// Daemon runtime configuration.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub runtime_dir: PathBuf,
    pub store_path: PathBuf,
    pub cap: usize,
}

impl DaemonConfig {
    /// Resolves paths from `AZULEJO_NOTIFICATIONS_DIR` and `AZULEJO_NOTIFICATIONS_STORE`.
    pub fn from_env() -> Self {
        let custom_dir = std::env::var_os("AZULEJO_NOTIFICATIONS_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let runtime_dir = custom_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("/run/azulejo-notifications"));
        let store_path = std::env::var_os("AZULEJO_NOTIFICATIONS_STORE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if let Some(dir) = custom_dir {
                    dir.join("notifications.json")
                } else {
                    PathBuf::from("/var/lib/azulejo/notifications.json")
                }
            });
        Self {
            runtime_dir,
            store_path,
            cap: DEFAULT_CAP,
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
    Post {
        app_id: String,
        #[serde(default)]
        app_name: String,
        #[serde(default)]
        tag: String,
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        category: Category,
        #[serde(default)]
        priority: Priority,
        #[serde(default)]
        timestamp_s: Option<u64>,
        #[serde(default)]
        private_on_lock: bool,
    },
    /// One by its `id`, several by their `ids`, or an app's own by its `tags`.
    Dismiss {
        #[serde(default)]
        id: Option<u64>,
        #[serde(default)]
        ids: Vec<u64>,
        #[serde(default)]
        app_id: Option<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
    Clear {
        #[serde(default)]
        app_id: Option<String>,
    },
    MarkRead {
        #[serde(default)]
        id: Option<u64>,
        #[serde(default)]
        app_id: Option<String>,
    },
    SetQuietHours {
        enabled: bool,
    },
}

struct SharedState {
    store: NotificationStore,
    store_path: PathBuf,
    state_path: PathBuf,
    subscribers: Vec<UnixStream>,
    hook: Arc<dyn AlertHook>,
}

impl SharedState {
    fn persist_and_broadcast(&mut self) -> io::Result<()> {
        self.store.save_atomic(&self.store_path)?;
        self.store.write_snapshot_atomic(&self.state_path)?;
        let snapshot_line = format!(
            "{}\n",
            serde_json::to_string(&self.store.snapshot())
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?
        );
        self.subscribers.retain_mut(|stream| {
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            stream.write_all(snapshot_line.as_bytes()).is_ok()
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

fn handle_connection(mut stream: UnixStream, state: Arc<Mutex<SharedState>>) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let mut line = Vec::new();
    let read_res = {
        let mut reader = BufReader::new(&stream);
        reader.by_ref().take(MAX_LINE_BYTES + 1).read_until(b'\n', &mut line)
    };
    if read_res.is_err() {
        return;
    }
    if line.is_empty() {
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
            let snapshot = {
                let guard = state.lock().unwrap_or_else(|e| e.into_inner());
                guard.store.snapshot()
            };
            let _ = write_json_line(&mut stream, &ok_reply(json!(snapshot)));
        }
        Request::Subscribe => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            if write_json_line(&mut stream, &ok_reply(json!({ "subscribed": true }))).is_err() {
                return;
            }
            let snapshot = json!(guard.store.snapshot());
            if write_json_line(&mut stream, &snapshot).is_err() {
                return;
            }
            guard.subscribers.push(stream);
        }
        Request::Post {
            app_id,
            app_name,
            tag,
            title,
            body,
            category,
            priority,
            timestamp_s,
            private_on_lock,
        } => {
            let new = NewNotification {
                app_id,
                app_name,
                tag,
                title,
                body,
                category,
                priority,
                timestamp_s,
                private_on_lock,
            };
            if let Err(why) = new.check() {
                let _ = write_json_line(&mut stream, &err_reply(why));
                return;
            }
            let (notification, alert, hook) = {
                let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                let (notification, alert) = guard.store.post(new);
                if let Err(err) = guard.persist_and_broadcast() {
                    let _ = write_json_line(
                        &mut stream,
                        &err_reply(&format!("Failed to persist notification: {err}")),
                    );
                    return;
                }
                (notification, alert, Arc::clone(&guard.hook))
            };
            let _ = write_json_line(
                &mut stream,
                &ok_reply(json!({ "notification": notification, "alert": alert })),
            );
            // Fire audio/haptic hook after responding so IPC latency stays minimal.
            hook.trigger(&notification, alert);
        }
        Request::Dismiss { id, mut ids, app_id, tags } => {
            if id.is_none() && ids.is_empty() && (app_id.is_none() || tags.is_empty()) {
                let _ = write_json_line(&mut stream, &err_reply("Missing 'id', 'ids', or 'app_id' with 'tags'"));
                return;
            }
            ids.extend(id);
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let mut gone = guard.store.dismiss_all(&ids);
            if let Some(app) = &app_id {
                gone += guard.store.dismiss_tags(app, &tags);
            }
            let dismissed = gone > 0;
            if dismissed {
                if let Err(err) = guard.persist_and_broadcast() {
                    let _ = write_json_line(
                        &mut stream,
                        &err_reply(&format!("Failed to persist state: {err}")),
                    );
                    return;
                }
            }
            let _ = write_json_line(
                &mut stream,
                &ok_reply(json!({ "dismissed": dismissed, "count": gone, "id": id })),
            );
        }
        Request::Clear { app_id } => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let cleared = guard.store.clear(app_id.as_deref());
            if cleared > 0 {
                if let Err(err) = guard.persist_and_broadcast() {
                    let _ = write_json_line(
                        &mut stream,
                        &err_reply(&format!("Failed to persist state: {err}")),
                    );
                    return;
                }
            }
            let _ = write_json_line(&mut stream, &ok_reply(json!({ "cleared": cleared })));
        }
        Request::MarkRead { id, app_id } => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let marked = guard.store.mark_read(id, app_id.as_deref());
            if marked > 0 {
                if let Err(err) = guard.persist_and_broadcast() {
                    let _ = write_json_line(
                        &mut stream,
                        &err_reply(&format!("Failed to persist state: {err}")),
                    );
                    return;
                }
            }
            let _ = write_json_line(&mut stream, &ok_reply(json!({ "marked": marked })));
        }
        Request::SetQuietHours { enabled } => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let changed = guard.store.set_quiet_hours(enabled);
            if changed {
                if let Err(err) = guard.persist_and_broadcast() {
                    let _ = write_json_line(
                        &mut stream,
                        &err_reply(&format!("Failed to persist state: {err}")),
                    );
                    return;
                }
            }
            let _ = write_json_line(&mut stream, &ok_reply(json!({ "quiet_hours": enabled })));
        }
    }
}

/// The owner's group may talk to it, as with the other services.
fn set_socket_group(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let name = std::env::var("AZULEJO_NOTIFICATIONS_GROUP").unwrap_or_else(|_| "wheel".into());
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

/// Runs the notification daemon accept loop until an unrecoverable error occurs.
pub fn run(config: DaemonConfig, hook: Arc<dyn AlertHook>) -> io::Result<()> {
    prepare_runtime_dir(&config.runtime_dir)?;
    let store = match NotificationStore::load_from_path(&config.store_path, config.cap) {
        // A broken file must not keep the service from ever starting again.
        Err(err) if err.kind() == io::ErrorKind::InvalidData => {
            eprintln!("azulejo-notifyd: the kept notifications can't be read; starting with none");
            fs::rename(&config.store_path, config.store_path.with_extension("bad"))?;
            NotificationStore::new(config.cap)
        }
        store => store?,
    };
    store.write_snapshot_atomic(&config.state_path())?;

    let socket_path = config.socket_path();
    let _ = fs::remove_file(&socket_path);
    let listener = UnixListener::bind(&socket_path)?;
    let _ = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o660));
    set_socket_group(&socket_path);

    let shared = Arc::new(Mutex::new(SharedState {
        store,
        store_path: config.store_path.clone(),
        state_path: config.state_path(),
        subscribers: Vec::new(),
        hook,
    }));

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let state = Arc::clone(&shared);
                thread::spawn(move || handle_connection(stream, state));
            }
            Err(err) => {
                eprintln!("azulejo-notifyd: accept error: {err}");
            }
        }
    }
    Ok(())
}
