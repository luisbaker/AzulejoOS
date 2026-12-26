// SPDX-License-Identifier: MIT
//! Internal IPC protocol (`docs/INTERNAL-API.md`) and Unix stream socket server
//! for `azulejo-alarmd`.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Value};

use crate::{
    rtc::{RtcWake, DEFAULT_RTC_WAKEALARM},
    schedule::{Alarm, Repeat, Scheduler, DEFAULT_SNOOZE_S},
};

pub const DEFAULT_RUN_DIR: &str = "/run/azulejo-alarms";
pub const DEFAULT_STORE_PATH: &str = "/var/lib/azulejo/alarms.json";
pub const MAX_LINE_BYTES: usize = 1024 * 1024;
pub const MAX_SUBSCRIBERS: usize = 16;

pub fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(u64::MAX as u128) as u64)
}

/// Computes the `poll(2)` timeout in milliseconds until the next scheduled alarm.
///
/// - When `next_trigger_s` is `None` and `max_interval` is `None`, returns `-1`
///   (sleep indefinitely at 0 Hz until a socket request or shutdown signal arrives).
/// - When an alarm is already due (`next_trigger_s * 1000 <= now_ms`), returns `0`.
/// - Otherwise returns `(next_trigger_s * 1000 - now_ms)` clamped to `i32::MAX`,
///   optionally capped by `max_interval` when a caller requests bounded polling.
pub fn compute_poll_timeout_ms(
    next_trigger_s: Option<u64>,
    now_ms: u64,
    max_interval: Option<Duration>,
) -> i32 {
    let cap_ms = max_interval
        .filter(|d| !d.is_zero())
        .map(|d| d.as_millis().clamp(1, i32::MAX as u128) as i32);

    match next_trigger_s {
        None => cap_ms.unwrap_or(-1),
        Some(target_s) => {
            let target_ms = target_s.saturating_mul(1000);
            let remaining = target_ms.saturating_sub(now_ms).min(i32::MAX as u64) as i32;
            match cap_ms {
                Some(cap) => remaining.min(cap),
                None => remaining,
            }
        }
    }
}

/// Reply outcome for a single IPC request.
pub enum Reply {
    Json(Value),
    Subscribe,
}

/// Stateful alarm service combining persistent [`Scheduler`] and [`RtcWake`].
pub struct AlarmService {
    pub scheduler: Scheduler,
    pub rtc: RtcWake,
    pub store_path: PathBuf,
}

impl AlarmService {
    pub fn new(store_path: PathBuf, rtc_path: PathBuf) -> Self {
        let scheduler = Scheduler::load(&store_path);
        let rtc = RtcWake::open(rtc_path);
        Self {
            scheduler,
            rtc,
            store_path,
        }
    }

    pub fn state_value(&self, now_s: u64) -> Value {
        let snap = self.scheduler.snapshot(now_s, self.rtc.is_available());
        serde_json::to_value(&snap).unwrap_or_else(|_| json!({}))
    }

    /// Synchronizes the RTC wakealarm with the earliest upcoming `wake_device == true` alarm.
    pub fn sync_rtc(&mut self, now_s: u64) {
        let next = self.scheduler.next_wake_epoch_s(now_s);
        self.rtc.program(next);
    }

    /// Advances the scheduler clock to `now_s`, persisting and reprogramming RTC if any alarm fired.
    pub fn tick(&mut self, now_s: u64) -> Vec<Alarm> {
        let fired = self.scheduler.tick(now_s);
        if !fired.is_empty() {
            let _ = self.scheduler.save(&self.store_path);
            self.sync_rtc(now_s);
        }
        fired
    }

