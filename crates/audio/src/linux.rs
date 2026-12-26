// SPDX-License-Identifier: MIT
//! Linux audio backend: the calls' UCM verb (`alsaucm`), volume, mute and what
//! rings through the owner's PipeWire (`wpctl`, `pw-play`), non-blocking hardware volume keys (`/dev/input/event*`), and
//! speaker protection firmware presence checks.

use crate::{
    policy::{Action, SpeakerProtection, Stream, VolumeKey},
    profile::{AudioProfile, Route},
    service::{AudioBackend, DEFAULT_RUN_DIR, RUN_DIR_ENV},
    tones::Tone,
};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::{
        fd::{AsRawFd, RawFd},
        unix::{fs::{MetadataExt, OpenOptionsExt}, process::CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Linux input event keycodes (`linux/input-event-codes.h`).
const KEY_VOLUMEDOWN: usize = 114;
const KEY_VOLUMEUP: usize = 115;
const EV_KEY: u16 = 1;

/// How often to re-scan `/dev/input/event*` when no volume key device was found.
const RESCAN_INTERVAL: Duration = Duration::from_secs(5);

/// Whether `bit` is set in a kernel hex bitmask (last word first, matching
/// `/sys/class/input/event*/device/capabilities/key`).
pub fn has_bit(words: &str, bit: usize) -> bool {
    words
        .split_whitespace()
        .rev()
        .nth(bit / 64)
        .and_then(|w| u64::from_str_radix(w, 16).ok())
        .is_some_and(|w| (w >> (bit % 64)) & 1 == 1)
}

fn read_text(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn list_dir(dir: impl AsRef<Path>) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

/// Open all `/dev/input/event*` devices that report `KEY_VOLUMEUP` or
/// `KEY_VOLUMEDOWN`, in non-blocking mode. Gracefully returns empty in
/// headless / `systemd-nspawn` environments.
fn open_volume_key_devices() -> Vec<File> {
    list_dir("/sys/class/input")
        .filter_map(|entry| {
            let name = entry.file_name()?.to_str()?.to_owned();
            if !name.starts_with("event") {
                return None;
            }
            let caps = read_text(entry.join("device/capabilities/key"))?;
            if !has_bit(&caps, KEY_VOLUMEUP) && !has_bit(&caps, KEY_VOLUMEDOWN) {
                return None;
            }
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(Path::new("/dev/input").join(name))
                .ok()
        })
        .collect()
}

/// Drain non-blocking `input_event` structs from one input device.
fn read_key_events(file: &mut File) -> std::io::Result<Vec<VolumeKey>> {
    const SIZE: usize = std::mem::size_of::<libc::input_event>();
    const TYPE_OFF: usize = std::mem::offset_of!(libc::input_event, type_);
    let mut buf = [0u8; SIZE * 16];
    let mut keys = Vec::new();
    loop {
        match file.read(&mut buf) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(got) => {
                for chunk in buf[..got].chunks_exact(SIZE) {
                    let ev_type = u16::from_ne_bytes([chunk[TYPE_OFF], chunk[TYPE_OFF + 1]]);
                    let code = u16::from_ne_bytes([chunk[TYPE_OFF + 2], chunk[TYPE_OFF + 3]]);
                    let value = i32::from_ne_bytes([
                        chunk[TYPE_OFF + 4],
                        chunk[TYPE_OFF + 5],
                        chunk[TYPE_OFF + 6],
                        chunk[TYPE_OFF + 7],
                    ]);
                    // value == 1 (key press) or 2 (autorepeat).
                    if ev_type == EV_KEY && (value == 1 || value == 2) {
                        if code as usize == KEY_VOLUMEUP {
                            keys.push(VolumeKey::Up);
                        } else if code as usize == KEY_VOLUMEDOWN {
                            keys.push(VolumeKey::Down);
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(keys),
            Err(e) => return Err(e),
        }
    }
}

/// Run an audio utility silently: a missing one, or no sound at all, never
/// stops the daemon.
fn run_tool(program: &str, args: &[&str]) {
    let _ = quiet(program, args).status();
}

fn quiet(program: &str, args: &[&str]) -> Command {
    let mut c = Command::new(program);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// PipeWire runs in the owner's session: who that is, by the socket's folder.
fn session() -> Option<(PathBuf, u32, u32)> {
    list_dir("/run/user").find_map(|dir| {
        let about = fs::metadata(&dir).ok()?;
        (about.uid() >= 1000 && dir.join("pipewire-0").exists()).then(|| (dir, about.uid(), about.gid()))
    })
}

/// The same tool as the owner, with a few seconds to answer.
fn as_owner((dir, uid, gid): &(PathBuf, u32, u32), program: &str, args: &[&str]) -> Command {
    let mut c = quiet(program, args);
    c.uid(*uid).gid(*gid).env("XDG_RUNTIME_DIR", dir);
    c
}

fn wpctl(owner: &(PathBuf, u32, u32), args: &[&str]) -> bool {
    let all: Vec<&str> = ["3", "wpctl"].iter().chain(args).copied().collect();
    as_owner(owner, "timeout", &all).status().is_ok_and(|s| s.success())
}

fn ucm_device_for_route(route: Route) -> &'static str {
    match route {
        Route::Earpiece => "Earpiece",
        Route::Speaker => "Speaker",
        Route::Headset => "Headphones",
        Route::Bluetooth => "Bluetooth",
    }
}

/// Linux platform backend for `azulejo-audiod`.
pub struct LinuxBackend {
    key_devices: Vec<File>,
    last_scan: Instant,
    /// Whether the kernel has a sound card.
    card: bool,
    /// What the owner wants, for a session that starts later.
    media: u8,
    call: u8,
    muted: bool,
    mic_muted: bool,
    /// The card is in the calls' setup, which only this program chooses;
    /// PipeWire chooses the other.
    calling: bool,
    /// Whether all of this has reached the sound of the session.
    told: bool,
    rings: Option<(Tone, u8)>,
    ringer: Option<Child>,
}

/// `/proc/asound/cards` has a line that starts with the number of each card.
fn has_card(cards: &str) -> bool {
    cards.lines().any(|l| {
        l.split_whitespace()
            .next()
            .is_some_and(|n| n.parse::<u32>().is_ok())
    })
}

fn find_card() -> bool {
    read_text("/proc/asound/cards").is_some_and(|t| has_card(&t))
}

impl LinuxBackend {
    pub fn new() -> Self {
        let mut new = Self::silent();
        new.key_devices = open_volume_key_devices();
        new.card = find_card();
        new
    }

    fn silent() -> Self {
        Self {
            key_devices: Vec::new(),
            last_scan: Instant::now(),
            card: false,
            media: 50,
            call: 70,
            muted: false,
            mic_muted: false,
            calling: false,
            told: false,
            rings: None,
            ringer: None,
        }
    }

    /// How loud the phone is now: there is one loudspeaker for everything.
    fn level(&self) -> u8 {
        match self.rings {
            Some((_, level)) => level,
            None if self.calling => self.call,
            None => self.media,
        }
    }

    /// Says it all again; until it's heard, the next look says it once more.
    fn tell(&mut self) {
        let Some(owner) = session() else {
            self.told = false;
            return;
        };
        let volume = format!("{:.2}", f32::from(self.level()) / 100.0);
        let bit = |on: bool| if on { "1" } else { "0" };
        // An alarm is heard even when everything else is muted.
        let muted = self.muted && self.rings.is_none();
        let out = wpctl(&owner, &["set-volume", "@DEFAULT_AUDIO_SINK@", &volume])
            && wpctl(&owner, &["set-mute", "@DEFAULT_AUDIO_SINK@", bit(muted)]);
        let mic = wpctl(&owner, &["set-mute", "@DEFAULT_AUDIO_SOURCE@", bit(self.mic_muted)]);
        self.told = out && mic;
    }

    fn quiet(&mut self) {
        if let Some(mut child) = self.ringer.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Starts the tone, or starts it again when it has ended.
    fn keep_ringing(&mut self) {
        let Some((tone, _)) = self.rings.filter(|(_, level)| *level > 0) else {
            return self.quiet();
        };
        if self.ringer.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            return;
        }
        let run = std::env::var_os(RUN_DIR_ENV).map_or_else(|| PathBuf::from(DEFAULT_RUN_DIR), PathBuf::from);
        let file = run.join(tone.file());
        if !file.exists() && fs::write(&file, tone.wav()).is_err() {
            return;
        }
        let Some(owner) = session() else { return };
        let name = file.to_string_lossy();
        self.ringer = as_owner(&owner, "pw-play", &[&name]).spawn().ok();
    }
}

impl Drop for LinuxBackend {
    fn drop(&mut self) {
        self.quiet();
    }
}

impl Default for LinuxBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioBackend for LinuxBackend {
    fn check_speaker_protection(&self, profile: &AudioProfile) -> SpeakerProtection {
        if !profile.requires_speaker_protection {
            return SpeakerProtection::NotNeeded;
        }
        let all_present = !profile.firmware_paths.is_empty()
            && profile
                .firmware_paths
                .iter()
                .all(|p| Path::new(p).is_file());
        if all_present {
            SpeakerProtection::Verified
        } else {
            SpeakerProtection::Missing
        }
    }

    fn apply(&mut self, profile: &AudioProfile, actions: &[Action]) {
        let mut tell = false;
        for action in actions {
            match action {
                Action::SetUcmVerb(verb) => {
                    let calling = *verb == profile.ucm_call_verb;
                    if calling || self.calling {
                        run_tool("alsaucm", &["-c", &profile.card_name, "set", "_verb", verb]);
                    }
                    self.calling = calling;
                    tell = true;
                }
                Action::SetRoute(route) => {
                    if self.calling {
                        let dev = ucm_device_for_route(*route);
                        run_tool("alsaucm", &["-c", &profile.card_name, "set", "_enadev", dev]);
                    }
                }
                Action::SetStreamVolume { stream, level } => match stream {
                    Stream::Media => (self.media, tell) = (*level, true),
                    Stream::Call => (self.call, tell) = (*level, true),
                    // These are given with what rings.
                    Stream::Ring | Stream::Alarm => {}
                },
                Action::SetMute(muted) => (self.muted, tell) = (*muted, true),
                Action::SetMicMute(muted) => (self.mic_muted, tell) = (*muted, true),
                // The amplifiers stay silent by themselves until their
                // protection runs; nothing here can open them.
                Action::KeepSpeakersMuted => {}
                Action::PauseMedia | Action::ResumeMedia | Action::SilenceRingtone => {
                    // Tracked in state.json for media players.
                }
            }
        }
        if tell {
            self.tell();
        }
    }

    fn ring(&mut self, what: Option<(Tone, u8)>) {
        if self.rings.map(|r| r.0) != what.map(|w| w.0) {
            self.quiet();
        }
        self.rings = what;
        self.tell();
        self.keep_ringing();
    }

    fn poll_volume_keys(&mut self) -> Vec<VolumeKey> {
        if self.last_scan.elapsed() >= RESCAN_INTERVAL {
            self.last_scan = Instant::now();
            self.card = find_card();
            if !self.told {
                self.tell();
            }
            if self.key_devices.is_empty() {
                self.key_devices = open_volume_key_devices();
            }
        }
        if self.rings.is_some() {
            self.keep_ringing();
        }
        let mut keys = Vec::new();
        self.key_devices.retain_mut(|dev| match read_key_events(dev) {
            Ok(mut k) => {
                keys.append(&mut k);
                true
            }
            Err(_) => false,
        });
        keys
    }

    fn is_present(&self) -> bool {
        self.card
    }

    fn poll_fds(&self) -> Vec<RawFd> {
        self.key_devices.iter().map(AsRawFd::as_raw_fd).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_loudspeaker_for_everything() {
        let mut b = LinuxBackend::silent();
        let profile = AudioProfile::from_json(include_str!("../../../device/cheetah/audio.json")).unwrap();
        let volume = |stream, level| Action::SetStreamVolume { stream, level };
        b.apply(&profile, &[volume(Stream::Media, 30), volume(Stream::Ring, 90), volume(Stream::Call, 60), volume(Stream::Alarm, 80)]);
        assert_eq!(b.level(), 30, "the ringtone's own doesn't change the music's");
        b.rings = Some((Tone::Alarm, 80));
        assert_eq!(b.level(), 80);
        b.rings = None;
        b.calling = true;
        assert_eq!(b.level(), 60);
    }

    #[test]
    fn a_sound_card_or_none() {
        assert!(!has_card("--- no soundcards ---\n"));
        assert!(!has_card(""));
        assert!(has_card(" 0 [aocsndcard     ]: aoc-snd-card - aoc-snd-card\n                      aoc-snd-card\n"));
    }

    #[test]
    fn bitmask_checks_volume_keys() {
        // Bit 114 (KEY_VOLUMEDOWN) is bit 50 in the second 64-bit word.
        // Bit 115 (KEY_VOLUMEUP) is bit 51 in the second 64-bit word.
        let word1 = format!("{:x}", (1u64 << 50) | (1u64 << 51));
        let mask = format!("{word1} 0");
        assert!(has_bit(&mask, KEY_VOLUMEDOWN));
        assert!(has_bit(&mask, KEY_VOLUMEUP));
        assert!(!has_bit(&mask, 116));
    }

    #[test]
    fn speaker_protection_check_respects_profile_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let fw1 = dir.path().join("fw.wmfw");
        let fw2 = dir.path().join("top.bin");
        let profile = AudioProfile {
            device: "test-phone".to_owned(),
            card_name: "test-card".to_owned(),
            ucm_media_verb: "HiFi".to_owned(),
            ucm_call_verb: "Voice Call".to_owned(),
            speaker_max_db: -3.0,
            requires_speaker_protection: true,
            firmware_paths: vec![
                fw1.to_string_lossy().into_owned(),
                fw2.to_string_lossy().into_owned(),
            ],
            routes: vec![Route::Earpiece, Route::Speaker],
        };
        let backend = LinuxBackend::silent();

        assert_eq!(
            backend.check_speaker_protection(&profile),
            SpeakerProtection::Missing
        );
        fs::write(&fw1, b"wmfw").unwrap();
        assert_eq!(
            backend.check_speaker_protection(&profile),
            SpeakerProtection::Missing
        );
        fs::write(&fw2, b"bin").unwrap();
        assert_eq!(
            backend.check_speaker_protection(&profile),
            SpeakerProtection::Verified
        );
    }
}
