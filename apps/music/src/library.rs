// SPDX-License-Identifier: MIT
//! Offline music library scanner, playback queue, playlists, and live tile state.

use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use azulejo::{paths, tr, Tile};
use serde::{Deserialize, Serialize};

const AUDIO_EXTENSIONS: [&str; 6] = ["mp3", "flac", "ogg", "opus", "wav", "m4a"];
const DEFAULT_DURATION_SECS: u32 = 180;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: Option<u32>,
    pub duration_secs: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }

    pub fn code(self) -> i32 {
        match self {
            RepeatMode::Off => 0,
            RepeatMode::All => 1,
            RepeatMode::One => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub track_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct PersistedLibrary {
    playlists: Vec<Playlist>,
    shuffle: bool,
    repeat: RepeatMode,
    last_track_id: Option<String>,
    #[serde(default = "default_next_id")]
    next_playlist_id: u64,
}

fn default_next_id() -> u64 {
    1
}

/// Resolves the local music directory: `AZULEJO_MUSIC_DIR`, `XDG_MUSIC_DIR`, or `~/Music`.
pub fn music_dir() -> PathBuf {
    for var in ["AZULEJO_MUSIC_DIR", "XDG_MUSIC_DIR"] {
        if let Some(dir) = env::var_os(var).filter(|v| !v.is_empty()) {
            return PathBuf::from(dir);
        }
    }
    paths::home().join("Music")
}

/// Default JSON persistence path for playlists and playback preferences.
pub fn data_path() -> PathBuf {
    paths::app_data().join("azulejo.music").join("library.json")
}

/// Formats seconds as `m:ss`.
pub fn format_duration(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| AUDIO_EXTENSIONS.iter().any(|&ok| ok.eq_ignore_ascii_case(ext)))
}

fn strip_track_number(stem: &str) -> (Option<u32>, String) {
    let trimmed = stem.trim();
    let digits_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len > 0 && digits_len <= 3 && digits_len < trimmed.len() {
        let rest = &trimmed[digits_len..];
        let sep = rest
            .strip_prefix(" - ")
            .or_else(|| rest.strip_prefix(".- "))
            .or_else(|| rest.strip_prefix(". "))
            .or_else(|| rest.strip_prefix('-'))
            .or_else(|| rest.strip_prefix('.'))
            .or_else(|| rest.strip_prefix('_'))
            .or_else(|| rest.strip_prefix(' '));
        if let Some(after) = sep {
            let cleaned = after.trim_start_matches(['-', '.', '_', ' ']).trim();
            if !cleaned.is_empty() {
                if let Ok(num) = trimmed[..digits_len].parse::<u32>() {
                    return (Some(num), clean_name(cleaned));
                }
            }
        }
    }
    (None, clean_name(trimmed))
}

fn clean_name(raw: &str) -> String {
    let s = raw.trim();
    if !s.contains(' ') && s.contains('_') {
        s.replace('_', " ").trim().to_string()
    } else {
        s.to_string()
    }
}

fn wav_duration_secs(path: &Path) -> Option<u32> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let byte_rate = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    let data_size = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]);
    if byte_rate == 0 {
        return None;
    }
    Some((data_size / byte_rate).max(1))
}

