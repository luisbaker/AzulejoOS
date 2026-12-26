// SPDX-License-Identifier: MIT
//! Pure sans-I/O OTA update and boot-health state machine.

use std::{cmp::Ordering, fmt};

use serde::{Deserialize, Serialize};

/// Default number of boot attempts allowed before automatic rollback.
pub const DEFAULT_BOOT_ATTEMPTS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    A,
    B,
}

impl Slot {
    pub fn other(self) -> Self {
        match self {
            Slot::A => Slot::B,
            Slot::B => Slot::A,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Slot::A => "a",
            Slot::B => "b",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "a" | "_a" => Some(Slot::A),
            "b" | "_b" => Some(Slot::B),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub device: String,
    pub channel: String,
    pub image_url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub min_version: String,
    pub release_notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "data", rename_all = "snake_case")]
pub enum UpdateState {
    Idle,
    Available(Manifest),
    Verifying,
    Staged {
        version: String,
        slot: Slot,
    },
    BootPending {
        version: String,
        slot: Slot,
        attempts_left: u8,
    },
    Confirmed {
        version: String,
        slot: Slot,
    },
    RolledBack {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    InvalidManifest(String),
    DeviceMismatch { expected: String, found: String },
    DowngradeRejected { current: String, target: String },
    BelowMinVersion { current: String, min_version: String },
    InvalidSha256,
    InvalidTransition(String),
    VerificationFailed(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest(msg) => write!(f, "Invalid manifest: {msg}"),
            Self::DeviceMismatch { expected, found } => {
                write!(f, "Device mismatch: expected {expected}, manifest targets {found}")
            }
            Self::DowngradeRejected { current, target } => {
                write!(f, "Downgrade rejected: target {target} is older than current {current}")
            }
            Self::BelowMinVersion { current, min_version } => {
                write!(f, "Current version {current} is below required minimum {min_version}")
            }
            Self::InvalidSha256 => write!(f, "Manifest SHA-256 must be 64 hexadecimal characters"),
            Self::InvalidTransition(msg) => write!(f, "{msg}"),
            Self::VerificationFailed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Validates that a SHA-256 string is exactly 64 ASCII hex digits.
pub fn is_valid_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parses a dot-separated numeric version (optional leading `v` and pre-release suffix).
pub fn parse_version(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().strip_prefix('v').unwrap_or(v.trim());
    let core = core.split(['-', '+']).next()?;
    if core.is_empty() {
        return None;
    }
    core.split('.').map(|part| part.parse::<u64>().ok()).collect()
}

/// Compares two dot-separated version strings numerically.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let va = parse_version(a)?;
    let vb = parse_version(b)?;
    let max_len = va.len().max(vb.len());
    for i in 0..max_len {
        let pa = *va.get(i).unwrap_or(&0);
        let pb = *vb.get(i).unwrap_or(&0);
        match pa.cmp(&pb) {
            Ordering::Equal => continue,
            ord => return Some(ord),
        }
    }
    Some(Ordering::Equal)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdaterMachine {
    pub device: String,
    pub current_version: String,
    pub active_slot: Slot,
    pub rollback_pending: bool,
    pub state: UpdateState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged_manifest: Option<Manifest>,
}

impl UpdaterMachine {
    pub fn new(device: impl Into<String>, current_version: impl Into<String>, active_slot: Slot) -> Self {
        Self {
            device: device.into(),
            current_version: current_version.into(),
            active_slot,
            rollback_pending: false,
            state: UpdateState::Idle,
            staged_manifest: None,
        }
    }

    /// Validates a manifest against the current device and version policy.
    pub fn validate_manifest(&self, manifest: &Manifest) -> Result<Manifest, UpdateError> {
        if manifest.version.trim().is_empty() {
            return Err(UpdateError::InvalidManifest("missing version".into()));
        }
        if manifest.device.trim().is_empty() {
            return Err(UpdateError::InvalidManifest("missing device".into()));
        }
        if manifest.channel.trim().is_empty() {
            return Err(UpdateError::InvalidManifest("missing channel".into()));
        }
        if manifest.image_url.trim().is_empty() {
            return Err(UpdateError::InvalidManifest("missing image_url".into()));
        }
        if manifest.size_bytes == 0 {
            return Err(UpdateError::InvalidManifest("size_bytes must be greater than zero".into()));
        }
        if manifest.device != self.device {
            return Err(UpdateError::DeviceMismatch {
                expected: self.device.clone(),
                found: manifest.device.clone(),
            });
        }
        if !is_valid_sha256(&manifest.sha256) {
            return Err(UpdateError::InvalidSha256);
        }

        let target_cmp = compare_versions(&manifest.version, &self.current_version)
            .ok_or_else(|| UpdateError::InvalidManifest("invalid version format".into()))?;
        if target_cmp == Ordering::Less {
            return Err(UpdateError::DowngradeRejected {
                current: self.current_version.clone(),
                target: manifest.version.clone(),
            });
        }

        if !manifest.min_version.trim().is_empty() {
            let min_cmp = compare_versions(&self.current_version, &manifest.min_version)
                .ok_or_else(|| UpdateError::InvalidManifest("invalid min_version format".into()))?;
            if min_cmp == Ordering::Less {
                return Err(UpdateError::BelowMinVersion {
                    current: self.current_version.clone(),
                    min_version: manifest.min_version.clone(),
                });
            }
            let target_vs_min = compare_versions(&manifest.version, &manifest.min_version)
                .ok_or_else(|| UpdateError::InvalidManifest("invalid version comparison".into()))?;
            if target_vs_min == Ordering::Less {
                return Err(UpdateError::DowngradeRejected {
                    current: manifest.min_version.clone(),
                    target: manifest.version.clone(),
                });
            }
        }

        let mut normalized = manifest.clone();
        normalized.sha256 = normalized.sha256.to_ascii_lowercase();
        Ok(normalized)
    }

    /// Stages a validated manifest and moves the machine to `Available`.
    pub fn stage_manifest(&mut self, manifest: Manifest) -> Result<(), UpdateError> {
        if matches!(self.state, UpdateState::BootPending { .. }) {
            return Err(UpdateError::InvalidTransition(
                "Confirm or roll back the pending boot before staging a new update".into(),
            ));
        }
        let validated = self.validate_manifest(&manifest)?;
        self.staged_manifest = Some(validated.clone());
        self.state = UpdateState::Available(validated);
        Ok(())
    }

    /// Transitions `Available` into `Verifying` and returns the manifest to check.
    pub fn begin_verify(&mut self) -> Result<Manifest, UpdateError> {
        match &self.state {
            UpdateState::Available(manifest) => {
                let m = manifest.clone();
                self.state = UpdateState::Verifying;
                Ok(m)
            }
            _ => Err(UpdateError::InvalidTransition(
                "No available update manifest to verify".into(),
            )),
        }
    }

    /// Completes verification with the computed SHA-256 hex digest and byte length.
    pub fn finish_verify(&mut self, actual_sha256: &str, actual_size: u64) -> Result<Slot, UpdateError> {
        if self.state != UpdateState::Verifying {
            return Err(UpdateError::InvalidTransition(
                "Updater is not currently verifying an image".into(),
            ));
        }
        let Some(manifest) = self.staged_manifest.as_ref() else {
            self.state = UpdateState::Failed {
                reason: "Missing staged manifest".into(),
            };
            return Err(UpdateError::VerificationFailed("Missing staged manifest".into()));
        };
        if actual_size != manifest.size_bytes {
            let reason = format!(
                "Image size mismatch: expected {} bytes, got {} bytes",
                manifest.size_bytes, actual_size
            );
            self.state = UpdateState::Failed { reason: reason.clone() };
            return Err(UpdateError::VerificationFailed(reason));
        }
        if !actual_sha256.eq_ignore_ascii_case(&manifest.sha256) {
            let reason = "Image SHA-256 verification failed".to_string();
            self.state = UpdateState::Failed { reason: reason.clone() };
            return Err(UpdateError::VerificationFailed(reason));
        }
        let target_slot = self.active_slot.other();
        self.state = UpdateState::Staged {
            version: manifest.version.clone(),
            slot: target_slot,
        };
        Ok(target_slot)
    }

    /// Arms the staged slot for boot with a bounded attempt counter.
    pub fn arm_boot(&mut self, attempts: u8) -> Result<(), UpdateError> {
        let (version, slot) = match &self.state {
            UpdateState::Staged { version, slot } => (version.clone(), *slot),
            _ => {
                return Err(UpdateError::InvalidTransition(
                    "No verified staged update ready to boot".into(),
                ));
            }
        };
        self.rollback_pending = true;
        self.state = UpdateState::BootPending {
            version,
            slot,
            attempts_left: attempts.max(1),
        };
        Ok(())
    }

    /// Records a boot attempt on an unconfirmed slot.
    /// Decrements `attempts_left` and transitions to `RolledBack` when attempts reach 0.
    pub fn on_boot(&mut self) -> UpdateState {
        if let UpdateState::BootPending {
            version,
            slot,
            attempts_left,
        } = &self.state
        {
            let remaining = attempts_left.saturating_sub(1);
            if remaining == 0 {
                self.rollback_pending = false;
                self.staged_manifest = None;
                self.state = UpdateState::RolledBack {
                    reason: format!(
                        "Boot health confirmation failed for {version} on slot {}; rolled back to slot {}",
                        slot.as_str(),
                        self.active_slot.as_str()
                    ),
                };
            } else {
                self.state = UpdateState::BootPending {
                    version: version.clone(),
                    slot: *slot,
                    attempts_left: remaining,
                };
            }
        }
        self.state.clone()
    }

    /// Confirms the running update as healthy, promoting the slot and clearing rollback state.
    pub fn confirm_boot(&mut self) -> Result<(), UpdateError> {
        let (version, slot) = match &self.state {
            UpdateState::BootPending { version, slot, .. } | UpdateState::Staged { version, slot } => {
                (version.clone(), *slot)
            }
            _ => {
                return Err(UpdateError::InvalidTransition(
                    "No pending or staged update to confirm".into(),
                ));
            }
        };
        self.active_slot = slot;
        self.current_version = version.clone();
        self.rollback_pending = false;
        self.staged_manifest = None;
        self.state = UpdateState::Confirmed { version, slot };
        Ok(())
    }

    /// Resets the state machine back to `Idle`.
    pub fn reset(&mut self) {
        self.rollback_pending = false;
        self.staged_manifest = None;
        self.state = UpdateState::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> Manifest {
        Manifest {
            version: "0.3.0".into(),
            device: "cheetah".into(),
            channel: "stable".into(),
            image_url: "https://updates.azulejo.example/cheetah/0.3.0.img.zst".into(),
            sha256: "a".repeat(64),
            size_bytes: 1024,
            min_version: "0.2.0".into(),
            release_notes: "Security and audio fixes".into(),
        }
    }

    #[test]
    fn rejects_device_mismatch_downgrade_and_bad_sha() {
        let mut m = UpdaterMachine::new("cheetah", "0.2.0", Slot::A);

        let mut wrong_dev = sample_manifest();
        wrong_dev.device = "panther".into();
        assert!(matches!(
            m.stage_manifest(wrong_dev),
            Err(UpdateError::DeviceMismatch { .. })
        ));
        assert_eq!(m.state, UpdateState::Idle);

        let mut downgrade = sample_manifest();
        downgrade.version = "0.1.9".into();
        downgrade.min_version = "0.1.0".into();
        assert!(matches!(
            m.stage_manifest(downgrade),
            Err(UpdateError::DowngradeRejected { .. })
        ));

        let mut too_high_min = sample_manifest();
        too_high_min.min_version = "0.2.5".into();
        assert!(matches!(
            m.stage_manifest(too_high_min),
            Err(UpdateError::BelowMinVersion { .. })
        ));

        let mut bad_sha = sample_manifest();
        bad_sha.sha256 = "not-valid-hex".into();
        assert_eq!(m.stage_manifest(bad_sha), Err(UpdateError::InvalidSha256));

        let mut short_sha = sample_manifest();
        short_sha.sha256 = "abcd".into();
        assert_eq!(m.stage_manifest(short_sha), Err(UpdateError::InvalidSha256));
    }

    #[test]
    fn full_happy_path_with_confirm_boot() {
        let mut m = UpdaterMachine::new("cheetah", "0.2.0", Slot::A);
        let manifest = sample_manifest();

        m.stage_manifest(manifest.clone()).unwrap();
        assert_eq!(m.state, UpdateState::Available(manifest.clone()));

        let to_check = m.begin_verify().unwrap();
        assert_eq!(to_check, manifest);
        assert_eq!(m.state, UpdateState::Verifying);

        let slot = m.finish_verify(&"A".repeat(64), 1024).unwrap();
        assert_eq!(slot, Slot::B);
        assert_eq!(
            m.state,
            UpdateState::Staged {
                version: "0.3.0".into(),
                slot: Slot::B,
            }
        );

        m.arm_boot(DEFAULT_BOOT_ATTEMPTS).unwrap();
        assert!(m.rollback_pending);
        assert_eq!(
            m.state,
            UpdateState::BootPending {
                version: "0.3.0".into(),
                slot: Slot::B,
                attempts_left: 2,
            }
        );

        // First boot decrements remaining attempts from 2 -> 1.
        m.on_boot();
        assert_eq!(
            m.state,
            UpdateState::BootPending {
                version: "0.3.0".into(),
                slot: Slot::B,
                attempts_left: 1,
            }
        );

        // Boot health check passes and confirms the slot.
        m.confirm_boot().unwrap();
        assert!(!m.rollback_pending);
        assert_eq!(m.active_slot, Slot::B);
        assert_eq!(m.current_version, "0.3.0");
        assert_eq!(
            m.state,
            UpdateState::Confirmed {
                version: "0.3.0".into(),
                slot: Slot::B,
            }
        );
    }

    #[test]
    fn rollback_triggers_when_attempts_exhausted() {
        let mut m = UpdaterMachine::new("cheetah", "0.2.0", Slot::A);
        m.stage_manifest(sample_manifest()).unwrap();
        m.begin_verify().unwrap();
        m.finish_verify(&"a".repeat(64), 1024).unwrap();
        m.arm_boot(2).unwrap();

        // Boot 1: 2 -> 1
        assert!(matches!(
            m.on_boot(),
            UpdateState::BootPending { attempts_left: 1, .. }
        ));
        // Boot 2: 1 -> 0 -> RolledBack
        assert!(matches!(m.on_boot(), UpdateState::RolledBack { .. }));
        assert!(!m.rollback_pending);
        assert_eq!(m.active_slot, Slot::A);
        assert_eq!(m.current_version, "0.2.0");
    }

    #[test]
    fn verification_failure_moves_to_failed_and_reset_clears() {
        let mut m = UpdaterMachine::new("cheetah", "0.2.0", Slot::A);
        m.stage_manifest(sample_manifest()).unwrap();
        m.begin_verify().unwrap();
        assert!(matches!(
            m.finish_verify(&"b".repeat(64), 1024),
            Err(UpdateError::VerificationFailed(_))
        ));
        assert!(matches!(m.state, UpdateState::Failed { .. }));

        m.reset();
        assert_eq!(m.state, UpdateState::Idle);
        assert!(m.staged_manifest.is_none());
    }

    #[test]
    fn version_comparison_handles_multi_digit_parts() {
        assert_eq!(compare_versions("0.2.10", "0.2.2"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.2.0", "0.2"), Some(Ordering::Equal));
        assert_eq!(compare_versions("v1.0.0", "0.9.9"), Some(Ordering::Greater));
    }
}
