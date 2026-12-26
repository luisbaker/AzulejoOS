// SPDX-License-Identifier: MIT
//! Command dispatcher and atomic state persistence for `azulejo-updated`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{json, Value};

use crate::{
    state::{Manifest, Slot, UpdaterMachine, DEFAULT_BOOT_ATTEMPTS},
    verify,
};

pub enum Reply {
    Response(Value),
    Subscribe,
}

fn ok(result: Value) -> Value {
    json!({ "ok": true, "result": result })
}

fn err(message: impl AsRef<str>) -> Value {
    json!({ "ok": false, "error": message.as_ref() })
}

/// Atomically writes bytes to `path` via a temporary file in the same directory.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let pid = std::process::id();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state");
    let tmp = dir.join(format!(".{name}.{pid}.tmp"));
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644));
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

pub struct UpdaterService {
    machine: UpdaterMachine,
    state_file: PathBuf,
    persist_file: PathBuf,
}

impl UpdaterService {
    pub fn open(
        device: String,
        current_version: String,
        active_slot: Slot,
        state_file: PathBuf,
        persist_file: PathBuf,
    ) -> io::Result<Self> {
        let machine = fs::read_to_string(&persist_file)
            .ok()
            .and_then(|raw| serde_json::from_str::<UpdaterMachine>(&raw).ok())
            .unwrap_or_else(|| UpdaterMachine::new(device, current_version, active_slot));
        let svc = Self {
            machine,
            state_file,
            persist_file,
        };
        svc.sync_files()?;
        Ok(svc)
    }

    pub fn machine(&self) -> &UpdaterMachine {
        &self.machine
    }

    /// Runs a boot-health tick on startup when a slot is pending confirmation.
    pub fn boot_tick(&mut self) -> io::Result<()> {
        self.machine.on_boot();
        self.sync_files()
    }

    /// Returns the public JSON status snapshot (zero PII or secrets).
    pub fn status(&self) -> Value {
        json!({
            "device": self.machine.device,
            "current_version": self.machine.current_version,
            "active_slot": self.machine.active_slot,
            "rollback_pending": self.machine.rollback_pending,
            "state": self.machine.state,
        })
    }

    pub fn sync_files(&self) -> io::Result<()> {
        let persisted = serde_json::to_vec_pretty(&self.machine)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic(&self.persist_file, &persisted)?;
        let snapshot = serde_json::to_vec_pretty(&self.status())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic(&self.state_file, &snapshot)?;
        Ok(())
    }

    /// Handles a single JSON request line. Returns `(reply, state_changed)`.
    pub fn handle(&mut self, request: &Value, privileged: bool) -> (Reply, bool) {
        let action = request["action"].as_str().unwrap_or("");
        match action {
            "status" => (Reply::Response(ok(self.status())), false),
            "subscribe" => (Reply::Subscribe, false),
            "stage-manifest" | "verify-file" | "arm-boot" | "boot-tick" | "confirm-boot" | "reset"
                if !privileged =>
            {
                (
                    Reply::Response(err("Permission denied for privileged updater action")),
                    false,
                )
            }
            "stage-manifest" => {
                let manifest_val = if request.get("manifest").is_some() {
                    request["manifest"].clone()
                } else {
                    request.clone()
                };
                let manifest: Manifest = match serde_json::from_value(manifest_val) {
                    Ok(m) => m,
                    Err(e) => return (Reply::Response(err(format!("Invalid manifest JSON: {e}"))), false),
                };
                match self.machine.stage_manifest(manifest) {
                    Ok(()) => self.commit_reply(),
                    Err(e) => (Reply::Response(err(e.to_string())), false),
                }
            }
            "verify-file" => {
                let Some(path_str) = request["path"].as_str().filter(|p| !p.is_empty()) else {
                    return (Reply::Response(err("Missing file path to verify")), false);
                };
                if let Err(e) = self.machine.begin_verify() {
                    return (Reply::Response(err(e.to_string())), false);
                }
                let _ = self.sync_files();
                match verify::hash_file(Path::new(path_str)) {
                    Ok((hex, size)) => match self.machine.finish_verify(&hex, size) {
                        Ok(_) => {
                            if request["arm_boot"].as_bool().unwrap_or(false) {
                                let attempts = request["attempts"]
                                    .as_u64()
                                    .and_then(|n| u8::try_from(n).ok())
                                    .unwrap_or(DEFAULT_BOOT_ATTEMPTS);
                                if let Err(e) = self.machine.arm_boot(attempts) {
                                    let _ = self.sync_files();
                                    return (Reply::Response(err(e.to_string())), true);
                                }
                            }
                            self.commit_reply()
                        }
                        Err(e) => {
                            let _ = self.sync_files();
                            (Reply::Response(err(e.to_string())), true)
                        }
                    },
                    Err(e) => {
                        let _ = self.machine.finish_verify("", 0);
                        let _ = self.sync_files();
                        (
                            Reply::Response(err(format!("Could not read update file: {e}"))),
                            true,
                        )
                    }
                }
            }
            "arm-boot" => {
                let attempts = request["attempts"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .unwrap_or(DEFAULT_BOOT_ATTEMPTS);
                match self.machine.arm_boot(attempts) {
                    Ok(()) => self.commit_reply(),
                    Err(e) => (Reply::Response(err(e.to_string())), false),
                }
            }
            "boot-tick" => {
                self.machine.on_boot();
                self.commit_reply()
            }
            "confirm-boot" => match self.machine.confirm_boot() {
                Ok(()) => self.commit_reply(),
                Err(e) => (Reply::Response(err(e.to_string())), false),
            },
            "reset" => {
                self.machine.reset();
                self.commit_reply()
            }
            _ => (Reply::Response(err("Unknown action")), false),
        }
    }

    fn commit_reply(&self) -> (Reply, bool) {
        match self.sync_files() {
            Ok(()) => (Reply::Response(ok(self.status())), true),
            Err(e) => (
                Reply::Response(err(format!("Failed to persist updater state: {e}"))),
                false,
            ),
        }
    }
}