    /// Handles one parsed JSON request according to `docs/INTERNAL-API.md`.
    pub fn handle_request(&mut self, req: &Value, now_s: u64, privileged: bool) -> Reply {
        let Some(action) = req.get("action").and_then(Value::as_str) else {
            return Reply::Json(err("Missing action"));
        };
        match action {
            "status" => Reply::Json(ok(self.state_value(now_s))),
            "subscribe" => Reply::Subscribe,
            "set" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let alarm = match read_alarm(req, now_s) {
                    Ok(a) => a,
                    Err(why) => return Reply::Json(err(why)),
                };
                if let Err(msg) = self.scheduler.set(alarm.clone()) {
                    return Reply::Json(err(msg));
                }
                if let Err(e) = self.scheduler.save(&self.store_path) {
                    return Reply::Json(err(&format!("Failed to persist alarm: {e}")));
                }
                self.sync_rtc(now_s);
                Reply::Json(ok(json!({
                    "alarm": alarm,
                    "next_wake_epoch_s": self.scheduler.next_wake_epoch_s(now_s),
                })))
            }
            "replace" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let Some(owner) = req.get("owner").and_then(Value::as_str) else {
                    return Reply::Json(err("Missing 'owner' field"));
                };
                let Some(list) = req.get("alarms").and_then(Value::as_array) else {
                    return Reply::Json(err("Missing 'alarms' list"));
                };
                let alarms: Result<Vec<_>, _> = list
                    .iter()
                    .map(|a| {
                        let mut a = a.clone();
                        if let Some(a) = a.as_object_mut() {
                            a.insert("owner".into(), owner.into());
                        }
                        read_alarm(&a, now_s)
                    })
                    .collect();
                if let Err(why) = alarms.and_then(|a| self.scheduler.replace_owner(owner, a)) {
                    return Reply::Json(err(why));
                }
                if let Err(e) = self.scheduler.save(&self.store_path) {
                    return Reply::Json(err(&format!("Failed to persist alarms: {e}")));
                }
                self.sync_rtc(now_s);
                Reply::Json(ok(json!({
                    "count": list.len(),
                    "next_wake_epoch_s": self.scheduler.next_wake_epoch_s(now_s),
                })))
            }
            "cancel" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let Some(id) = req.get("id").and_then(Value::as_str) else {
                    return Reply::Json(err("Missing 'id' field"));
                };
                if !self.scheduler.cancel(id) {
                    return Reply::Json(err("No alarm with that id"));
                }
                let _ = self.scheduler.save(&self.store_path);
                self.sync_rtc(now_s);
                Reply::Json(ok(json!({
                    "canceled": id,
                    "next_wake_epoch_s": self.scheduler.next_wake_epoch_s(now_s),
                })))
            }
            "dismiss" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let Some(id) = req.get("id").and_then(Value::as_str) else {
                    return Reply::Json(err("Missing 'id' field"));
                };
                if !self.scheduler.dismiss(id) {
                    return Reply::Json(err("No ringing alarm with that id"));
                }
                let _ = self.scheduler.save(&self.store_path);
                self.sync_rtc(now_s);
                Reply::Json(ok(json!({ "dismissed": id })))
            }
            "snooze" => {
                if !privileged {
                    return Reply::Json(err("Permission denied"));
                }
                let Some(id) = req.get("id").and_then(Value::as_str) else {
                    return Reply::Json(err("Missing 'id' field"));
                };
                let override_snooze = req.get("snooze_s").and_then(Value::as_u64);
                let Some(alarm) = self.scheduler.snooze(id, now_s, override_snooze) else {
                    return Reply::Json(err("No ringing alarm with that id"));
                };
                let _ = self.scheduler.save(&self.store_path);
                self.sync_rtc(now_s);
                Reply::Json(ok(json!({
                    "alarm": alarm,
                    "next_wake_epoch_s": self.scheduler.next_wake_epoch_s(now_s),
                })))
            }
            _ => Reply::Json(err("Unknown action")),
        }
    }
}

/// An alarm in a request. One that repeats needs no time of its own.
fn read_alarm(req: &Value, now_s: u64) -> Result<Alarm, &'static str> {
    let text = |k: &str| req.get(k).and_then(Value::as_str);
    let id = text("id").ok_or("Missing 'id' field")?.to_string();
    let owner = text("owner").ok_or("Missing 'owner' field")?.to_string();
    let repeat: Option<Repeat> = match req.get("repeat") {
        None | Some(Value::Null) => None,
        Some(r) => Some(serde_json::from_value(r.clone()).map_err(|_| "Alarm repeat is not valid")?),
    };
    let trigger = req.get("trigger_epoch_s").and_then(Value::as_u64);
    let next = repeat.as_ref().filter(|r| r.hour < 24 && r.minute < 60).and_then(|r| r.next(now_s));
    Ok(Alarm {
        id,
        owner,
        trigger_epoch_s: next.or(trigger).ok_or("Missing numeric 'trigger_epoch_s' field")?,
        label: text("label").unwrap_or("").to_string(),
        wake_device: req.get("wake_device").and_then(Value::as_bool).unwrap_or(true),
        snooze_s: req.get("snooze_s").and_then(Value::as_u64).unwrap_or(DEFAULT_SNOOZE_S),
        repeat,
        snoozed: false,
    })
}

/// What anyone on the phone may read: when, and never what for.
fn public(state: &Value) -> Value {
    let mut v = state.clone();
    for list in ["alarms", "ringing"] {
        for a in v[list].as_array_mut().into_iter().flatten() {
            if let Some(a) = a.as_object_mut() {
                a.remove("label");
            }
        }
    }
    v
}

fn ok(result: Value) -> Value {
    json!({ "ok": true, "result": result })
}

fn err(message: &str) -> Value {
    json!({ "ok": false, "error": message })
}

