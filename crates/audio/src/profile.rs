// SPDX-License-Identifier: MIT
//! Declarative per-device audio profiles with a safe generic fallback.

use serde::{Deserialize, Serialize};
use std::{
    env, fmt, fs, io,
    path::{Path, PathBuf},
};

/// Default installed path for the active device's audio profile.
pub const DEFAULT_PROFILE_PATH: &str = "/usr/share/azulejo/device/audio.json";

/// Environment variable overriding the profile file path.
pub const PROFILE_ENV: &str = "AZULEJO_AUDIO_PROFILE";

/// Logical audio output routes supported by AzulejoOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Earpiece,
    Speaker,
    Headset,
    Bluetooth,
}

impl Route {
    pub const fn as_str(self) -> &'static str {
        match self {
            Route::Earpiece => "earpiece",
            Route::Speaker => "speaker",
            Route::Headset => "headset",
            Route::Bluetooth => "bluetooth",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "earpiece" => Some(Route::Earpiece),
            "speaker" => Some(Route::Speaker),
            "headset" => Some(Route::Headset),
            "bluetooth" => Some(Route::Bluetooth),
            _ => None,
        }
    }
}

impl fmt::Display for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn default_media_verb() -> String {
    "HiFi".to_owned()
}

fn default_call_verb() -> String {
    "Voice Call".to_owned()
}

fn default_routes() -> Vec<Route> {
    vec![Route::Earpiece, Route::Speaker, Route::Headset, Route::Bluetooth]
}

/// Hardware-specific audio configuration loaded from JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioProfile {
    pub device: String,
    pub card_name: String,
    #[serde(default = "default_media_verb")]
    pub ucm_media_verb: String,
    #[serde(default = "default_call_verb")]
    pub ucm_call_verb: String,
    #[serde(default)]
    pub speaker_max_db: f32,
    #[serde(default)]
    pub requires_speaker_protection: bool,
    #[serde(default)]
    pub firmware_paths: Vec<String>,
    #[serde(default = "default_routes")]
    pub routes: Vec<Route>,
}

impl AudioProfile {
    /// Safe generic fallback for standard Linux ALSA/PipeWire machines.
    pub fn generic() -> Self {
        Self {
            device: "generic".to_owned(),
            card_name: "default".to_owned(),
            ucm_media_verb: default_media_verb(),
            ucm_call_verb: default_call_verb(),
            speaker_max_db: 0.0,
            requires_speaker_protection: false,
            firmware_paths: Vec::new(),
            routes: default_routes(),
        }
    }

    /// Parse and validate a profile from a JSON string.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let profile: Self =
            serde_json::from_str(text).map_err(|e| format!("invalid audio profile JSON: {e}"))?;
        profile.validate()?;
        Ok(profile)
    }

    /// Validate invariants required for safe audio operation.
    pub fn validate(&self) -> Result<(), String> {
        if self.device.trim().is_empty() {
            return Err("audio profile device must not be empty".to_owned());
        }
        if self.card_name.trim().is_empty() {
            return Err("audio profile card_name must not be empty".to_owned());
        }
        if self.ucm_media_verb.trim().is_empty() || self.ucm_call_verb.trim().is_empty() {
            return Err("audio profile UCM verbs must not be empty".to_owned());
        }
        if !self.speaker_max_db.is_finite() || self.speaker_max_db > 0.0 {
            return Err("audio profile speaker_max_db must be finite and <= 0.0 dBFS".to_owned());
        }
        if self.routes.is_empty() {
            return Err("audio profile must declare at least one route".to_owned());
        }
        if self.requires_speaker_protection && self.firmware_paths.is_empty() {
            return Err(
                "audio profile requiring speaker protection must list firmware_paths".to_owned(),
            );
        }
        Ok(())
    }

    /// Load a profile from `path`, falling back to `AudioProfile::generic()` if
    /// the file does not exist.
    pub fn load_from_path(path: impl AsRef<Path>) -> Result<Self, String> {
        match fs::read_to_string(path.as_ref()) {
            Ok(text) => Self::from_json(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::generic()),
            Err(e) => Err(format!("failed to read audio profile: {e}")),
        }
    }

    /// Load the active profile from `AZULEJO_AUDIO_PROFILE` or
    /// `/usr/share/azulejo/device/audio.json`, falling back to `generic()` when
    /// absent.
    pub fn load_from_env() -> Result<Self, String> {
        let path = env::var_os(PROFILE_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_PROFILE_PATH));
        Self::load_from_path(path)
    }

    /// Whether the device supports `route`.
    pub fn supports_route(&self, route: Route) -> bool {
        self.routes.contains(&route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_profile_is_valid_and_unprotected() {
        let p = AudioProfile::generic();
        p.validate().unwrap();
        assert_eq!(p.device, "generic");
        assert!(!p.requires_speaker_protection);
        assert!(p.supports_route(Route::Speaker));
        assert!(p.supports_route(Route::Earpiece));
        assert!(p.supports_route(Route::Headset));
        assert!(p.supports_route(Route::Bluetooth));
    }

    #[test]
    fn cheetah_profile_file_parses_and_validates() {
        let raw = include_str!("../../../device/cheetah/audio.json");
        let p = AudioProfile::from_json(raw).unwrap();
        assert_eq!(p.device, "cheetah");
        assert_eq!(p.card_name, "aoc-snd-card");
        assert_eq!(p.ucm_media_verb, "HiFi");
        assert_eq!(p.ucm_call_verb, "Voice Call");
        assert_eq!(p.speaker_max_db, -3.0);
        assert!(p.requires_speaker_protection);
        assert_eq!(p.firmware_paths.len(), 3);
        assert!(p.firmware_paths.iter().all(|f| f.contains("cs35l41")));
    }

    #[test]
    fn missing_file_falls_back_to_generic() {
        let dir = tempfile::tempdir().unwrap();
        let p = AudioProfile::load_from_path(dir.path().join("does-not-exist.json")).unwrap();
        assert_eq!(p, AudioProfile::generic());
    }

    #[test]
    fn rejects_invalid_profiles() {
        assert!(AudioProfile::from_json(r#"{"device":"","card_name":"c"}"#).is_err());
        assert!(AudioProfile::from_json(
            r#"{"device":"x","card_name":"c","speaker_max_db":3.0}"#
        )
        .is_err());
        assert!(AudioProfile::from_json(
            r#"{"device":"x","card_name":"c","requires_speaker_protection":true,"firmware_paths":[]}"#
        )
        .is_err());
        assert!(AudioProfile::from_json(
            r#"{"device":"x","card_name":"c","routes":[]}"#
        )
        .is_err());
    }

    #[test]
    fn route_parse_roundtrips() {
        for r in [Route::Earpiece, Route::Speaker, Route::Headset, Route::Bluetooth] {
            assert_eq!(Route::parse(r.as_str()), Some(r));
        }
        assert_eq!(Route::parse("unknown"), None);
    }
}
