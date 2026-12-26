// SPDX-License-Identifier: MIT
//! Multi-device camera backend trait, Linux pipeline probe (`LinuxCameraBackend`),
//! and deterministic headless `MockCameraBackend` for tests.

use std::{
    env, fmt, fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};

use crate::model::{CameraSettings, CameraState, Lens};

/// Result of probing the device's camera hardware and permissions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareInfo {
    pub state: CameraState,
    pub lenses: Vec<Lens>,
    pub backend_name: String,
    pub detail: String,
}

/// Errors that can occur during photo or video capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    NoCamera,
    PermissionDenied,
    Busy,
    Failed(String),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCamera => write!(f, "no camera hardware available"),
            Self::PermissionDenied => write!(f, "camera permission denied"),
            Self::Busy => write!(f, "camera is busy"),
            Self::Failed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// Abstraction over device-specific Linux camera stacks and test mocks.
pub trait CameraBackend {
    fn probe(&mut self) -> HardwareInfo;
    fn capture_photo(
        &mut self,
        settings: &CameraSettings,
        dest: &Path,
    ) -> Result<PathBuf, CaptureError>;
    fn start_video(
        &mut self,
        settings: &CameraSettings,
        dest: &Path,
    ) -> Result<PathBuf, CaptureError>;
    fn stop_video(&mut self) -> Result<Option<PathBuf>, CaptureError>;
    fn release(&mut self);
}

/// Linux camera backend: probes `/dev/video*` + `rpicam-still` / `libcamera-still`.
/// Honestly reports `NoCamera` when no working capture pipeline exists yet,
/// and keeps the camera closed when permission is denied.
pub struct LinuxCameraBackend {
    state: CameraState,
    open: bool,
    still_tool: Option<&'static str>,
    video_tool: Option<&'static str>,
    recording: Option<(PathBuf, Child)>,
}

impl LinuxCameraBackend {
    pub fn new() -> Self {
        Self {
            state: CameraState::NoCamera,
            open: false,
            still_tool: None,
            video_tool: None,
            recording: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn permission_denied_by_env() -> bool {
        env::var("AZULEJO_CAMERA_PERMISSION")
            .ok()
            .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "denied" | "0" | "false"))
    }

    fn find_tool(candidates: &[&'static str]) -> Option<&'static str> {
        let path_var = env::var_os("PATH")?;
        for &tool in candidates {
            for dir in env::split_paths(&path_var) {
                let full = dir.join(tool);
                if full.is_file() {
                    return Some(tool);
                }
            }
        }
        None
    }

    fn has_video_nodes() -> bool {
        if !cfg!(target_os = "linux") {
            return false;
        }
        fs::read_dir("/dev")
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with("video"))
            })
    }
}

impl Default for LinuxCameraBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraBackend for LinuxCameraBackend {
    fn probe(&mut self) -> HardwareInfo {
        if Self::permission_denied_by_env() {
            self.release();
            self.state = CameraState::PermissionDenied;
            return HardwareInfo {
                state: CameraState::PermissionDenied,
                lenses: vec![Lens::Rear, Lens::Front],
                backend_name: "linux".into(),
                detail: "camera permission denied".into(),
            };
        }

        let still = Self::find_tool(&["rpicam-still", "libcamera-still"]);
        let video = Self::find_tool(&["rpicam-vid", "libcamera-vid"]);
        let has_dev = Self::has_video_nodes();

        if let (Some(tool), true) = (still, has_dev) {
            self.still_tool = Some(tool);
            self.video_tool = video;
            self.state = CameraState::Ready;
            self.open = true;
            HardwareInfo {
                state: CameraState::Ready,
                lenses: vec![Lens::Rear, Lens::Front],
                backend_name: tool.into(),
                detail: format!("{tool} ready"),
            }
        } else {
            self.still_tool = None;
            self.video_tool = None;
            self.state = CameraState::NoCamera;
            self.open = false;
            HardwareInfo {
                state: CameraState::NoCamera,
                lenses: vec![Lens::Rear, Lens::Front],
                backend_name: "linux".into(),
                detail: "no working camera pipeline found".into(),
            }
        }
    }

