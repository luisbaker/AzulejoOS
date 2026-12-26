// SPDX-License-Identifier: MIT
//! Pure sans-I/O audio policy: volume streams, ringer modes, call routing,
//! volume key handling, and smart-amplifier speaker protection guard.

use crate::profile::{AudioProfile, Route};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Default step used when pressing a hardware volume key.
pub const DEFAULT_VOLUME_STEP: u8 = 5;

/// Logical volume streams managed by AzulejoOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Media,
    Ring,
    Call,
    Alarm,
}

impl Stream {
    pub const fn as_str(self) -> &'static str {
        match self {
            Stream::Media => "media",
            Stream::Ring => "ring",
            Stream::Call => "call",
            Stream::Alarm => "alarm",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "media" => Some(Stream::Media),
            "ring" => Some(Stream::Ring),
            "call" => Some(Stream::Call),
            "alarm" => Some(Stream::Alarm),
            _ => None,
        }
    }
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Per-stream volume levels (`0..=100`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volumes {
    pub media: u8,
    pub ring: u8,
    pub call: u8,
    pub alarm: u8,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            media: 50,
            ring: 70,
            call: 70,
            alarm: 80,
        }
    }
}

impl Volumes {
    pub fn clamped(self) -> Self {
        Self {
            media: self.media.min(100),
            ring: self.ring.min(100),
            call: self.call.min(100),
            alarm: self.alarm.min(100),
        }
    }

    pub fn get(&self, stream: Stream) -> u8 {
        match stream {
            Stream::Media => self.media,
            Stream::Ring => self.ring,
            Stream::Call => self.call,
            Stream::Alarm => self.alarm,
        }
    }

    pub fn set(&mut self, stream: Stream, level: u8) -> u8 {
        let clamped = level.min(100);
        match stream {
            Stream::Media => self.media = clamped,
            Stream::Ring => self.ring = clamped,
            Stream::Call => self.call = clamped,
            Stream::Alarm => self.alarm = clamped,
        }
        clamped
    }

    pub fn step(&mut self, stream: Stream, delta: i8) -> u8 {
        let current = self.get(stream) as i16;
        let next = (current + delta as i16).clamp(0, 100) as u8;
        self.set(stream, next)
    }
}

/// Phone ringer mode. Alarms are never silenced in any mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingerMode {
    #[default]
    Normal,
    Vibrate,
    Silent,
}

impl RingerMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            RingerMode::Normal => "normal",
            RingerMode::Vibrate => "vibrate",
            RingerMode::Silent => "silent",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "normal" => Some(RingerMode::Normal),
            "vibrate" => Some(RingerMode::Vibrate),
            "silent" => Some(RingerMode::Silent),
            _ => None,
        }
    }
}

/// Speaker amplifier protection status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpeakerProtection {
    NotNeeded,
    Verified,
    Missing,
}

impl SpeakerProtection {
    pub const fn as_str(self) -> &'static str {
        match self {
            SpeakerProtection::NotNeeded => "not-needed",
            SpeakerProtection::Verified => "verified",
            SpeakerProtection::Missing => "missing",
        }
    }

    pub const fn speakers_allowed(self) -> bool {
        !matches!(self, SpeakerProtection::Missing)
    }
}

/// Hardware volume key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
}

/// Summary of call state extracted from `/run/azulejo-modem/state.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModemSnapshot {
    pub ringing: bool,
    pub call_active: bool,
}

/// Connected external audio accessories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccessoryState {
    pub headset_connected: bool,
    pub bluetooth_connected: bool,
}

/// Persisted user audio preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSettings {
    #[serde(default)]
    pub volumes: Volumes,
    #[serde(default)]
    pub ringer: RingerMode,
}

impl SavedSettings {
    pub fn from_json(text: &str) -> Option<Self> {
        let mut saved: Self = serde_json::from_str(text).ok()?;
        saved.volumes = saved.volumes.clamped();
        Some(saved)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }
}

/// Side-effect directives emitted by `AudioPolicy` for the platform backend.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetUcmVerb(String),
    SetRoute(Route),
    SetStreamVolume { stream: Stream, level: u8 },
    SetMute(bool),
    SetMicMute(bool),
    PauseMedia,
    ResumeMedia,
    SilenceRingtone,
    KeepSpeakersMuted,
}