/// Parses clean track metadata from a file path relative to the music root.
pub fn parse_track(root: &Path, path: &Path) -> Track {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let id = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");

    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Untitled");
    let (track_number, mut title) = strip_track_number(stem);

    let parents: Vec<String> = rel
        .parent()
        .map(|p| {
            p.components()
                .map(|c| clean_name(&c.as_os_str().to_string_lossy()))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let (artist, album) = match parents.as_slice() {
        [.., a, b] => (a.clone(), b.clone()),
        [a] => (a.clone(), String::new()),
        [] => {
            if let Some((a, t)) = title.split_once(" - ") {
                let a_clean = a.trim().to_string();
                let t_clean = t.trim().to_string();
                if !a_clean.is_empty() && !t_clean.is_empty() {
                    title = t_clean;
                    (a_clean, String::new())
                } else {
                    (String::new(), String::new())
                }
            } else {
                (String::new(), String::new())
            }
        }
    };

    let duration_secs = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
    {
        wav_duration_secs(path).unwrap_or(DEFAULT_DURATION_SECS)
    } else {
        DEFAULT_DURATION_SECS
    };

    Track { id, path: path.to_path_buf(), title, artist, album, track_number, duration_secs }
}

/// Recursively scans a folder for supported local audio files.
pub fn scan_dir(root: &Path) -> Vec<Track> {
    let mut found = Vec::new();
    walk_dir(root, root, &mut found);
    found.sort_by(|a, b| {
        (
            a.artist.to_lowercase(),
            a.album.to_lowercase(),
            a.track_number.unwrap_or(u32::MAX),
            a.title.to_lowercase(),
            &a.id,
        )
            .cmp(&(
                b.artist.to_lowercase(),
                b.album.to_lowercase(),
                b.track_number.unwrap_or(u32::MAX),
                b.title.to_lowercase(),
                &b.id,
            ))
    });
    found
}

fn walk_dir(root: &Path, dir: &Path, out: &mut Vec<Track>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'));
        if hidden {
            continue;
        }
        if path.is_dir() {
            walk_dir(root, &path, out);
        } else if path.is_file() && is_audio_file(&path) {
            out.push(parse_track(root, &path));
        }
    }
}

/// Optional system audio player wrapper; gracefully degrades to simulated playback.
#[derive(Default)]
struct AudioBackend {
    child: Option<Child>,
}

impl AudioBackend {
    fn start(&mut self, path: &Path) {
        self.stop();
        if !cfg!(target_os = "linux")
            || azulejo::simulated()
            || env::var_os("AZULEJO_MUSIC_NO_AUDIO").is_some()
        {
            return;
        }
        let candidates: [(&str, &[&str]); 3] = [
            ("pw-play", &[]),
            ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
            ("aplay", &["-q"]),
        ];
        for (bin, args) in candidates {
            if let Ok(child) = Command::new(bin)
                .args(args)
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                self.child = Some(child);
                return;
            }
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for AudioBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct MusicPlayer {
    tracks: Vec<Track>,
    queue: Vec<usize>,
    queue_pos: Option<usize>,
    playing: bool,
    elapsed_secs: u32,
    shuffle: bool,
    repeat: RepeatMode,
    playlists: Vec<Playlist>,
    next_playlist_id: u64,
    data_path: PathBuf,
    tile: Tile,
    audio: AudioBackend,
}

impl MusicPlayer {
    pub fn load(music_root: &Path, data_path: PathBuf, tile: Tile) -> Self {
        let persisted: PersistedLibrary = fs::read_to_string(&data_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        let tracks = scan_dir(music_root);
        let queue: Vec<usize> = (0..tracks.len()).collect();
        let queue_pos = persisted
            .last_track_id
            .as_deref()
            .and_then(|id| tracks.iter().position(|t| t.id == id))
            .or_else(|| (!tracks.is_empty()).then_some(0));

        let mut player = Self {
            tracks,
            queue,
            queue_pos,
            playing: false,
            elapsed_secs: 0,
            shuffle: persisted.shuffle,
            repeat: persisted.repeat,
            playlists: persisted.playlists,
            next_playlist_id: persisted.next_playlist_id.max(1),
            data_path,
            tile,
            audio: AudioBackend::default(),
        };
        if player.shuffle && player.queue.len() > 1 {
            player.apply_shuffle_order();
        }
        player.sync_tile();
        player
    }

    pub fn rescan(&mut self, music_root: &Path) {
        let current_id = self.current_track().map(|t| t.id.clone());
        self.tracks = scan_dir(music_root);
        self.queue = (0..self.tracks.len()).collect();
        self.queue_pos = current_id
            .as_deref()
            .and_then(|id| self.tracks.iter().position(|t| t.id == id))
            .or_else(|| (!self.tracks.is_empty()).then_some(0));
        if self.queue_pos.is_none() {
            self.playing = false;
            self.elapsed_secs = 0;
            self.audio.stop();
        } else if self.shuffle && self.queue.len() > 1 {
            self.apply_shuffle_order();
        }
        self.sync_tile();
        let _ = self.save();
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn playlists(&self) -> &[Playlist] {
        &self.playlists
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn elapsed_secs(&self) -> u32 {
        self.elapsed_secs
    }

    pub fn current_track_index(&self) -> Option<usize> {
        self.queue_pos.and_then(|pos| self.queue.get(pos).copied())
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.current_track_index().and_then(|idx| self.tracks.get(idx))
    }

    pub fn play_track(&mut self, track_index: usize) -> bool {
        if track_index >= self.tracks.len() {
            return false;
        }
        let all: Vec<usize> = (0..self.tracks.len()).collect();
        self.play_queue(all, track_index)
    }

    pub fn play_queue(&mut self, indices: Vec<usize>, start_pos: usize) -> bool {
        let valid: Vec<usize> = indices.into_iter().filter(|&i| i < self.tracks.len()).collect();
        if valid.is_empty() {
            return false;
        }
        let start = start_pos.min(valid.len() - 1);
        self.queue = valid;
        self.queue_pos = Some(start);
        if self.shuffle && self.queue.len() > 1 {
            self.apply_shuffle_order();
        }
        self.elapsed_secs = 0;
        self.playing = true;
        if let Some(track) = self.current_track().cloned() {
            self.audio.start(&track.path);
        }
        self.sync_tile();
        let _ = self.save();
        true
    }

    pub fn toggle_play(&mut self) -> bool {
        if self.current_track().is_none() {
            if self.tracks.is_empty() {
                return false;
            }
            return self.play_track(0);
        }
        self.playing = !self.playing;
        if self.playing {
            if let Some(track) = self.current_track().cloned() {
                self.audio.start(&track.path);
            }
        } else {
            self.audio.stop();
        }
        self.sync_tile();
        self.playing
    }

    pub fn next_track(&mut self) -> bool {
        if self.queue.is_empty() {
            return false;
        }
        let pos = self.queue_pos.unwrap_or(0);
        let next_pos = match self.repeat {
            RepeatMode::One => pos,
            RepeatMode::All => (pos + 1) % self.queue.len(),
            RepeatMode::Off => {
                if pos + 1 < self.queue.len() {
                    pos + 1
                } else {
                    self.playing = false;
                    self.elapsed_secs = 0;
                    self.audio.stop();
                    self.sync_tile();
                    return false;
                }
            }
        };
        self.queue_pos = Some(next_pos);
        self.elapsed_secs = 0;
        if self.playing {
            if let Some(track) = self.current_track().cloned() {
                self.audio.start(&track.path);
            }
        }
        self.sync_tile();
        let _ = self.save();
        true
    }

    pub fn prev_track(&mut self) -> bool {
        if self.queue.is_empty() {
            return false;
        }
        if self.elapsed_secs > 3 {
            self.elapsed_secs = 0;
            if self.playing {
                if let Some(track) = self.current_track().cloned() {
                    self.audio.start(&track.path);
                }
            }
            return true;
        }
        let pos = self.queue_pos.unwrap_or(0);
        let prev_pos = if pos > 0 {
            pos - 1
        } else if self.repeat == RepeatMode::All {
            self.queue.len() - 1
        } else {
            0
        };
        self.queue_pos = Some(prev_pos);
        self.elapsed_secs = 0;
        if self.playing {
            if let Some(track) = self.current_track().cloned() {
                self.audio.start(&track.path);
            }
        }
        self.sync_tile();
        let _ = self.save();
        true
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.apply_shuffle_order();
        } else {
            let current = self.current_track_index();
            self.queue.sort_unstable();
            self.queue_pos = current.and_then(|idx| self.queue.iter().position(|&x| x == idx));
        }
        let _ = self.save();
        self.shuffle
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = self.repeat.next();
        let _ = self.save();
        self.repeat
    }

    pub fn tick(&mut self) {
        if !self.playing {
            return;
        }
        let Some(duration) = self.current_track().map(|t| t.duration_secs) else {
            self.playing = false;
            return;
        };
        if self.elapsed_secs + 1 >= duration {
            self.next_track();
        } else {
            self.elapsed_secs += 1;
        }
    }

    pub fn artists(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for t in &self.tracks {
            if !t.artist.is_empty() {
                *counts.entry(t.artist.clone()).or_insert(0) += 1;
            }
        }
        counts.into_iter().collect()
    }

    pub fn albums(&self) -> Vec<(String, String, usize)> {
        let mut map: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for t in &self.tracks {
            if !t.album.is_empty() {
                let entry = map.entry(t.album.clone()).or_insert_with(|| (t.artist.clone(), 0));
                entry.1 += 1;
            }
        }
        map.into_iter().map(|(album, (artist, count))| (album, artist, count)).collect()
    }

    pub fn tracks_for_artist(&self, artist: &str) -> Vec<usize> {
        self.tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| (t.artist == artist).then_some(i))
            .collect()
    }

    pub fn tracks_for_album(&self, album: &str) -> Vec<usize> {
        self.tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| (t.album == album).then_some(i))
            .collect()
    }

    pub fn create_playlist(&mut self, name: &str) -> Result<String, &'static str> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err("Enter a playlist name.");
        }
        let id = format!("pl-{}", self.next_playlist_id);
        self.next_playlist_id += 1;
        self.playlists.push(Playlist { id: id.clone(), name: clean.to_string(), track_ids: Vec::new() });
        if !self.save() {
            return Err("Couldn't save the playlist");
        }
        Ok(id)
    }

    pub fn delete_playlist(&mut self, id: &str) -> bool {
        let before = self.playlists.len();
        self.playlists.retain(|p| p.id != id);
        if self.playlists.len() != before {
            self.save()
        } else {
            false
        }
    }

    pub fn add_to_playlist(&mut self, playlist_id: &str, track_index: usize) -> bool {
        let Some(track_id) = self.tracks.get(track_index).map(|t| t.id.clone()) else {
            return false;
        };
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == playlist_id) else {
            return false;
        };
        if !pl.track_ids.contains(&track_id) {
            pl.track_ids.push(track_id);
        }
        self.save()
    }

    pub fn playlist_tracks(&self, playlist_id: &str) -> Vec<usize> {
        let Some(pl) = self.playlists.iter().find(|p| p.id == playlist_id) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        pl.track_ids
            .iter()
            .filter_map(|id| self.tracks.iter().position(|t| &t.id == id))
            .filter(|&idx| seen.insert(idx))
            .collect()
    }

    pub fn sync_tile(&self) {
        match self.current_track() {
            Some(track) => {
                let subtitle = if !track.artist.is_empty() {
                    track.artist.clone()
                } else if !track.album.is_empty() {
                    track.album.clone()
                } else {
                    tr("Unknown artist")
                };
                self.tile.update(0, &track.title, &subtitle);
            }
            None => self.tile.clear(),
        }
    }

    fn apply_shuffle_order(&mut self) {
        if self.queue.len() <= 1 {
            return;
        }
        let current = self.current_track_index();
        let mut rest: Vec<usize> = self
            .queue
            .iter()
            .copied()
            .filter(|&idx| Some(idx) != current)
            .collect();
        // Deterministic Fisher-Yates using a simple xorshift seeded from queue size.
        let mut state: u64 = (rest.len() as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for i in (1..rest.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let j = (state as usize) % (i + 1);
            rest.swap(i, j);
        }
        self.queue.clear();
        if let Some(cur) = current {
            self.queue.push(cur);
            self.queue_pos = Some(0);
        }
        self.queue.extend(rest);
    }

    fn save(&self) -> bool {
        let data = PersistedLibrary {
            playlists: self.playlists.clone(),
            shuffle: self.shuffle,
            repeat: self.repeat,
            last_track_id: self.current_track().map(|t| t.id.clone()),
            next_playlist_id: self.next_playlist_id,
        };
        let Ok(json) = serde_json::to_string_pretty(&data) else {
            return false;
        };
        paths::write_atomic(&self.data_path, &json).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_music_tree(root: &Path) {
        let files = [
            "Mariza/Fado Tradicional/01 - Rosa Branca.flac",
            "Mariza/Fado Tradicional/02 - Chuva.mp3",
            "Madredeus/O Paraiso/01. Haja o que Houver.ogg",
            "Amalia Rodrigues - Estranha Forma de Vida.opus",
            "notes.txt",
            ".hidden/secret.mp3",
        ];
        for rel in files {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b"audio").unwrap();
        }
    }

    #[test]
    fn scans_and_parses_metadata() {
        let dir = tempfile::tempdir().unwrap();
        make_music_tree(dir.path());
        let tracks = scan_dir(dir.path());
        assert_eq!(tracks.len(), 4);

        let amalia = tracks.iter().find(|t| t.artist == "Amalia Rodrigues").unwrap();
        assert_eq!(amalia.title, "Estranha Forma de Vida");
        assert_eq!(amalia.album, "");

        let rosa = tracks.iter().find(|t| t.title == "Rosa Branca").unwrap();
        assert_eq!(rosa.artist, "Mariza");
        assert_eq!(rosa.album, "Fado Tradicional");
        assert_eq!(rosa.track_number, Some(1));
    }

    #[test]
    fn queue_shuffle_repeat_playlists_and_tile() {
        let dir = tempfile::tempdir().unwrap();
        let music_root = dir.path().join("Music");
        make_music_tree(&music_root);
        let data = dir.path().join("data/azulejo.music/library.json");
        std::env::set_var("XDG_STATE_HOME", dir.path().join("state"));
        std::env::set_var("AZULEJO_MUSIC_NO_AUDIO", "1");

        let tile = Tile::new("azulejo.music");
        let mut player = MusicPlayer::load(&music_root, data.clone(), tile.clone());
        assert_eq!(player.tracks().len(), 4);
        assert_eq!(player.artists().len(), 3);
        assert_eq!(player.albums().len(), 2);

        // Play first track and check live tile.
        assert!(player.play_track(0));
        assert!(player.is_playing());
        let first_title = player.current_track().unwrap().title.clone();
        let tile_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(tile.path()).unwrap()).unwrap();
        assert_eq!(tile_json["title"].as_str(), Some(first_title.as_str()));

        // Repeat One stays on same track.
        assert_eq!(player.cycle_repeat(), RepeatMode::All);
        assert_eq!(player.cycle_repeat(), RepeatMode::One);
        assert!(player.next_track());
        assert_eq!(player.current_track().unwrap().title, first_title);

        // Repeat Off advances through queue.
        assert_eq!(player.cycle_repeat(), RepeatMode::Off);
        assert!(player.next_track());
        assert_ne!(player.current_track().unwrap().title, first_title);

        // Shuffle toggle keeps current track active.
        let before = player.current_track().unwrap().id.clone();
        assert!(player.toggle_shuffle());
        assert_eq!(player.current_track().unwrap().id, before);

        // Playlists persist across reload.
        let pl_id = player.create_playlist("Lisboa").unwrap();
        assert!(player.add_to_playlist(&pl_id, 0));
        assert!(player.add_to_playlist(&pl_id, 1));
        assert_eq!(player.playlist_tracks(&pl_id), vec![0, 1]);

        let reloaded = MusicPlayer::load(&music_root, data, tile);
        assert_eq!(reloaded.playlists().len(), 1);
        assert_eq!(reloaded.playlists()[0].name, "Lisboa");
        assert_eq!(reloaded.playlist_tracks(&pl_id).len(), 2);
        assert!(reloaded.shuffle());
    }
}
