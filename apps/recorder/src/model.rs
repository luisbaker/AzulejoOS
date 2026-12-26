// SPDX-License-Identifier: MIT
//! Voice recorder state, WAV file handling, and local metadata storage.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

const INDEX_FILE: &str = "recordings.json";
const SAMPLE_RATE: u32 = 16_000;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureState {
    #[default]
    Idle,
    Recording,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub duration_s: u64,
    pub created_s: i64,
    pub size_bytes: u64,
}

struct DeletedEntry {
    index: usize,
    recording: Recording,
    wav_bytes: Option<Vec<u8>>,
}

pub struct RecorderModel {
    dir: PathBuf,
    recordings: Vec<Recording>,
    state: CaptureState,
    elapsed_s: u64,
    active_id: Option<String>,
    active_file: Option<PathBuf>,
    playing_id: Option<String>,
    deleted: Option<DeletedEntry>,
    capture_proc: Option<Child>,
    play_proc: Option<Child>,
    simulate_audio: bool,
    seq: u64,
}

impl Drop for RecorderModel {
    fn drop(&mut self) {
        stop_child(&mut self.capture_proc);
        stop_child(&mut self.play_proc);
    }
}

fn stop_child(slot: &mut Option<Child>) {
    if let Some(mut child) = slot.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Builds a standard 44-byte RIFF/WAVE PCM header.
pub fn wav_header(sample_rate: u32, channels: u16, bits_per_sample: u16, data_len: u32) -> [u8; 44] {
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample) / 8;
    let block_align = channels * bits_per_sample / 8;
    let chunk_size = 36u32.saturating_add(data_len);
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&chunk_size.to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&bits_per_sample.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

/// Formats seconds as `MM:SS` or `H:MM:SS`.
pub fn format_duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let mins = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

fn spawn_capture(path: &Path) -> io::Result<Child> {
    if !cfg!(target_os = "linux") {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Audio capture is unavailable on this platform",
        ));
    }
    Command::new("pw-record")
        .args(["--format", "s16", "--rate", "16000", "--channels", "1"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .or_else(|_| {
            Command::new("arecord")
                .args(["-q", "-f", "S16_LE", "-r", "16000", "-c", "1", "-t", "wav"])
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        })
}

fn spawn_playback(path: &Path) -> Option<Child> {
    if !cfg!(target_os = "linux") || !path.exists() {
        return None;
    }
    Command::new("pw-play")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .or_else(|_| {
            Command::new("aplay")
                .arg("-q")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        })
        .ok()
}

fn default_simulate() -> bool {
    cfg!(test)
        || azulejo::simulated()
        || env::var_os("AZULEJO_RECORDER_SIMULATE").is_some()
        || env::var_os("AZULEJO_SHOTS").is_some()
}

impl RecorderModel {
    /// Opens the recorder store in the standard app data directory.
    pub fn open_default() -> Self {
        Self::open(azulejo::paths::app_data().join("azulejo.recorder"))
    }

    /// Opens the recorder store in a given directory.
    pub fn open(dir: PathBuf) -> Self {
        let index = dir.join(INDEX_FILE);
        let recordings: Vec<Recording> = fs::read_to_string(&index)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            dir,
            recordings,
            state: CaptureState::Idle,
            elapsed_s: 0,
            active_id: None,
            active_file: None,
            playing_id: None,
            deleted: None,
            capture_proc: None,
            play_proc: None,
            simulate_audio: default_simulate(),
            seq: 0,
        }
    }

    /// Forces simulated audio capture and playback (useful for headless tests).
    pub fn set_simulated(&mut self, simulate: bool) {
        self.simulate_audio = simulate;
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn state(&self) -> CaptureState {
        self.state
    }

    pub fn elapsed_s(&self) -> u64 {
        self.elapsed_s
    }

    pub fn recordings(&self) -> &[Recording] {
        &self.recordings
    }

    pub fn playing_id(&self) -> Option<&str> {
        self.playing_id.as_deref()
    }

    pub fn can_undo(&self) -> bool {
        self.deleted.is_some()
    }

    pub fn find(&self, id: &str) -> Option<&Recording> {
        self.recordings.iter().find(|r| r.id == id)
    }

    pub fn wav_path(&self, rec: &Recording) -> PathBuf {
        self.dir.join(&rec.filename)
    }

    fn next_id(&mut self) -> String {
        self.seq += 1;
        format!("{}-{}", azulejo::phone::now_ms(), self.seq)
    }

    fn save(&self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(&self.recordings)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        azulejo::paths::write_atomic(&self.dir.join(INDEX_FILE), &json)
    }

    pub fn start_recording(&mut self) -> io::Result<()> {
        if self.state != CaptureState::Idle {
            return Ok(());
        }
        self.stop_playback();
        fs::create_dir_all(&self.dir)?;
        let id = self.next_id();
        let path = self.dir.join(format!("rec-{id}.wav"));
        if !self.simulate_audio {
            self.capture_proc = Some(spawn_capture(&path)?);
        }
        self.active_id = Some(id);
        self.active_file = Some(path);
        self.elapsed_s = 0;
        self.state = CaptureState::Recording;
        Ok(())
    }

    pub fn pause_recording(&mut self) {
        if self.state == CaptureState::Recording {
            self.state = CaptureState::Paused;
        }
    }

    pub fn resume_recording(&mut self) {
        if self.state == CaptureState::Paused {
            self.state = CaptureState::Recording;
        }
    }

    pub fn toggle_pause(&mut self) {
        match self.state {
            CaptureState::Recording => self.pause_recording(),
            CaptureState::Paused => self.resume_recording(),
            CaptureState::Idle => {}
        }
    }

    /// Advances the elapsed timer by one second when actively recording.
    pub fn tick(&mut self) {
        if self.state == CaptureState::Recording {
            self.elapsed_s = self.elapsed_s.saturating_add(1);
        }
    }

    /// Clears the active recording when the capture backend exits unexpectedly.
    pub fn poll_capture(&mut self) -> io::Result<()> {
        let Some(child) = self.capture_proc.as_mut() else {
            return Ok(());
        };
        let error = match child.try_wait() {
            Ok(None) => return Ok(()),
            Ok(Some(status)) => io::Error::other(format!("Audio capture exited: {status}")),
            Err(error) => error,
        };
        stop_child(&mut self.capture_proc);
        if let Some(path) = self.active_file.take() {
            let _ = fs::remove_file(path);
        }
        self.active_id = None;
        self.state = CaptureState::Idle;
        self.elapsed_s = 0;
        Err(error)
    }

    /// Stops recording, finalizes the WAV file, and saves metadata.
    pub fn stop_recording(&mut self, default_title: &str) -> io::Result<Option<Recording>> {
        if self.state == CaptureState::Idle {
            return Ok(None);
        }
        self.poll_capture()?;
        stop_child(&mut self.capture_proc);
        let id = self.active_id.take().unwrap_or_else(|| self.next_id());
        let filename = format!("rec-{id}.wav");
        let path = self
            .active_file
            .take()
            .unwrap_or_else(|| self.dir.join(&filename));
        let duration_s = std::mem::take(&mut self.elapsed_s);
        self.state = CaptureState::Idle;

        let size_bytes = if self.simulate_audio {
            let pcm_len = (duration_s.clamp(1, 10) as u32) * 3_200;
            let header = wav_header(SAMPLE_RATE, CHANNELS, BITS_PER_SAMPLE, pcm_len);
            let mut bytes = Vec::with_capacity(44 + pcm_len as usize);
            bytes.extend_from_slice(&header);
            bytes.resize(44 + pcm_len as usize, 0);
            azulejo::paths::write_bytes(&path, &bytes)?;
            bytes.len() as u64
        } else {
            let size = fs::metadata(&path)?.len();
            if size <= 44 {
                let _ = fs::remove_file(&path);
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Audio capture produced no samples",
                ));
            }
            size
        };

        let title = if default_title.trim().is_empty() {
            format!("Recording {}", self.recordings.len() + 1)
        } else {
            default_title.trim().to_string()
        };

        let rec = Recording {
            id,
            title,
            filename,
            duration_s,
            created_s: now_secs(),
            size_bytes,
        };
        self.recordings.insert(0, rec.clone());
        if let Err(error) = self.save() {
            self.recordings.remove(0);
            return Err(error);
        }
        Ok(Some(rec))
    }

    /// Renames a recording. Rejects empty or whitespace-only titles.
    pub fn rename(&mut self, id: &str, new_title: &str) -> io::Result<bool> {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let Some(rec) = self.recordings.iter_mut().find(|r| r.id == id) else {
            return Ok(false);
        };
        if rec.title == trimmed {
            return Ok(true);
        }
        rec.title = trimmed.to_string();
        self.save()?;
        Ok(true)
    }

    /// Deletes a recording and keeps a copy in memory for undo.
    pub fn delete(&mut self, id: &str) -> io::Result<Option<Recording>> {
        let Some(index) = self.recordings.iter().position(|r| r.id == id) else {
            return Ok(None);
        };
        if self.playing_id.as_deref() == Some(id) {
            self.stop_playback();
        }
        let recording = self.recordings.remove(index);
        let wav_path = self.dir.join(&recording.filename);
        let wav_bytes = fs::read(&wav_path).ok();
        let _ = fs::remove_file(&wav_path);
        self.deleted = Some(DeletedEntry {
            index,
            recording: recording.clone(),
            wav_bytes,
        });
        self.save()?;
        Ok(Some(recording))
    }

    /// Restores the last deleted recording and its WAV file.
    pub fn undo_delete(&mut self) -> io::Result<bool> {
        let Some(entry) = self.deleted.take() else {
            return Ok(false);
        };
        if let Some(bytes) = entry.wav_bytes {
            azulejo::paths::write_bytes(&self.dir.join(&entry.recording.filename), &bytes)?;
        }
        let pos = entry.index.min(self.recordings.len());
        self.recordings.insert(pos, entry.recording);
        self.save()?;
        Ok(true)
    }

    /// Starts or stops playback of the given recording. Returns true if now playing.
    pub fn toggle_play(&mut self, id: &str) -> bool {
        if self.playing_id.as_deref() == Some(id) {
            self.stop_playback();
            return false;
        }
        self.stop_playback();
        let Some(rec) = self.find(id).cloned() else {
            return false;
        };
        if !self.simulate_audio {
            self.play_proc = spawn_playback(&self.wav_path(&rec));
        }
        self.playing_id = Some(rec.id);
        true
    }

    pub fn stop_playback(&mut self) {
        stop_child(&mut self.play_proc);
        self.playing_id = None;
    }

    /// Clears playback state if the background player process has exited.
    pub fn poll_playback(&mut self) -> bool {
        if let Some(child) = self.play_proc.as_mut() {
            if matches!(child.try_wait(), Ok(Some(_))) {
                self.play_proc = None;
                self.playing_id = None;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn record_pause_resume_stop_and_persist() {
        let tmp = tempfile::tempdir().unwrap();
        let mut model = RecorderModel::open(tmp.path().to_path_buf());
        assert_eq!(model.state(), CaptureState::Idle);
        assert!(model.recordings().is_empty());

        model.start_recording().unwrap();
        assert_eq!(model.state(), CaptureState::Recording);
        model.tick();
        model.tick();
        assert_eq!(model.elapsed_s(), 2);

        model.pause_recording();
        assert_eq!(model.state(), CaptureState::Paused);
        model.tick();
        assert_eq!(model.elapsed_s(), 2, "paused timer must not advance");

        model.resume_recording();
        assert_eq!(model.state(), CaptureState::Recording);
        model.tick();
        assert_eq!(model.elapsed_s(), 3);

        let rec = model.stop_recording("Morning memo").unwrap().unwrap();
        assert_eq!(model.state(), CaptureState::Idle);
        assert_eq!(model.elapsed_s(), 0);
        assert_eq!(rec.title, "Morning memo");
        assert_eq!(rec.duration_s, 3);
        assert!(rec.size_bytes >= 44);

        let wav = fs::read(model.wav_path(&rec)).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len() as u64, rec.size_bytes);

        let reloaded = RecorderModel::open(tmp.path().to_path_buf());
        assert_eq!(reloaded.recordings().len(), 1);
        assert_eq!(reloaded.recordings()[0], rec);
    }

    #[test]
    fn empty_real_capture_is_not_saved_as_silence() {
        let tmp = tempfile::tempdir().unwrap();
        let mut model = RecorderModel::open(tmp.path().to_path_buf());
        model.start_recording().unwrap();
        model.set_simulated(false);
        let path = model.active_file.clone().unwrap();
        fs::write(&path, wav_header(SAMPLE_RATE, CHANNELS, BITS_PER_SAMPLE, 0)).unwrap();

        assert_eq!(
            model.stop_recording("Failed capture").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(model.state(), CaptureState::Idle);
        assert!(model.recordings().is_empty());
        assert!(!path.exists());
        assert!(!tmp.path().join(INDEX_FILE).exists());
    }

    #[test]
    fn unexpected_capture_exit_discards_partial_output() {
        let tmp = tempfile::tempdir().unwrap();
        let mut model = RecorderModel::open(tmp.path().to_path_buf());
        model.start_recording().unwrap();
        let path = model.active_file.clone().unwrap();
        fs::write(&path, [0; 128]).unwrap();
        let mut child = Command::new(env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child.wait().unwrap();
        model.capture_proc = Some(child);

        assert!(model.poll_capture().is_err());
        assert_eq!(model.state(), CaptureState::Idle);
        assert!(model.poll_capture().is_ok());
        assert!(model.recordings().is_empty());
        assert!(!path.exists());
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn unavailable_capture_leaves_the_recorder_idle() {
        let tmp = tempfile::tempdir().unwrap();
        let mut model = RecorderModel::open(tmp.path().to_path_buf());
        model.set_simulated(false);

        assert_eq!(
            model.start_recording().unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(model.state(), CaptureState::Idle);
        assert!(model.recordings().is_empty());
    }

    #[test]
    fn rename_delete_undo_and_playback() {
        let tmp = tempfile::tempdir().unwrap();
        let mut model = RecorderModel::open(tmp.path().to_path_buf());
        model.start_recording().unwrap();
        model.tick();
        let rec = model.stop_recording("Clip 1").unwrap().unwrap();

        assert!(!model.rename(&rec.id, "   ").unwrap());
        assert!(model.rename(&rec.id, "Interview").unwrap());
        assert_eq!(model.find(&rec.id).unwrap().title, "Interview");

        assert!(model.toggle_play(&rec.id));
        assert_eq!(model.playing_id(), Some(rec.id.as_str()));

        let removed = model.delete(&rec.id).unwrap().unwrap();
        assert_eq!(removed.title, "Interview");
        assert!(model.recordings().is_empty());
        assert_eq!(model.playing_id(), None);
        assert!(!model.wav_path(&removed).exists());
        assert!(model.can_undo());

        assert!(model.undo_delete().unwrap());
        assert_eq!(model.recordings().len(), 1);
        assert_eq!(model.recordings()[0].title, "Interview");
        assert!(model.wav_path(&removed).exists());
        assert!(!model.can_undo());
    }

    #[test]
    fn format_durations() {
        assert_eq!(format_duration(0), "00:00");
        assert_eq!(format_duration(5), "00:05");
        assert_eq!(format_duration(65), "01:05");
        assert_eq!(format_duration(3661), "1:01:01");
    }

    #[test]
    fn portuguese_catalog_covers_all_strings() {
        fn collect(source: &str, needle: &str, out: &mut BTreeSet<String>) {
            for after in source.split(needle).skip(1) {
                let b = after.as_bytes();
                let mut end = 0;
                while end < b.len() && b[end] != b'"' {
                    end += if b[end] == b'\\' { 2 } else { 1 };
                }
                out.insert(after[..end].replace("\\\"", "\"").replace("\\\\", "\\"));
            }
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut keys = BTreeSet::new();
        let rs_needle = concat!("tr", "(\"");
        let slint_needle = concat!("@tr", "(\"");
        for sub in ["src", "ui"] {
            for entry in fs::read_dir(dir.join(sub)).unwrap() {
                let path = entry.unwrap().path();
                match path.extension().and_then(|e| e.to_str()) {
                    Some("rs") => collect(&fs::read_to_string(&path).unwrap(), rs_needle, &mut keys),
                    Some("slint") => collect(&fs::read_to_string(&path).unwrap(), slint_needle, &mut keys),
                    _ => {}
                }
            }
        }
        assert!(!keys.is_empty());
        let po_text = fs::read_to_string(dir.join("lang/pt.po")).unwrap().replace("\r\n", "\n");
        let catalog = azulejo::lang::parse(&po_text);
        for key in &keys {
            let Some((_, translated)) = catalog.iter().find(|(id, _)| id == key) else {
                panic!("lang/pt.po is missing translation for {key:?}");
            };
            assert_eq!(
                key.matches("{}").count(),
                translated.matches("{}").count(),
                "placeholder mismatch for {key:?}"
            );
        }
    }
}