/// Public state snapshot published to `state.json` and IPC clients.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioState {
    pub present: bool,
    pub device: String,
    pub card: String,
    pub profile: String,
    pub route: Route,
    pub ringer: RingerMode,
    pub muted: bool,
    pub call_active: bool,
    pub ringing: bool,
    pub speaker_protection: SpeakerProtection,
    pub volumes: Volumes,
    /// How many times a volume key was pressed since the start, so that a
    /// screen can show it also when the volume was already at its end.
    #[serde(default)]
    pub keys: u64,
}

/// Pure sans-I/O audio policy state machine.
#[derive(Clone, Debug)]
pub struct AudioPolicy {
    profile: AudioProfile,
    active_verb: String,
    route: Route,
    pre_call_route: Option<Route>,
    ringer: RingerMode,
    muted: bool,
    call_active: bool,
    ringing: bool,
    ringtone_silenced: bool,
    speaker_protection: SpeakerProtection,
    volumes: Volumes,
    accessories: AccessoryState,
}

impl AudioPolicy {
    pub fn new(
        profile: AudioProfile,
        speaker_protection: SpeakerProtection,
        saved: SavedSettings,
    ) -> Self {
        let speaker_protection = if profile.requires_speaker_protection {
            speaker_protection
        } else {
            SpeakerProtection::NotNeeded
        };
        let active_verb = profile.ucm_media_verb.clone();
        let route = Self::default_idle_route(&profile, speaker_protection, AccessoryState::default());
        Self {
            profile,
            active_verb,
            route,
            pre_call_route: None,
            ringer: saved.ringer,
            muted: false,
            call_active: false,
            ringing: false,
            ringtone_silenced: false,
            speaker_protection,
            volumes: saved.volumes.clamped(),
            accessories: AccessoryState::default(),
        }
    }

    pub fn profile(&self) -> &AudioProfile {
        &self.profile
    }

    pub fn saved_settings(&self) -> SavedSettings {
        SavedSettings {
            volumes: self.volumes,
            ringer: self.ringer,
        }
    }

    pub fn ringtone_silenced(&self) -> bool {
        self.ringtone_silenced
    }

    pub fn state(&self, present: bool) -> AudioState {
        AudioState {
            present,
            device: self.profile.device.clone(),
            card: self.profile.card_name.clone(),
            profile: self.active_verb.clone(),
            route: self.route,
            ringer: self.ringer,
            muted: self.muted,
            call_active: self.call_active,
            ringing: self.ringing,
            speaker_protection: self.speaker_protection,
            volumes: self.volumes,
            keys: 0,
        }
    }

    /// Effective output volume for a stream considering ringer mode, mute,
    /// ringtone silencing, and active-call media ducking.
    ///
    /// Alarms are NEVER muted by silent/vibrate mode or global mute.
    pub fn effective_volume(&self, stream: Stream) -> u8 {
        match stream {
            Stream::Alarm => self.volumes.alarm,
            Stream::Ring => {
                if self.ringer != RingerMode::Normal || self.ringtone_silenced {
                    0
                } else {
                    self.volumes.ring
                }
            }
            Stream::Media => {
                if self.muted || self.call_active || self.ringing {
                    0
                } else {
                    self.volumes.media
                }
            }
            Stream::Call => self.volumes.call,
        }
    }

    /// Initial backend sync actions to apply after startup.
    pub fn startup_actions(&self) -> Vec<Action> {
        let mut actions = vec![
            Action::SetUcmVerb(self.active_verb.clone()),
            Action::SetRoute(self.route),
            Action::SetStreamVolume {
                stream: Stream::Media,
                level: self.effective_volume(Stream::Media),
            },
            Action::SetStreamVolume {
                stream: Stream::Ring,
                level: self.effective_volume(Stream::Ring),
            },
            Action::SetStreamVolume {
                stream: Stream::Call,
                level: self.effective_volume(Stream::Call),
            },
            Action::SetStreamVolume {
                stream: Stream::Alarm,
                level: self.effective_volume(Stream::Alarm),
            },
        ];
        if !self.speaker_protection.speakers_allowed() {
            actions.push(Action::KeepSpeakersMuted);
        }
        actions
    }