    fn capture_photo(
        &mut self,
        settings: &CameraSettings,
        dest: &Path,
    ) -> Result<PathBuf, CaptureError> {
        match self.state {
            CameraState::PermissionDenied => return Err(CaptureError::PermissionDenied),
            CameraState::NoCamera => return Err(CaptureError::NoCamera),
            CameraState::Ready => {}
        }
        if self.recording.is_some() {
            return Err(CaptureError::Busy);
        }
        let Some(tool) = self.still_tool else {
            return Err(CaptureError::NoCamera);
        };
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| CaptureError::Failed(e.to_string()))?;
        }

        let mut cmd = Command::new(tool);
        cmd.args(["--immediate", "--nopreview", "-o"])
            .arg(dest)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        if let Some(awb) = settings.pro.wb.awb_arg() {
            cmd.args(["--awb", awb]);
        }
        if let Some(us) = settings.pro.shutter.microseconds() {
            cmd.args(["--shutter", &us.to_string()]);
        }
        if let Some(iso) = settings.pro.iso.value() {
            let gain = (iso as f32) / 100.0;
            cmd.args(["--gain", &format!("{gain:.2}")]);
        }
        if settings.pro.ev.is_manual() {
            cmd.args(["--ev", &format!("{:.1}", settings.pro.ev.value())]);
        }

        let output = cmd
            .output()
            .map_err(|e| CaptureError::Failed(e.to_string()))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(CaptureError::Failed(if err.is_empty() {
                format!("{tool} exited with {}", output.status)
            } else {
                err
            }));
        }
        Ok(dest.to_path_buf())
    }

    fn start_video(
        &mut self,
        _settings: &CameraSettings,
        dest: &Path,
    ) -> Result<PathBuf, CaptureError> {
        match self.state {
            CameraState::PermissionDenied => return Err(CaptureError::PermissionDenied),
            CameraState::NoCamera => return Err(CaptureError::NoCamera),
            CameraState::Ready => {}
        }
        if self.recording.is_some() {
            return Err(CaptureError::Busy);
        }
        let Some(tool) = self.video_tool else {
            return Err(CaptureError::NoCamera);
        };
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| CaptureError::Failed(e.to_string()))?;
        }

        let child = Command::new(tool)
            .args(["--nopreview", "-t", "0", "-o"])
            .arg(dest)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| CaptureError::Failed(e.to_string()))?;

        self.recording = Some((dest.to_path_buf(), child));
        Ok(dest.to_path_buf())
    }

    fn stop_video(&mut self) -> Result<Option<PathBuf>, CaptureError> {
        let Some((path, mut child)) = self.recording.take() else {
            return Ok(None);
        };
        let _ = child.kill();
        let _ = child.wait();
        Ok(Some(path))
    }

    fn release(&mut self) {
        let _ = self.stop_video();
        self.open = false;
    }
}

impl Drop for LinuxCameraBackend {
    fn drop(&mut self) {
        self.release();
    }
}

/// Shared inspectable state for `MockCameraBackend` in unit and UI tests.
#[derive(Clone, Debug)]
pub struct MockCameraState {
    pub state: CameraState,
    pub lenses: Vec<Lens>,
    pub open: bool,
    pub released: bool,
    pub probe_calls: u32,
    pub captures: Vec<(PathBuf, CameraSettings)>,
    pub videos: Vec<PathBuf>,
    pub recording: Option<PathBuf>,
}

/// Deterministic mock camera backend for headless unit & Slint UI testing.
pub struct MockCameraBackend {
    shared: Arc<Mutex<MockCameraState>>,
}

impl MockCameraBackend {
    pub fn new(state: CameraState) -> (Self, Arc<Mutex<MockCameraState>>) {
        Self::with_lenses(state, vec![Lens::Rear, Lens::Front])
    }

    pub fn with_lenses(
        state: CameraState,
        lenses: Vec<Lens>,
    ) -> (Self, Arc<Mutex<MockCameraState>>) {
        let shared = Arc::new(Mutex::new(MockCameraState {
            state,
            lenses,
            open: false,
            released: false,
            probe_calls: 0,
            captures: Vec::new(),
            videos: Vec::new(),
            recording: None,
        }));
        (
            Self {
                shared: shared.clone(),
            },
            shared,
        )
    }
}

/// Minimal valid 1x1 JPEG bytes written by `MockCameraBackend` so saved files
/// are real JPEG files that Photos or image decoders can inspect.
const MINIMAL_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06,
    0x05, 0x08, 0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B,
    0x0C, 0x19, 0x12, 0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20,
    0x24, 0x2E, 0x27, 0x20, 0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31,
    0x34, 0x34, 0x34, 0x1F, 0x27, 0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF,
    0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00,
    0x1F, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
    0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x7F, 0xA0, 0xFF, 0xD9,
];

impl CameraBackend for MockCameraBackend {
    fn probe(&mut self) -> HardwareInfo {
        let mut s = self.shared.lock().unwrap();
        s.probe_calls += 1;
        s.open = s.state == CameraState::Ready;
        HardwareInfo {
            state: s.state,
            lenses: s.lenses.clone(),
            backend_name: "mock".into(),
            detail: match s.state {
                CameraState::Ready => "mock camera ready".into(),
                CameraState::NoCamera => "mock no camera".into(),
                CameraState::PermissionDenied => "mock permission denied".into(),
            },
        }
    }

