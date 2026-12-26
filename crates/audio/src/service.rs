// SPDX-License-Identifier: MIT
//! Internal IPC service for `azulejo-audiod`: atomic `state.json` snapshots,
//! newline-delimited JSON control socket, subscriber fan-out, and non-blocking
//! modem state watching.

use crate::{
    policy::{
        parse_modem_state, Action, AudioPolicy, AudioState, ModemSnapshot, RingerMode,
        SavedSettings, SpeakerProtection, Stream, VolumeKey, DEFAULT_VOLUME_STEP,
    },
    profile::{AudioProfile, Route},
    tones::Tone,
};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, BufRead},
    path::{Path, PathBuf},
    time::Duration,
};
#[cfg(unix)]
use std::{
    io::{BufReader, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

pub const DEFAULT_RUN_DIR: &str = "/run/azulejo-audio";
pub const RUN_DIR_ENV: &str = "AZULEJO_AUDIO_DIR";

pub const DEFAULT_SAVED_PATH: &str = "/var/lib/azulejo-audio/settings.json";
pub const SAVED_PATH_ENV: &str = "AZULEJO_AUDIO_SAVED";

pub const DEFAULT_MODEM_STATE_PATH: &str = "/run/azulejo-modem/state.json";
pub const MODEM_STATE_ENV: &str = "AZULEJO_MODEM_STATE_PATH";

pub const DEFAULT_ALARM_STATE_PATH: &str = "/run/azulejo-alarms/state.json";
pub const ALARM_STATE_ENV: &str = "AZULEJO_ALARM_STATE_PATH";

/// Maximum request frame size per `docs/INTERNAL-API.md` (1 MiB).
pub const MAX_LINE_BYTES: u64 = 1024 * 1024;
/// Maximum concurrent `subscribe` connections.
pub const MAX_SUBSCRIBERS: usize = 32;
/// Per-client socket read/write timeout.
pub const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(1);
/// How often to poll `/run/azulejo-modem/state.json` when running in bounded test mode.
pub const MODEM_POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Recovery poll interval when waiting for a state directory or sound card to appear.
pub const RECOVERY_POLL_INTERVAL: Duration = Duration::from_secs(5);
/// Fallback poll interval on Unix platforms without Linux inotify.
pub const FALLBACK_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Computes the idle `poll(2)` timeout for `azulejo-audiod`.
///
/// Returns `None` (`-1`, sleep indefinitely at 0 Hz) when Linux `inotify` is
/// watching all state parent directories and the audio backend is present.
pub fn compute_idle_poll_timeout(
    has_watcher: bool,
    all_parents_watched: bool,
    backend_present: bool,
) -> Option<Duration> {
    if has_watcher {
        if all_parents_watched && backend_present {
            None
        } else {
            Some(RECOVERY_POLL_INTERVAL)
        }
    } else {
        Some(FALLBACK_POLL_INTERVAL)
    }
}

/// Platform audio backend abstraction.
pub trait AudioBackend {
    /// Inspect hardware/disk state to verify speaker protection firmware.
    fn check_speaker_protection(&self, profile: &AudioProfile) -> SpeakerProtection;

    /// Apply policy directives to the underlying audio stack.
    fn apply(&mut self, profile: &AudioProfile, actions: &[Action]);

    /// Rings again and again, this loud (`0..=100`), until it's told `None`.
    fn ring(&mut self, _what: Option<(Tone, u8)>) {}

    /// Drain any pending hardware volume key presses (non-blocking).
    fn poll_volume_keys(&mut self) -> Vec<VolumeKey> {
        Vec::new()
    }

    /// Whether the audio service/hardware backend is present.
    fn is_present(&self) -> bool {
        true
    }

    /// Extra file descriptors to poll for readiness (e.g. `/dev/input/event*`).
    #[cfg(unix)]
    fn poll_fds(&self) -> Vec<std::os::fd::RawFd> {
        Vec::new()
    }
}

/// No-op backend for hermetic tests and non-Linux hosts.
#[derive(Debug, Clone)]
pub struct NullBackend {
    pub protection: SpeakerProtection,
    pub present: bool,
    pub applied: Vec<Action>,
}

impl Default for NullBackend {
    fn default() -> Self {
        Self {
            protection: SpeakerProtection::NotNeeded,
            present: true,
            applied: Vec::new(),
        }
    }
}

impl AudioBackend for NullBackend {
    fn check_speaker_protection(&self, profile: &AudioProfile) -> SpeakerProtection {
        if profile.requires_speaker_protection {
            self.protection
        } else {
            SpeakerProtection::NotNeeded
        }
    }

    fn apply(&mut self, _profile: &AudioProfile, actions: &[Action]) {
        self.applied.extend_from_slice(actions);
    }

    fn is_present(&self) -> bool {
        self.present
    }
}

/// Resolved runtime paths for `AudioService`.
#[derive(Clone, Debug)]
pub struct ServicePaths {
    pub run_dir: PathBuf,
    pub saved_path: PathBuf,
    pub modem_state_path: PathBuf,
    pub alarm_state_path: PathBuf,
}

impl ServicePaths {
    pub fn from_env() -> Self {
        let custom_run = env::var_os(RUN_DIR_ENV).filter(|v| !v.is_empty()).map(PathBuf::from);
        let run_dir = custom_run
            .clone()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_RUN_DIR));

        let saved_path = env::var_os(SAVED_PATH_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if custom_run.is_some() {
                    run_dir.join("settings.json")
                } else {
                    PathBuf::from(DEFAULT_SAVED_PATH)
                }
            });

        let modem_state_path = env::var_os(MODEM_STATE_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_MODEM_STATE_PATH));

        Self {
            run_dir,
            saved_path,
            modem_state_path,
            alarm_state_path: env::var_os(ALARM_STATE_ENV)
                .filter(|v| !v.is_empty())
                .map_or_else(|| PathBuf::from(DEFAULT_ALARM_STATE_PATH), PathBuf::from),
        }
    }

    pub fn state_path(&self) -> PathBuf {
        self.run_dir.join("state.json")
    }

    pub fn socket_path(&self) -> PathBuf {
        self.run_dir.join("socket")
    }
}