    /// Update speaker protection verification status (for example after firmware
    /// staging completes or is re-checked).
    pub fn set_speaker_protection(&mut self, status: SpeakerProtection) -> Vec<Action> {
        let next = if self.profile.requires_speaker_protection {
            status
        } else {
            SpeakerProtection::NotNeeded
        };
        if self.speaker_protection == next {
            return Vec::new();
        }
        self.speaker_protection = next;
        let mut actions = Vec::new();
        if !self.speaker_protection.speakers_allowed() {
            actions.push(Action::KeepSpeakersMuted);
            if self.route == Route::Speaker {
                let fallback =
                    Self::default_idle_route(&self.profile, self.speaker_protection, self.accessories);
                if fallback != self.route {
                    self.route = fallback;
                    actions.push(Action::SetRoute(self.route));
                }
            }
        }
        actions
    }

    /// Update connected wired headset / Bluetooth accessories.
    pub fn set_accessories(&mut self, accessories: AccessoryState) -> Vec<Action> {
        if self.accessories == accessories {
            return Vec::new();
        }
        self.accessories = accessories;
        if self.call_active {
            let next = self.default_call_route();
            if next != self.route {
                self.route = next;
                return vec![Action::SetRoute(next)];
            }
        }
        Vec::new()
    }

    /// Set a stream volume (`0..=100`).
    pub fn set_volume(&mut self, stream: Stream, level: u8) -> Vec<Action> {
        self.volumes.set(stream, level);
        if stream == Stream::Ring && level > 0 && self.ringer == RingerMode::Normal {
            self.ringtone_silenced = false;
        }
        vec![Action::SetStreamVolume {
            stream,
            level: self.effective_volume(stream),
        }]
    }

    /// Change ringer mode (`Normal` | `Vibrate` | `Silent`).
    /// Never mutes `Stream::Alarm`.
    pub fn set_ringer(&mut self, mode: RingerMode) -> Vec<Action> {
        self.ringer = mode;
        if mode == RingerMode::Normal {
            self.ringtone_silenced = false;
        }
        vec![
            Action::SetStreamVolume {
                stream: Stream::Ring,
                level: self.effective_volume(Stream::Ring),
            },
            Action::SetStreamVolume {
                stream: Stream::Alarm,
                level: self.effective_volume(Stream::Alarm),
            },
        ]
    }

    /// Explicitly switch output route, enforcing profile support and the
    /// speaker protection safety guard.
    pub fn set_route(&mut self, route: Route) -> Result<Vec<Action>, String> {
        if !self.profile.supports_route(route) {
            return Err(format!(
                "route '{route}' is not supported on device '{}'",
                self.profile.device
            ));
        }
        if route == Route::Speaker && !self.speaker_protection.speakers_allowed() {
            return Err(
                "refusing to unmute speakers: required speaker protection firmware is missing"
                    .to_owned(),
            );
        }
        self.route = route;
        Ok(vec![Action::SetRoute(route)])
    }

    /// Toggle mute: mutes the microphone during an active call, or mutes media
    /// playback outside of a call. Alarms are never muted.
    pub fn set_mute(&mut self, muted: bool) -> Vec<Action> {
        self.muted = muted;
        if self.call_active {
            vec![Action::SetMicMute(muted)]
        } else {
            vec![
                Action::SetMute(muted),
                Action::SetStreamVolume {
                    stream: Stream::Media,
                    level: self.effective_volume(Stream::Media),
                },
            ]
        }
    }

    /// Handle hardware or IPC volume key step:
    /// - Active call -> adjusts `call` stream
    /// - Ringing -> first `Down` silences the ringtone without changing saved
    ///   ring volume; further presses adjust `ring`
    /// - Idle -> adjusts `media` stream
    pub fn handle_volume_key(&mut self, key: VolumeKey, step: u8) -> Vec<Action> {
        let step = step.clamp(1, 50) as i8;
        let delta = match key {
            VolumeKey::Up => step,
            VolumeKey::Down => -step,
        };

        if self.call_active {
            self.volumes.step(Stream::Call, delta);
            return vec![Action::SetStreamVolume {
                stream: Stream::Call,
                level: self.effective_volume(Stream::Call),
            }];
        }

        if self.ringing {
            if key == VolumeKey::Down && !self.ringtone_silenced {
                self.ringtone_silenced = true;
                return vec![
                    Action::SilenceRingtone,
                    Action::SetStreamVolume {
                        stream: Stream::Ring,
                        level: 0,
                    },
                ];
            }
            if key == VolumeKey::Up {
                self.ringtone_silenced = false;
            }
            self.volumes.step(Stream::Ring, delta);
            return vec![Action::SetStreamVolume {
                stream: Stream::Ring,
                level: self.effective_volume(Stream::Ring),
            }];
        }

        if key == VolumeKey::Up && self.muted {
            self.muted = false;
        }
        self.volumes.step(Stream::Media, delta);
        vec![Action::SetStreamVolume {
            stream: Stream::Media,
            level: self.effective_volume(Stream::Media),
        }]
    }