    fn capture_photo(
        &mut self,
        settings: &CameraSettings,
        dest: &Path,
    ) -> Result<PathBuf, CaptureError> {
        let mut s = self.shared.lock().unwrap();
        match s.state {
            CameraState::PermissionDenied => return Err(CaptureError::PermissionDenied),
            CameraState::NoCamera => return Err(CaptureError::NoCamera),
            CameraState::Ready => {}
        }
        if s.recording.is_some() {
            return Err(CaptureError::Busy);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| CaptureError::Failed(e.to_string()))?;
        }
        fs::write(dest, MINIMAL_JPEG).map_err(|e| CaptureError::Failed(e.to_string()))?;
        s.captures.push((dest.to_path_buf(), settings.clone()));
        Ok(dest.to_path_buf())
    }

    fn start_video(
        &mut self,
        _settings: &CameraSettings,
        dest: &Path,
    ) -> Result<PathBuf, CaptureError> {
        let mut s = self.shared.lock().unwrap();
        match s.state {
            CameraState::PermissionDenied => return Err(CaptureError::PermissionDenied),
            CameraState::NoCamera => return Err(CaptureError::NoCamera),
            CameraState::Ready => {}
        }
        if s.recording.is_some() {
            return Err(CaptureError::Busy);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| CaptureError::Failed(e.to_string()))?;
        }
        s.recording = Some(dest.to_path_buf());
        Ok(dest.to_path_buf())
    }

    fn stop_video(&mut self) -> Result<Option<PathBuf>, CaptureError> {
        let mut s = self.shared.lock().unwrap();
        let Some(path) = s.recording.take() else {
            return Ok(None);
        };
        fs::write(&path, b"ftypmp42").map_err(|e| CaptureError::Failed(e.to_string()))?;
        s.videos.push(path.clone());
        Ok(Some(path))
    }

    fn release(&mut self) {
        let mut s = self.shared.lock().unwrap();
        s.recording = None;
        s.open = false;
        s.released = true;
    }
}

impl Drop for MockCameraBackend {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{IsoSetting, ShutterSpeed};

    #[test]
    fn mock_ready_captures_and_releases_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("IMG_20261226_030405.jpg");
        let (mut backend, state) = MockCameraBackend::new(CameraState::Ready);

        let info = backend.probe();
        assert_eq!(info.state, CameraState::Ready);
        assert!(state.lock().unwrap().open);

        let mut settings = CameraSettings::default();
        settings.pro.iso = IsoSetting::Iso400;
        settings.pro.shutter = ShutterSpeed::S1_250;

        let saved = backend.capture_photo(&settings, &dest).unwrap();
        assert_eq!(saved, dest);
        assert!(dest.is_file());
        let bytes = fs::read(&dest).unwrap();
        assert!(bytes.starts_with(&[0xFF, 0xD8]) && bytes.ends_with(&[0xFF, 0xD9]));
        assert_eq!(state.lock().unwrap().captures.len(), 1);
        assert_eq!(state.lock().unwrap().captures[0].1.pro.iso, IsoSetting::Iso400);

        drop(backend);
        assert!(!state.lock().unwrap().open);
        assert!(state.lock().unwrap().released);
    }

    #[test]
    fn mock_permission_denied_keeps_camera_closed() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("IMG_denied.jpg");
        let (mut backend, state) = MockCameraBackend::new(CameraState::PermissionDenied);

        let info = backend.probe();
        assert_eq!(info.state, CameraState::PermissionDenied);
        assert!(!state.lock().unwrap().open);

        let err = backend
            .capture_photo(&CameraSettings::default(), &dest)
            .unwrap_err();
        assert_eq!(err, CaptureError::PermissionDenied);
        assert!(!dest.exists());
    }

    #[test]
    fn mock_no_camera_refuses_capture() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("IMG_none.jpg");
        let (mut backend, state) = MockCameraBackend::new(CameraState::NoCamera);

        let info = backend.probe();
        assert_eq!(info.state, CameraState::NoCamera);
        assert!(!state.lock().unwrap().open);

        let err = backend
            .capture_photo(&CameraSettings::default(), &dest)
            .unwrap_err();
        assert_eq!(err, CaptureError::NoCamera);
        assert!(!dest.exists());
    }

    #[test]
    fn mock_video_start_and_stop() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("VID_20261226_030405.mp4");
        let (mut backend, state) = MockCameraBackend::new(CameraState::Ready);
        backend.probe();

        backend
            .start_video(&CameraSettings::default(), &dest)
            .unwrap();
        assert!(state.lock().unwrap().recording.is_some());
        let stopped = backend.stop_video().unwrap().unwrap();
        assert_eq!(stopped, dest);
        assert!(dest.is_file());
        assert_eq!(state.lock().unwrap().videos.len(), 1);
    }
}
