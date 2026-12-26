// SPDX-License-Identifier: MIT
use std::fs;

use azulejo::testing::Driver;
use azulejo_camera::{
    backend::MockCameraBackend,
    model::{CameraSettings, CameraState, IsoSetting, Lens, ShutterSpeed, WhiteBalance},
};
use slint::ComponentHandle;

#[test]
fn camera_app_flows() {
    let home = tempfile::tempdir().unwrap();
    let d = azulejo::testing::start(home.path());

    for (theme, settings) in [
        ("dark", "{}"),
        ("light", r#"{"light":true}"#),
        ("large", r#"{"textScale":2}"#),
    ] {
        for language in ["en", "pt"] {
            d.settings(settings);
            ready_pro_and_capture_flow(&d, language, theme);
        }
    }

    permission_denied_keeps_camera_closed(&d);
    no_camera_reports_honestly(&d);
}

fn ready_pro_and_capture_flow(d: &Driver, language: &str, theme: &str) {
    azulejo::lang::set(language);
    let t = |en: &'static str, pt: &'static str| if language == "pt" { pt } else { en };

    let dir = tempfile::tempdir().unwrap();
    let capture_dir = dir.path().join("Pictures").join("Camera");
    let settings_path = dir.path().join("camera.json");

    let (backend, mock) = MockCameraBackend::with_lenses(
        CameraState::Ready,
        vec![Lens::Rear, Lens::Front, Lens::Ultrawide],
    );
    let ui = azulejo_camera::open_with_backend(
        Box::new(backend),
        capture_dir.clone(),
        settings_path.clone(),
    )
    .unwrap();
    ui.show().unwrap();
    d.wait(200);

    assert!(mock.lock().unwrap().open, "ready camera should be opened");
    assert_eq!(ui.get_camera_state(), 0);
    assert!(!ui.get_pro_open());
    assert!(!ui.get_pro_manual());

    // Top bar toggles: flash, timer, grid, aspect, lens.
    // The row moves under a finger when its texts are long; Pro stays.
    let row = |label: &str| {
        for _ in 0..16 {
            let end = d.place(&ui, t("Pro controls", "Controlos Pro")).0;
            let seen = d.all(&ui, label).first().map(|e| (e.absolute_position().x, e.size().width));
            match seen {
                Some((x, w)) if x >= 7. && x + w <= end => return d.tap(&ui, label),
                Some((x, _)) if x < 7. => d.swipe((100., 30.), (180., 30.)),
                _ => d.swipe((220., 30.), (100., 30.)),
            }
        }
        panic!("{label} can't be reached");
    };
    row(t("Flash", "Flash"));
    assert!(ui.get_flash_active());
    row(t("Grid", "Grelha"));
    assert_eq!(ui.get_grid_mode(), 1, "rule of thirds 3x3 grid");
    row(t("Aspect ratio", "Proporção"));
    assert!(ui.get_is_wide());
    row(t("Switch camera", "Mudar câmara"));
    assert_eq!(ui.get_lens_text().as_str(), t("Front", "Frontal"));

    // Open Pro manual controls and adjust ISO, WB, and Shutter dials.
    d.tap(&ui, t("Pro controls", "Controlos Pro"));
    assert!(ui.get_pro_open());

    d.tap(&ui, "ISO");
    assert_eq!(ui.get_active_dial(), 2);
    d.tap(&ui, "400");
    assert!(ui.get_pro_manual());

    d.tap(&ui, t("White balance", "Equilíbrio de brancos"));
    assert_eq!(ui.get_active_dial(), 0);
    d.tap(&ui, t("Cloudy", "Nublado"));

    d.tap(&ui, t("Shutter speed", "Velocidade do obturador"));
    assert_eq!(ui.get_active_dial(), 3);
    d.tap(&ui, "1/250");

    d.shot(&format!("camera-{language}-{theme}-pro"));

    // Capture a still photo with Pro settings applied.
    d.tap(&ui, t("Take photo", "Tirar foto"));
    assert_eq!(ui.get_capture_count(), 1);
    {
        let m = mock.lock().unwrap();
        assert_eq!(m.captures.len(), 1);
        let (saved_path, used) = &m.captures[0];
        assert!(saved_path.starts_with(&capture_dir));
        assert!(saved_path.is_file());
        assert_eq!(used.pro.iso, IsoSetting::Iso400);
        assert_eq!(used.pro.wb, WhiteBalance::Cloudy);
        assert_eq!(used.pro.shutter, ShutterSpeed::S1_250);
    }

    // Reset all Pro controls to Auto.
    d.tap(&ui, t("Reset to Auto", "Repor Automático"));
    assert!(!ui.get_pro_manual());

    // Back closes active dial first, then Pro strip.
    d.back();
    assert_eq!(ui.get_active_dial(), -1);
    assert!(ui.get_pro_open());
    d.back();
    assert!(!ui.get_pro_open());

    // Switch to Video mode, record briefly, and stop.
    d.tap(&ui, t("Switch to Video", "Mudar para Vídeo"));
    assert_eq!(ui.get_capture_mode(), 1);
    d.tap(&ui, t("Start recording", "Iniciar gravação"));
    assert!(ui.get_recording());
    d.wait(1100);
    assert_eq!(ui.get_elapsed().as_str(), "00:01");
    d.tap(&ui, t("Stop recording", "Parar gravação"));
    assert!(!ui.get_recording());
    assert_eq!(ui.get_capture_count(), 2);
    assert_eq!(mock.lock().unwrap().videos.len(), 1);

    // Persisted settings were written cleanly.
    let persisted = CameraSettings::load_from(&settings_path);
    assert_eq!(persisted.lens, Lens::Front);
    assert_eq!(persisted.grid.as_index(), 1);

    // Closing the app releases the camera cleanly. A window on the screen keeps
    // itself alive: it's hidden first, as `run` does when the app ends.
    ui.hide().unwrap();
    drop(ui);
    let m = mock.lock().unwrap();
    assert!(!m.open, "dropping the camera window must release hardware");
    assert!(m.released);
}

fn permission_denied_keeps_camera_closed(d: &Driver) {
    azulejo::lang::set("en");
    d.settings("{}");

    let dir = tempfile::tempdir().unwrap();
    let capture_dir = dir.path().join("Camera");
    let settings_path = dir.path().join("camera.json");

    let (backend, mock) = MockCameraBackend::new(CameraState::PermissionDenied);
    let ui = azulejo_camera::open_with_backend(
        Box::new(backend),
        capture_dir.clone(),
        settings_path,
    )
    .unwrap();
    ui.show().unwrap();
    d.wait(200);

    assert_eq!(ui.get_camera_state(), 2);
    assert!(
        !mock.lock().unwrap().open,
        "denying permission must keep the camera closed"
    );
    assert!(d.shows(&ui, "Camera permission denied"));

    // Pressing shutter while denied must not create any file.
    d.tap(&ui, "Take photo");
    assert_eq!(ui.get_capture_count(), 0);
    assert!(mock.lock().unwrap().captures.is_empty());
    assert!(!capture_dir.exists());

    ui.hide().unwrap();
    drop(ui);
    assert!(mock.lock().unwrap().released);
}

fn no_camera_reports_honestly(d: &Driver) {
    azulejo::lang::set("en");
    d.settings("{}");

    let dir = tempfile::tempdir().unwrap();
    let capture_dir = dir.path().join("Camera");
    let settings_path = dir.path().join("camera.json");

    let (backend, mock) = MockCameraBackend::new(CameraState::NoCamera);
    let ui = azulejo_camera::open_with_backend(
        Box::new(backend),
        capture_dir.clone(),
        settings_path,
    )
    .unwrap();
    ui.show().unwrap();
    d.wait(200);

    assert_eq!(ui.get_camera_state(), 1);
    assert!(!mock.lock().unwrap().open);
    assert!(d.shows(&ui, "Camera not available"));

    d.tap(&ui, "Take photo");
    assert_eq!(ui.get_capture_count(), 0);
    assert!(fs::read_dir(&capture_dir).is_err());

    ui.hide().unwrap();
    drop(ui);
    assert!(mock.lock().unwrap().released);
}