/// Configuration for running the Unix socket server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub run_dir: PathBuf,
    pub store_path: PathBuf,
    pub rtc_path: PathBuf,
    /// Optional upper bound on `poll(2)` timeout. `Duration::ZERO` (the default)
    /// sleeps dynamically until the next scheduled alarm (or indefinitely when none).
    pub tick_interval: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            run_dir: PathBuf::from(DEFAULT_RUN_DIR),
            store_path: PathBuf::from(DEFAULT_STORE_PATH),
            rtc_path: PathBuf::from(DEFAULT_RTC_WAKEALARM),
            tick_interval: Duration::ZERO,
        }
    }
}

#[cfg(unix)]
pub fn run_server(
    config: ServerConfig,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<()> {
    run_server_with_wake(config, stop, None)
}

#[cfg(unix)]
pub fn run_server_with_wake(
    config: ServerConfig,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    wake_fd: Option<std::os::fd::RawFd>,
) -> std::io::Result<()> {
    use std::{
        fs,
        io::{Read, Write},
        os::{
            fd::{AsRawFd, RawFd},
            unix::{
                fs::PermissionsExt,
                net::{UnixListener, UnixStream},
            },
        },
        sync::atomic::Ordering,
    };

    use crate::store::replace;

    fs::create_dir_all(&config.run_dir)?;
    fs::set_permissions(&config.run_dir, fs::Permissions::from_mode(0o755))?;

    let state_path = config.run_dir.join("state.json");
    let socket_path = config.run_dir.join("socket");
    let _ = fs::remove_file(&socket_path);

    let mut service = AlarmService::new(config.store_path, config.rtc_path);
    let now = now_epoch_s();
    service.tick(now);
    service.sync_rtc(now);

    let listener = UnixListener::bind(&socket_path)?;
    fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o660))?;
    set_socket_group(&socket_path);
    listener.set_nonblocking(true)?;

    let mut subscribers: Vec<UnixStream> = Vec::new();
    let mut last_snapshot = service.state_value(now);
    let mut last_broadcast = String::new();
    replace(&state_path, public(&last_snapshot).to_string().as_bytes(), 0o644)?;

    let max_interval = (!config.tick_interval.is_zero()).then_some(config.tick_interval);

    while !stop.load(Ordering::Relaxed) {
        let now = now_epoch_s();
        service.tick(now);

        let snapshot = service.state_value(now);
        if snapshot != last_snapshot {
            let _ = replace(&state_path, public(&snapshot).to_string().as_bytes(), 0o644);
            last_snapshot = snapshot;
        }

        if !subscribers.is_empty() {
            let line = json!({ "event": "status", "status": &last_snapshot }).to_string();
            if line != last_broadcast {
                let wire = format!("{line}\n");
                subscribers.retain(|c| (&*c).write_all(wire.as_bytes()).is_ok());
                last_broadcast = line;
            }
        }

        let mut fds: Vec<libc::pollfd> = Vec::with_capacity(2 + subscribers.len());
        fds.push(libc::pollfd {
            fd: listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
        let wake_idx = wake_fd.map(|fd: RawFd| {
            let idx = fds.len();
            fds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
            idx
        });
        let subs_start = fds.len();
        for sub in &subscribers {
            fds.push(libc::pollfd {
                fd: sub.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }

        let timeout_ms = compute_poll_timeout_ms(
            service.scheduler.next_trigger_epoch_s(),
            now_epoch_ms(),
            max_interval,
        );

        let rc = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout_ms) };
        if rc < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }

        if wake_idx.is_some_and(|i| fds[i].revents != 0) {
            stop.store(true, Ordering::Relaxed);
            break;
        }

        if fds[subs_start..].iter().any(|f| f.revents != 0) {
            subscribers.retain(|c| !matches!((&*c).read(&mut [0u8; 64]), Ok(0)));
        }

        while let Ok((client, _)) = listener.accept() {
            if let Err(e) = handle_client(client, &mut service, &mut subscribers) {
                eprintln!("azulejo-alarmd: client error: {}", e.kind());
            }
        }
    }

    let _ = fs::remove_file(&socket_path);
    let _ = fs::remove_file(&state_path);
    Ok(())
}