/// Result of handling one IPC request.
#[derive(Debug)]
pub enum Reply {
    Now(Value),
    Subscribed,
}

fn ok_reply(result: Value) -> Value {
    json!({ "ok": true, "result": result })
}

fn err_reply(reason: impl Into<String>) -> Value {
    json!({ "ok": false, "error": reason.into() })
}

/// Write `bytes` atomically to `path` via a sibling temporary file + `rename`.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state");
    let tmp = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    let result = (|| {
        fs::write(&tmp, bytes)?;
        #[cfg(unix)]
        if let Some(m) = mode {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(m))?;
        }
        #[cfg(not(unix))]
        let _ = mode;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Core audio service managing policy, persistence, atomic state snapshots,
/// and IPC request dispatch.
pub struct AudioService<B: AudioBackend> {
    policy: AudioPolicy,
    backend: B,
    paths: ServicePaths,
    last_state_json: String,
    last_modem: ModemSnapshot,
    keys: u64,
    last_present: bool,
    rings: Option<(Tone, u8)>,
}

impl<B: AudioBackend> AudioService<B> {
    pub fn new(profile: AudioProfile, mut backend: B, paths: ServicePaths) -> io::Result<Self> {
        fs::create_dir_all(&paths.run_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&paths.run_dir, fs::Permissions::from_mode(0o755));
        }

        let saved = fs::read_to_string(&paths.saved_path)
            .ok()
            .and_then(|t| SavedSettings::from_json(&t))
            .unwrap_or_default();
        let protection = backend.check_speaker_protection(&profile);
        let policy = AudioPolicy::new(profile, protection, saved);

        let startup = policy.startup_actions();
        backend.apply(policy.profile(), &startup);

        let mut svc = Self {
            policy,
            backend,
            paths,
            last_state_json: String::new(),
            last_modem: ModemSnapshot::default(),
            keys: 0,
            last_present: false,
            rings: None,
        };
        svc.last_present = svc.backend.is_present();
        svc.publish_state()?;
        Ok(svc)
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn paths(&self) -> &ServicePaths {
        &self.paths
    }

    pub fn state(&self) -> AudioState {
        AudioState {
            keys: self.keys,
            ..self.policy.state(self.backend.is_present())
        }
    }

    pub fn state_json(&self) -> String {
        serde_json::to_string(&self.state()).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Atomically write `/run/azulejo-audio/state.json` if changed (or on first publish).
    /// Returns `true` if the snapshot changed.
    pub fn publish_state(&mut self) -> io::Result<bool> {
        let json = self.state_json();
        if json == self.last_state_json {
            return Ok(false);
        }
        let mut payload = json.clone();
        payload.push('\n');
        write_atomic(&self.paths.state_path(), payload.as_bytes(), Some(0o644))?;
        self.last_state_json = json;
        Ok(true)
    }

    fn persist_settings(&self) {
        let text = format!("{}\n", self.policy.saved_settings().to_json());
        if let Err(e) = write_atomic(&self.paths.saved_path, text.as_bytes(), Some(0o644)) {
            eprintln!(
                "azulejo-audiod: failed to save settings to {}: {e}",
                self.paths.saved_path.display()
            );
        }
    }

    fn apply_and_sync(&mut self, actions: &[Action], persist: bool) {
        if !actions.is_empty() {
            self.backend.apply(self.policy.profile(), actions);
        }
        if persist {
            self.persist_settings();
        }
        if let Err(e) = self.publish_state() {
            eprintln!("azulejo-audiod: failed to write state.json: {e}");
        }
    }

    /// Poll `/run/azulejo-modem/state.json` without blocking. Returns `true` if
    /// audio state changed.
    pub fn poll_modem(&mut self) -> bool {
        let snapshot = fs::read_to_string(&self.paths.modem_state_path)
            .ok()
            .map(|t| parse_modem_state(&t))
            .unwrap_or_default();
        if snapshot == self.last_modem {
            return false;
        }
        self.last_modem = snapshot;
        let actions = self.policy.update_modem(snapshot);
        if !actions.is_empty() {
            self.backend.apply(self.policy.profile(), &actions);
        }
        self.publish_state().unwrap_or(false)
    }

    /// An alarm rings also in silent mode; a call as loud as the owner wants.
    pub fn poll_ring(&mut self) {
        let alarm = fs::read_to_string(&self.paths.alarm_state_path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .is_some_and(|v| v["ringing"].as_array().is_some_and(|r| !r.is_empty()));
        let call = self.policy.state(true).ringing;
        let level = |stream| self.policy.effective_volume(stream);
        let what = if alarm {
            Some((Tone::Alarm, level(Stream::Alarm)))
        } else if call {
            Some((Tone::Call, level(Stream::Ring)))
        } else {
            None
        };
        if what != self.rings {
            self.rings = what;
            self.backend.ring(what);
        }
    }

    /// Poll hardware volume keys from the backend. Returns `true` if state changed.
    pub fn poll_keys(&mut self) -> bool {
        let keys = self.backend.poll_volume_keys();
        if keys.is_empty() {
            // The sound card can come late, or go.
            let present = self.backend.is_present();
            if present == self.last_present {
                return false;
            }
            self.last_present = present;
            return self.publish_state().unwrap_or(false);
        }
        self.keys += keys.len() as u64;
        let mut all_actions = Vec::new();
        for key in keys {
            all_actions.extend(self.policy.handle_volume_key(key, DEFAULT_VOLUME_STEP));
        }
        self.apply_and_sync(&all_actions, true);
        true
    }

    /// Dispatch one decoded JSON request object.
    /// Returns `(reply, state_changed)`.
    pub fn handle_request(&mut self, req: &Value) -> (Reply, bool) {
        let Some(action) = req.get("action").and_then(Value::as_str) else {
            return (Reply::Now(err_reply("Missing 'action' field")), false);
        };

        let before = self.last_state_json.clone();

        let reply = match action {
            "status" => Reply::Now(ok_reply(
                serde_json::to_value(self.state()).unwrap_or(Value::Null),
            )),
            "subscribe" => return (Reply::Subscribed, false),
            "set-volume" => {
                let Some(stream_str) = req.get("stream").and_then(Value::as_str) else {
                    return (Reply::Now(err_reply("Missing 'stream' field")), false);
                };
                let Some(stream) = Stream::parse(stream_str) else {
                    return (
                        Reply::Now(err_reply(
                            "Invalid stream (expected media, ring, call, or alarm)",
                        )),
                        false,
                    );
                };
                let Some(level_u64) = req.get("level").and_then(Value::as_u64) else {
                    return (
                        Reply::Now(err_reply("Missing or invalid 'level' (expected 0..=100)")),
                        false,
                    );
                };
                let level = level_u64.min(100) as u8;
                let actions = self.policy.set_volume(stream, level);
                self.apply_and_sync(&actions, true);
                Reply::Now(ok_reply(
                    serde_json::to_value(self.state()).unwrap_or(Value::Null),
                ))
            }
            "set-ringer" => {
                let Some(mode_str) = req.get("mode").and_then(Value::as_str) else {
                    return (Reply::Now(err_reply("Missing 'mode' field")), false);
                };
                let Some(mode) = RingerMode::parse(mode_str) else {
                    return (
                        Reply::Now(err_reply(
                            "Invalid ringer mode (expected normal, vibrate, or silent)",
                        )),
                        false,
                    );
                };
                let actions = self.policy.set_ringer(mode);
                self.apply_and_sync(&actions, true);
                Reply::Now(ok_reply(
                    serde_json::to_value(self.state()).unwrap_or(Value::Null),
                ))
            }
            "set-route" => {
                let Some(route_str) = req.get("route").and_then(Value::as_str) else {
                    return (Reply::Now(err_reply("Missing 'route' field")), false);
                };
                let Some(route) = Route::parse(route_str) else {
                    return (
                        Reply::Now(err_reply(
                            "Invalid route (expected earpiece, speaker, headset, or bluetooth)",
                        )),
                        false,
                    );
                };
                match self.policy.set_route(route) {
                    Ok(actions) => {
                        self.apply_and_sync(&actions, false);
                        Reply::Now(ok_reply(
                            serde_json::to_value(self.state()).unwrap_or(Value::Null),
                        ))
                    }
                    Err(reason) => Reply::Now(err_reply(reason)),
                }
            }
            "set-mute" => {
                let Some(muted) = req.get("muted").and_then(Value::as_bool) else {
                    return (Reply::Now(err_reply("Missing boolean 'muted' field")), false);
                };
                let actions = self.policy.set_mute(muted);
                self.apply_and_sync(&actions, false);
                Reply::Now(ok_reply(
                    serde_json::to_value(self.state()).unwrap_or(Value::Null),
                ))
            }
            "volume-step" => {
                let dir_str = req
                    .get("direction")
                    .and_then(Value::as_str)
                    .or_else(|| req.get("key").and_then(Value::as_str));
                let key = match dir_str {
                    Some("up") => VolumeKey::Up,
                    Some("down") => VolumeKey::Down,
                    _ => {
                        return (
                            Reply::Now(err_reply("Missing or invalid 'direction' (expected up or down)")),
                            false,
                        );
                    }
                };
                let step = req
                    .get("step")
                    .and_then(Value::as_u64)
                    .map(|v| v.clamp(1, 50) as u8)
                    .unwrap_or(DEFAULT_VOLUME_STEP);
                self.keys += 1;
                let actions = self.policy.handle_volume_key(key, step);
                self.apply_and_sync(&actions, true);
                Reply::Now(ok_reply(
                    serde_json::to_value(self.state()).unwrap_or(Value::Null),
                ))
            }
            _ => Reply::Now(err_reply("Unsupported action")),
        };

        let changed = self.last_state_json != before;
        (reply, changed)
    }

    /// Read one bounded newline-terminated JSON line from `reader` and dispatch it.
    pub fn handle_line(&mut self, reader: impl BufRead) -> io::Result<(Reply, bool)> {
        let mut buf = Vec::new();
        reader.take(MAX_LINE_BYTES + 1).read_until(b'\n', &mut buf)?;
        if buf.is_empty() || buf.len() as u64 > MAX_LINE_BYTES || buf.last() != Some(&b'\n') {
            return Ok((Reply::Now(err_reply("Invalid request frame")), false));
        }
        let Ok(req) = serde_json::from_slice::<Value>(&buf) else {
            return Ok((Reply::Now(err_reply("Invalid JSON request")), false));
        };
        Ok(self.handle_request(&req))
    }
}

/// The owner's group may talk to it, as with the other services.
#[cfg(unix)]
fn set_socket_group(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let name = env::var("AZULEJO_AUDIO_GROUP").unwrap_or_else(|_| "wheel".into());
    let (Ok(name), Ok(path)) = (
        std::ffi::CString::new(name),
        std::ffi::CString::new(path.as_os_str().as_bytes()),
    ) else {
        return;
    };
    // SAFETY: both are NUL-terminated, and the group is read before any other call.
    unsafe {
        let group = libc::getgrnam(name.as_ptr());
        if !group.is_null() {
            libc::chown(path.as_ptr(), u32::MAX, (*group).gr_gid);
        }
    }
}

/// Watches state file parent directories via Linux `inotify` so `azulejo-audiod`
/// wakes immediately when modem or alarm state changes instead of polling at 4 Hz.
#[cfg(target_os = "linux")]
struct StateFileWatcher {
    fd: std::os::fd::RawFd,
    parents: Vec<PathBuf>,
    watches: std::collections::HashMap<PathBuf, (libc::c_int, u32)>,
}

#[cfg(target_os = "linux")]
impl StateFileWatcher {
    const PARENT_MASK: u32 = libc::IN_CLOSE_WRITE
        | libc::IN_MOVED_TO
        | libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF;
    const ANCESTOR_MASK: u32 = libc::IN_CREATE | libc::IN_MOVED_TO;

    fn new(state_files: &[PathBuf]) -> io::Result<Self> {
        // SAFETY: `inotify_init1` takes only flag bits and returns a new fd or -1.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let parents = state_files
            .iter()
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .collect();
        let mut watcher = Self {
            fd,
            parents,
            watches: std::collections::HashMap::new(),
        };
        watcher.sync_watches();
        Ok(watcher)
    }

    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.fd
    }

    fn all_parents_watched(&self) -> bool {
        self.parents
            .iter()
            .all(|p| p.is_dir() && self.watches.contains_key(p))
    }

    fn sync_watches(&mut self) {
        use std::{collections::HashMap, os::unix::ffi::OsStrExt};

        let mut desired: HashMap<PathBuf, u32> = HashMap::new();
        for parent in &self.parents {
            if parent.is_dir() {
                *desired.entry(parent.clone()).or_insert(0) |= Self::PARENT_MASK;
            } else {
                let mut ancestor = parent.parent();
                while let Some(dir) = ancestor {
                    if dir.is_dir() {
                        *desired.entry(dir.to_path_buf()).or_insert(0) |= Self::ANCESTOR_MASK;
                        break;
                    }
                    ancestor = dir.parent();
                }
            }
        }

        // Remove watches that are no longer needed.
        self.watches.retain(|path, (wd, _)| {
            if desired.contains_key(path) {
                true
            } else {
                // SAFETY: `self.fd` and `*wd` are valid descriptors from this instance.
                unsafe {
                    libc::inotify_rm_watch(self.fd, *wd);
                }
                false
            }
        });

        // Add or update desired watches.
        for (path, mask) in desired {
            if self
                .watches
                .get(&path)
                .is_some_and(|&(_, current_mask)| current_mask == mask)
            {
                continue;
            }
            let Ok(cpath) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
                continue;
            };
            // SAFETY: `self.fd` is a valid inotify fd and `cpath` is NUL-terminated.
            let wd = unsafe { libc::inotify_add_watch(self.fd, cpath.as_ptr(), mask) };
            if wd >= 0 {
                self.watches.insert(path, (wd, mask));
            }
        }
    }

    fn drain_and_refresh(&mut self) {
        let mut buf = [0u8; 4096];
        loop {
            // SAFETY: `buf` is a valid writable buffer and `self.fd` is non-blocking.
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
        }
        self.sync_watches();
    }
}

#[cfg(target_os = "linux")]
impl Drop for StateFileWatcher {
    fn drop(&mut self) {
        // SAFETY: `self.fd` is owned exclusively by `StateFileWatcher`.
        unsafe {
            libc::close(self.fd);
        }
    }
}

/// Unix domain socket server hosting `AudioService`.
#[cfg(unix)]
pub struct UnixServer<B: AudioBackend> {
    service: AudioService<B>,
    listener: std::os::unix::net::UnixListener,
    subscribers: Vec<std::os::unix::net::UnixStream>,
    last_modem_poll: Instant,
    #[cfg(target_os = "linux")]
    watcher: Option<StateFileWatcher>,
}

#[cfg(unix)]
impl<B: AudioBackend> UnixServer<B> {
    pub fn bind(service: AudioService<B>) -> io::Result<Self> {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        let sock_path = service.paths().socket_path();
        let _ = fs::remove_file(&sock_path);
        let listener = UnixListener::bind(&sock_path)?;
        let _ = fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o660));
        set_socket_group(&sock_path);
        listener.set_nonblocking(true)?;
        #[cfg(target_os = "linux")]
        let watcher = StateFileWatcher::new(&[
            service.paths().modem_state_path.clone(),
            service.paths().alarm_state_path.clone(),
        ])
        .ok();
        Ok(Self {
            service,
            listener,
            subscribers: Vec::new(),
            last_modem_poll: Instant::now() - MODEM_POLL_INTERVAL,
            #[cfg(target_os = "linux")]
            watcher,
        })
    }

    pub fn service(&self) -> &AudioService<B> {
        &self.service
    }

    pub fn service_mut(&mut self) -> &mut AudioService<B> {
        &mut self.service
    }

    /// Recommended idle `poll(2)` timeout for daemon mode (`None` = sleep at 0 Hz).
    pub fn recommended_poll_timeout(&self) -> Option<Duration> {
        #[cfg(target_os = "linux")]
        {
            compute_idle_poll_timeout(
                self.watcher.is_some(),
                self.watcher
                    .as_ref()
                    .is_some_and(StateFileWatcher::all_parents_watched),
                self.service.backend().is_present(),
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            compute_idle_poll_timeout(false, false, self.service.backend().is_present())
        }
    }

    fn broadcast(&mut self) {
        if self.subscribers.is_empty() {
            return;
        }
        let line = format!("{}\n", self.service.state_json());
        self.subscribers
            .retain_mut(|stream| stream.write_all(line.as_bytes()).is_ok());
    }

    fn handle_client(&mut self, mut stream: std::os::unix::net::UnixStream) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT));

        let result = {
            let reader = BufReader::new(&stream);
            self.service.handle_line(reader)
        };

        match result {
            Ok((Reply::Now(val), changed)) => {
                let _ = writeln!(stream, "{val}");
                if changed {
                    self.broadcast();
                }
            }
            Ok((Reply::Subscribed, _)) => {
                if self.subscribers.len() >= MAX_SUBSCRIBERS {
                    let _ = writeln!(stream, "{}", err_reply("Too many subscribers"));
                    return;
                }
                let ack = ok_reply(json!({ "subscribed": true }));
                let snapshot = self.service.state_json();
                if writeln!(stream, "{ack}").is_ok()
                    && writeln!(stream, "{snapshot}").is_ok()
                    && stream.set_nonblocking(true).is_ok()
                {
                    self.subscribers.push(stream);
                }
            }
            Err(_) => {}
        }
    }

    /// Run one poll + dispatch iteration, waiting up to `timeout`.
    pub fn step(&mut self, timeout: Duration) {
        let _ = self.step_with_wake(Some(timeout), None);
    }

    /// Run one poll + dispatch iteration, optionally waking immediately on `wake_fd`.
    /// Returns `true` if `wake_fd` signaled shutdown.
    pub fn step_with_wake(
        &mut self,
        timeout: Option<Duration>,
        wake_fd: Option<std::os::fd::RawFd>,
    ) -> bool {
        use std::os::fd::AsRawFd;

        let mut fds = vec![libc::pollfd {
            fd: self.listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        let wake_idx = wake_fd.map(|fd| {
            let idx = fds.len();
            fds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
            idx
        });
        #[cfg(target_os = "linux")]
        let watcher_idx = self.watcher.as_ref().map(|w| {
            let idx = fds.len();
            fds.push(libc::pollfd {
                fd: w.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
            idx
        });
        for fd in self.service.backend().poll_fds() {
            fds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let ms = match timeout {
            Some(d) => d.as_millis().min(i32::MAX as u128) as libc::c_int,
            None => -1,
        };
        // SAFETY: `fds` is a valid contiguous slice of `pollfd` for the duration of the call.
        unsafe {
            libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms);
        }

        if wake_idx.is_some_and(|i| fds[i].revents != 0) {
            return true;
        }

        // Accept all queued client connections.
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => self.handle_client(stream),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }

        // Drain hardware volume keys.
        let mut changed = self.service.poll_keys();

        // Check inotify state file notifications on Linux.
        let mut state_files_dirty = false;
        #[cfg(target_os = "linux")]
        if let Some(idx) = watcher_idx {
            if fds[idx].revents != 0 {
                if let Some(w) = self.watcher.as_mut() {
                    w.drain_and_refresh();
                }
                state_files_dirty = true;
            }
        }

        let poll_interval = {
            #[cfg(target_os = "linux")]
            {
                if self.watcher.is_some() {
                    RECOVERY_POLL_INTERVAL
                } else {
                    MODEM_POLL_INTERVAL
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                MODEM_POLL_INTERVAL
            }
        };

        if state_files_dirty || self.last_modem_poll.elapsed() >= poll_interval {
            self.last_modem_poll = Instant::now();
            if self.service.poll_modem() {
                changed = true;
            }
            self.service.poll_ring();
        }

        if changed {
            self.broadcast();
        }
        false
    }

    /// Run the server loop until `shutdown` is set to `true`.
    pub fn run_until(&mut self, shutdown: Arc<AtomicBool>) {
        while !shutdown.load(Ordering::Relaxed) {
            self.step(MODEM_POLL_INTERVAL);
        }
        let _ = fs::remove_file(self.service.paths().socket_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_poll_timeout_is_infinite_when_inotify_and_backend_ready() {
        assert_eq!(compute_idle_poll_timeout(true, true, true), None);
        assert_eq!(
            compute_idle_poll_timeout(true, false, true),
            Some(RECOVERY_POLL_INTERVAL)
        );
        assert_eq!(
            compute_idle_poll_timeout(true, true, false),
            Some(RECOVERY_POLL_INTERVAL)
        );
        assert_eq!(
            compute_idle_poll_timeout(false, false, true),
            Some(FALLBACK_POLL_INTERVAL)
        );
    }
}