    /// React to a modem state snapshot (`ringing` / `call_active`).
    pub fn update_modem(&mut self, modem: ModemSnapshot) -> Vec<Action> {
        let mut actions = Vec::new();
        let was_active = self.call_active;
        let was_ringing = self.ringing;

        if modem.call_active && !was_active {
            // Entering active call: switch to Voice Call UCM verb, route to
            // headset/BT/earpiece, pause media, ensure mic starts unmuted.
            self.pre_call_route = Some(self.route);
            self.call_active = true;
            self.ringing = false;
            self.ringtone_silenced = false;
            self.muted = false;
            self.active_verb = self.profile.ucm_call_verb.clone();
            self.route = self.default_call_route();

            actions.push(Action::PauseMedia);
            actions.push(Action::SetUcmVerb(self.active_verb.clone()));
            actions.push(Action::SetRoute(self.route));
            actions.push(Action::SetMicMute(false));
            actions.push(Action::SetStreamVolume {
                stream: Stream::Call,
                level: self.effective_volume(Stream::Call),
            });
            return actions;
        }

        if !modem.call_active && was_active {
            // Call ended: restore HiFi verb, unmute mic, restore pre-call route
            // (respecting speaker protection), resume media.
            self.call_active = false;
            self.ringing = modem.ringing;
            self.ringtone_silenced = false;
            self.muted = false;
            self.active_verb = self.profile.ucm_media_verb.clone();

            let restored = self
                .pre_call_route
                .take()
                .filter(|&r| self.route_permitted(r))
                .unwrap_or_else(|| {
                    Self::default_idle_route(&self.profile, self.speaker_protection, self.accessories)
                });
            self.route = restored;

            actions.push(Action::SetMicMute(false));
            actions.push(Action::SetUcmVerb(self.active_verb.clone()));
            actions.push(Action::SetRoute(self.route));
            if !self.speaker_protection.speakers_allowed() {
                actions.push(Action::KeepSpeakersMuted);
            }
            if !self.ringing {
                actions.push(Action::ResumeMedia);
            }
            return actions;
        }

        // Not transitioning active call state; check ringing transitions.
        if !self.call_active {
            if modem.ringing && !was_ringing {
                self.ringing = true;
                self.ringtone_silenced = false;
                actions.push(Action::PauseMedia);
                actions.push(Action::SetStreamVolume {
                    stream: Stream::Ring,
                    level: self.effective_volume(Stream::Ring),
                });
            } else if !modem.ringing && was_ringing {
                self.ringing = false;
                self.ringtone_silenced = false;
                actions.push(Action::ResumeMedia);
            }
        }

        actions
    }

    fn route_permitted(&self, route: Route) -> bool {
        self.profile.supports_route(route)
            && (route != Route::Speaker || self.speaker_protection.speakers_allowed())
    }

    fn default_call_route(&self) -> Route {
        if self.accessories.bluetooth_connected && self.route_permitted(Route::Bluetooth) {
            return Route::Bluetooth;
        }
        if self.accessories.headset_connected && self.route_permitted(Route::Headset) {
            return Route::Headset;
        }
        if self.route_permitted(Route::Earpiece) {
            return Route::Earpiece;
        }
        if self.route_permitted(Route::Speaker) {
            return Route::Speaker;
        }
        self.profile.routes[0]
    }

    fn default_idle_route(
        profile: &AudioProfile,
        protection: SpeakerProtection,
        accessories: AccessoryState,
    ) -> Route {
        if accessories.bluetooth_connected && profile.supports_route(Route::Bluetooth) {
            return Route::Bluetooth;
        }
        if accessories.headset_connected && profile.supports_route(Route::Headset) {
            return Route::Headset;
        }
        if protection.speakers_allowed() && profile.supports_route(Route::Speaker) {
            return Route::Speaker;
        }
        if profile.supports_route(Route::Earpiece) {
            return Route::Earpiece;
        }
        profile
            .routes
            .iter()
            .copied()
            .find(|&r| r != Route::Speaker || protection.speakers_allowed())
            .unwrap_or(profile.routes[0])
    }
}