#[cfg(unix)]
fn handle_client(
    client: std::os::unix::net::UnixStream,
    service: &mut AlarmService,
    subscribers: &mut Vec<std::os::unix::net::UnixStream>,
) -> std::io::Result<()> {
    use std::io::{BufRead, BufReader, Read, Write};

    client.set_nonblocking(false)?;
    client.set_read_timeout(Some(Duration::from_secs(2)))?;
    client.set_write_timeout(Some(Duration::from_secs(2)))?;

    let mut line = String::new();
    BufReader::new((&client).take(MAX_LINE_BYTES as u64)).read_line(&mut line)?;
    let req: Value = match serde_json::from_str(&line) {
        Ok(v) => v,
        Err(_) => {
            return writeln!(&client, "{}", err("Invalid JSON request"));
        }
    };

    let now = now_epoch_s();
    let privileged = peer_is_privileged(&client);
    match service.handle_request(&req, now, privileged) {
        Reply::Json(answer) => writeln!(&client, "{answer}"),
        Reply::Subscribe => {
            if subscribers.len() >= MAX_SUBSCRIBERS {
                return writeln!(&client, "{}", err("Too many subscribers"));
            }
            writeln!(&client, "{}", ok(json!({ "subscribed": true })))?;
            let event = json!({ "event": "status", "status": service.state_value(now) });
            writeln!(&client, "{event}")?;
            client.set_nonblocking(true)?;
            subscribers.push(client);
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
fn peer_is_privileged(stream: &std::os::unix::net::UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &raw mut len,
        )
    };
    if rc != 0 {
        return false;
    }
    let my_uid = unsafe { libc::geteuid() };
    if cred.uid == 0 || cred.uid == my_uid {
        return true;
    }
    let group_name = std::env::var("AZULEJO_ALARMS_GROUP").unwrap_or_else(|_| "wheel".into());
    if let Ok(cname) = std::ffi::CString::new(group_name) {
        unsafe {
            let grp = libc::getgrnam(cname.as_ptr());
            if !grp.is_null() {
                let wanted = (*grp).gr_gid;
                return cred.gid == wanted || peer_groups(stream).contains(&wanted);
            }
        }
    }
    false
}

/// The other groups of who is at the other end: the owner's own is another.
#[cfg(target_os = "linux")]
fn peer_groups(stream: &std::os::unix::net::UnixStream) -> Vec<libc::gid_t> {
    use std::os::fd::AsRawFd;
    let mut groups: Vec<libc::gid_t> = vec![0; 256];
    let mut len = std::mem::size_of_val(groups.as_slice()) as libc::socklen_t;
    // SAFETY: the pointer and the length are the vector's.
    let rc = unsafe {
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERGROUPS, groups.as_mut_ptr().cast(), &raw mut len)
    };
    groups.truncate(if rc == 0 { len as usize / std::mem::size_of::<libc::gid_t>() } else { 0 });
    groups
}

#[cfg(all(unix, not(target_os = "linux")))]
fn peer_is_privileged(_stream: &std::os::unix::net::UnixStream) -> bool {
    true
}

#[cfg(unix)]
fn set_socket_group(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt;
    let group_name = std::env::var("AZULEJO_ALARMS_GROUP").unwrap_or_else(|_| "wheel".into());
    let (Ok(cname), Ok(cpath)) = (
        std::ffi::CString::new(group_name),
        std::ffi::CString::new(path.as_os_str().as_bytes()),
    ) else {
        return;
    };
    unsafe {
        let grp = libc::getgrnam(cname.as_ptr());
        if !grp.is_null() {
            libc::chown(cpath.as_ptr(), u32::MAX, (*grp).gr_gid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_poll_timeout_blocks_indefinitely_when_no_alarms() {
        assert_eq!(compute_poll_timeout_ms(None, 1_000_000, None), -1);
        assert_eq!(
            compute_poll_timeout_ms(None, 1_000_000, Some(Duration::ZERO)),
            -1
        );
        assert_eq!(
            compute_poll_timeout_ms(None, 1_000_000, Some(Duration::from_millis(40))),
            40
        );
    }

    #[test]
    fn dynamic_poll_timeout_computes_exact_remaining_ms() {
        // Target at 1005s, now at 1000.250s -> 4750ms remaining.
        assert_eq!(compute_poll_timeout_ms(Some(1005), 1_000_250, None), 4_750);
        // Already due or overdue -> 0ms.
        assert_eq!(compute_poll_timeout_ms(Some(1000), 1_000_000, None), 0);
        assert_eq!(compute_poll_timeout_ms(Some(999), 1_000_500, None), 0);
        // Far future -> clamped safely to i32::MAX without overflow.
        assert_eq!(
            compute_poll_timeout_ms(Some(10_000_000), 1_000_000, None),
            i32::MAX
        );
        // Optional cap limits long waits while keeping short waits exact.
        assert_eq!(
            compute_poll_timeout_ms(Some(1010), 1_000_000, Some(Duration::from_millis(500))),
            500
        );
        assert_eq!(
            compute_poll_timeout_ms(Some(1000), 999_800, Some(Duration::from_millis(500))),
            200
        );
    }

    #[test]
    fn default_server_config_uses_unbounded_dynamic_timeout() {
        let cfg = ServerConfig::default();
        assert!(cfg.tick_interval.is_zero());
    }
}
