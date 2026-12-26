// SPDX-License-Identifier: MIT
//! Optional audio and haptic alert hooks triggered on incoming notifications.

use std::env;
use std::path::PathBuf;

use crate::store::{AlertAction, Notification};

/// Receives notification alert triggers (sound and haptics).
pub trait AlertHook: Send + Sync {
    fn trigger(&self, notification: &Notification, alert: AlertAction);
}

/// No-op hook used in unit tests or headless environments.
#[derive(Debug, Default)]
pub struct NoopAlertHook;

impl AlertHook for NoopAlertHook {
    fn trigger(&self, _notification: &Notification, _alert: AlertAction) {}
}

/// Non-blocking daemon hook that optionally pings local audio/haptic Unix sockets.
///
/// Failures or missing peer daemons are ignored so `azulejo-notifyd` never blocks
/// boot or fails when peer daemons are offline.
#[derive(Debug, Clone)]
pub struct SocketAlertHook {
    audio_socket: Option<PathBuf>,
    haptic_socket: Option<PathBuf>,
}

impl Default for SocketAlertHook {
    fn default() -> Self {
        Self::from_env()
    }
}

impl SocketAlertHook {
    /// Resolves optional audio and haptic socket paths from environment variables.
    pub fn from_env() -> Self {
        let audio_socket = env::var_os("AZULEJO_AUDIO_SOCKET")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let haptic_socket = env::var_os("AZULEJO_HAPTIC_SOCKET")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            audio_socket,
            haptic_socket,
        }
    }

    pub fn new(audio_socket: Option<PathBuf>, haptic_socket: Option<PathBuf>) -> Self {
        Self {
            audio_socket,
            haptic_socket,
        }
    }
}

#[cfg(unix)]
fn send_hook_event(path: &PathBuf, payload: &serde_json::Value) {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    if let Ok(mut stream) = UnixStream::connect(path) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = writeln!(stream, "{payload}");
    }
}

#[cfg(not(unix))]
fn send_hook_event(_path: &PathBuf, _payload: &serde_json::Value) {}

impl AlertHook for SocketAlertHook {
    fn trigger(&self, notification: &Notification, alert: AlertAction) {
        if alert.sound {
            if let Some(path) = &self.audio_socket {
                let payload = serde_json::json!({
                    "action": "play-cue",
                    "cue": "notification",
                    "category": notification.category,
                    "priority": notification.priority,
                    "id": notification.id,
                });
                send_hook_event(path, &payload);
            }
        }
        if alert.vibrate {
            if let Some(path) = &self.haptic_socket {
                let payload = serde_json::json!({
                    "action": "vibrate",
                    "pattern": "notification",
                    "category": notification.category,
                    "priority": notification.priority,
                    "id": notification.id,
                });
                send_hook_event(path, &payload);
            }
        }
    }
}