/// Parse `/run/azulejo-modem/state.json` into a `ModemSnapshot`.
/// Malformed or partial JSON safely yields idle (`false`, `false`).
pub fn parse_modem_state(text: &str) -> ModemSnapshot {
    let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let Some(calls) = v["calls"].as_array() else {
        return ModemSnapshot::default();
    };
    let mut ringing = false;
    let mut call_active = false;
    for call in calls {
        match call["state"].as_str().unwrap_or_default() {
            "ringing-in" | "waiting" => ringing = true,
            "active" | "dialing" | "ringing-out" | "held" => call_active = true,
            _ => {}
        }
    }
    ModemSnapshot {
        ringing,
        call_active,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cheetah_profile() -> AudioProfile {
        AudioProfile::from_json(include_str!("../../../device/cheetah/audio.json")).unwrap()
    }

    #[test]
    fn volume_streams_clamp_and_persist() {
        let mut policy = AudioPolicy::new(
            AudioProfile::generic(),
            SpeakerProtection::NotNeeded,
            SavedSettings::default(),
        );
        policy.set_volume(Stream::Media, 150);
        policy.set_volume(Stream::Ring, 35);
        policy.set_volume(Stream::Call, 85);
        policy.set_volume(Stream::Alarm, 95);

        let saved = policy.saved_settings();
        assert_eq!(saved.volumes.media, 100);
        assert_eq!(saved.volumes.ring, 35);
        assert_eq!(saved.volumes.call, 85);
        assert_eq!(saved.volumes.alarm, 95);

        let encoded = saved.to_json();
        let decoded = SavedSettings::from_json(&encoded).unwrap();
        assert_eq!(decoded, saved);
    }

    #[test]
    fn silent_and_vibrate_modes_never_mute_alarms() {
        let mut policy = AudioPolicy::new(
            AudioProfile::generic(),
            SpeakerProtection::NotNeeded,
            SavedSettings::default(),
        );
        policy.set_volume(Stream::Alarm, 88);
        policy.set_volume(Stream::Ring, 75);

        policy.set_ringer(RingerMode::Vibrate);
        assert_eq!(policy.effective_volume(Stream::Ring), 0);
        assert_eq!(policy.effective_volume(Stream::Alarm), 88);

        policy.set_ringer(RingerMode::Silent);
        assert_eq!(policy.effective_volume(Stream::Ring), 0);
        assert_eq!(policy.effective_volume(Stream::Alarm), 88);

        policy.set_mute(true);
        assert_eq!(policy.effective_volume(Stream::Media), 0);
        assert_eq!(policy.effective_volume(Stream::Alarm), 88);
    }

    #[test]
    fn call_lifecycle_switches_ucm_verb_route_and_focus() {
        let mut policy = AudioPolicy::new(
            cheetah_profile(),
            SpeakerProtection::Verified,
            SavedSettings::default(),
        );
        assert_eq!(policy.state(true).profile, "HiFi");
        assert_eq!(policy.state(true).route, Route::Speaker);

        // Incoming ring pauses media.
        let actions = policy.update_modem(ModemSnapshot {
            ringing: true,
            call_active: false,
        });
        assert!(actions.contains(&Action::PauseMedia));
        assert!(policy.state(true).ringing);
        assert!(!policy.state(true).call_active);

        // Call answered: Voice Call verb, earpiece route, mic unmuted.
        let actions = policy.update_modem(ModemSnapshot {
            ringing: false,
            call_active: true,
        });
        assert!(actions.contains(&Action::SetUcmVerb("Voice Call".to_owned())));
        assert!(actions.contains(&Action::SetRoute(Route::Earpiece)));
        assert!(actions.contains(&Action::SetMicMute(false)));
        let st = policy.state(true);
        assert!(st.call_active);
        assert!(!st.ringing);
        assert_eq!(st.profile, "Voice Call");
        assert_eq!(st.route, Route::Earpiece);

        // Mute mic during call, then end call: HiFi restored, mic unmuted, speaker restored.
        policy.set_mute(true);
        assert!(policy.state(true).muted);

        let actions = policy.update_modem(ModemSnapshot::default());
        assert!(actions.contains(&Action::SetMicMute(false)));
        assert!(actions.contains(&Action::SetUcmVerb("HiFi".to_owned())));
        assert!(actions.contains(&Action::SetRoute(Route::Speaker)));
        assert!(actions.contains(&Action::ResumeMedia));
        let st = policy.state(true);
        assert!(!st.call_active);
        assert!(!st.muted);
        assert_eq!(st.profile, "HiFi");
        assert_eq!(st.route, Route::Speaker);
    }

    #[test]
    fn call_prefers_bluetooth_then_headset_then_earpiece() {
        let mut policy = AudioPolicy::new(
            cheetah_profile(),
            SpeakerProtection::Verified,
            SavedSettings::default(),
        );
        policy.set_accessories(AccessoryState {
            headset_connected: true,
            bluetooth_connected: false,
        });
        policy.update_modem(ModemSnapshot {
            ringing: false,
            call_active: true,
        });
        assert_eq!(policy.state(true).route, Route::Headset);

        policy.set_accessories(AccessoryState {
            headset_connected: true,
            bluetooth_connected: true,
        });
        assert_eq!(policy.state(true).route, Route::Bluetooth);
    }

    #[test]
    fn volume_keys_target_active_context_and_silence_ringtone_first() {
        let mut policy = AudioPolicy::new(
            AudioProfile::generic(),
            SpeakerProtection::NotNeeded,
            SavedSettings::default(),
        );

        // Idle: adjusts media.
        policy.handle_volume_key(VolumeKey::Up, 10);
        assert_eq!(policy.state(true).volumes.media, 60);

        // Ringing: first VolumeDown silences ringtone without changing saved ring volume.
        policy.update_modem(ModemSnapshot {
            ringing: true,
            call_active: false,
        });
        let actions = policy.handle_volume_key(VolumeKey::Down, 10);
        assert!(actions.contains(&Action::SilenceRingtone));
        assert!(policy.ringtone_silenced());
        assert_eq!(policy.state(true).volumes.ring, 70);
        assert_eq!(policy.effective_volume(Stream::Ring), 0);

        // Second VolumeDown lowers saved ring volume.
        policy.handle_volume_key(VolumeKey::Down, 10);
        assert_eq!(policy.state(true).volumes.ring, 60);

        // Active call: adjusts call stream.
        policy.update_modem(ModemSnapshot {
            ringing: false,
            call_active: true,
        });
        policy.handle_volume_key(VolumeKey::Up, 10);
        assert_eq!(policy.state(true).volumes.call, 80);
    }

    #[test]
    fn speaker_protection_guard_blocks_unprotected_speakers() {
        let mut policy = AudioPolicy::new(
            cheetah_profile(),
            SpeakerProtection::Missing,
            SavedSettings::default(),
        );
        let st = policy.state(true);
        assert_eq!(st.speaker_protection, SpeakerProtection::Missing);
        assert_ne!(st.route, Route::Speaker);
        assert!(policy.startup_actions().contains(&Action::KeepSpeakersMuted));

        // Attempting to route to speaker must be refused.
        assert!(policy.set_route(Route::Speaker).is_err());
        assert_ne!(policy.state(true).route, Route::Speaker);

        // Once firmware is verified, speaker routing is permitted.
        policy.set_speaker_protection(SpeakerProtection::Verified);
        assert!(policy.set_route(Route::Speaker).is_ok());
        assert_eq!(policy.state(true).route, Route::Speaker);
    }

    #[test]
    fn parses_modem_state_snapshots_safely() {
        assert_eq!(
            parse_modem_state(r#"{"calls": []}"#),
            ModemSnapshot {
                ringing: false,
                call_active: false
            }
        );
        assert_eq!(
            parse_modem_state(r#"{"calls": [{"state": "ringing-in"}]}"#),
            ModemSnapshot {
                ringing: true,
                call_active: false
            }
        );
        assert_eq!(
            parse_modem_state(r#"{"calls": [{"state": "terminated"}, {"state": "active"}]}"#),
            ModemSnapshot {
                ringing: false,
                call_active: true
            }
        );
        assert_eq!(parse_modem_state("truncated"), ModemSnapshot::default());
    }
}
