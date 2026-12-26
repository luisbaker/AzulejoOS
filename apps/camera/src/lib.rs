// SPDX-License-Identifier: MIT
//! The AzulejoOS Camera app: Pro manual dials (WB, Focus, ISO, Shutter, EV),
//! Photo/Video modes, framing grids, timer, flash, multi-lens switching,
//! Photos shortcut, and multi-device Linux camera backend.

pub mod backend;
pub mod model;

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use azulejo::tr;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    backend::{CameraBackend, CaptureError, HardwareInfo, LinuxCameraBackend},
    model::{
        capture_dir, format_elapsed, next_capture_path, now_unix_secs, CameraSettings,
        CameraState, CaptureMode, EvCompensation, FlashMode, FocusMode, GridMode, IsoSetting,
        Lens, ProDial, ShutterSpeed, TimerMode as SelfTimer, WhiteBalance,
    },
};

slint::include_modules!();

struct Controller {
    ui: slint::Weak<MainWindow>,
    backend: Box<dyn CameraBackend>,
    hardware: HardwareInfo,
    settings: CameraSettings,
    settings_path: PathBuf,
    capture_dir: PathBuf,
    active_dial: Option<ProDial>,
    recording: bool,
    elapsed_secs: u32,
    countdown_left: u32,
    capture_count: i32,
    last_capture: Option<PathBuf>,
    record_timer: Timer,
    countdown_timer: Timer,
    flash_timer: Timer,
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.record_timer.stop();
        self.countdown_timer.stop();
        self.flash_timer.stop();
        self.backend.release();
    }
}

fn flash_label(f: FlashMode) -> String {
    match f {
        FlashMode::Auto => tr("Flash: Auto"),
        FlashMode::On => tr("Flash: On"),
        FlashMode::Off => tr("Flash: Off"),
    }
}

fn timer_label(t: SelfTimer) -> String {
    match t {
        SelfTimer::Off => tr("Timer: Off"),
        SelfTimer::Sec3 => "3s".into(),
        SelfTimer::Sec10 => "10s".into(),
    }
}

fn grid_label(g: GridMode) -> String {
    match g {
        GridMode::Off => tr("Grid: Off"),
        GridMode::Thirds => "3×3".into(),
        GridMode::Golden => tr("Golden"),
        GridMode::Square => "1:1".into(),
    }
}

fn lens_label(l: Lens) -> String {
    match l {
        Lens::Rear => tr("Rear"),
        Lens::Front => tr("Front"),
        Lens::Ultrawide => tr("Wide"),
        Lens::Telephoto => tr("Tele"),
    }
}

fn wb_label(wb: WhiteBalance) -> String {
    match wb {
        WhiteBalance::Auto => tr("Auto"),
        WhiteBalance::Daylight => tr("Daylight"),
        WhiteBalance::Cloudy => tr("Cloudy"),
        WhiteBalance::Tungsten => tr("Tungsten"),
        WhiteBalance::Fluorescent => tr("Fluorescent"),
    }
}

fn wb_short(wb: WhiteBalance) -> String {
    match wb {
        WhiteBalance::Auto => tr("Auto"),
        WhiteBalance::Daylight => tr("Sun"),
        WhiteBalance::Cloudy => tr("Cloud"),
        WhiteBalance::Tungsten => tr("Lamp"),
        WhiteBalance::Fluorescent => tr("Fluor"),
    }
}

fn focus_label(f: FocusMode) -> String {
    match f {
        FocusMode::Auto => tr("Auto"),
        FocusMode::Manual(0) => tr("Macro"),
        FocusMode::Manual(100) => tr("Infinity"),
        FocusMode::Manual(v) => format!("{v}%"),
    }
}

fn iso_label(iso: IsoSetting) -> String {
    match iso.value() {
        None => tr("Auto"),
        Some(v) => v.to_string(),
    }
}

fn shutter_label(s: ShutterSpeed) -> String {
    match s {
        ShutterSpeed::Auto => tr("Auto"),
        _ => s.label().into(),
    }
}

impl Controller {
    fn ui(&self) -> Option<MainWindow> {
        self.ui.upgrade()
    }

    fn say(&self, text: &str) {
        if let Some(ui) = self.ui() {
            ui.global::<App>().invoke_say(text.into());
        }
    }

    fn save_settings(&self) {
        let _ = self.settings.save_to(&self.settings_path);
    }

    fn sync_ui(&self) {
        let Some(ui) = self.ui() else { return };
        ui.set_camera_state(self.hardware.state.as_code());
        ui.set_capture_mode(match self.settings.mode {
            CaptureMode::Photo => 0,
            CaptureMode::Video => 1,
        });
        ui.set_recording(self.recording);
        ui.set_elapsed(format_elapsed(self.elapsed_secs).into());
        ui.set_countdown(self.countdown_left as i32);

        ui.set_flash_text(flash_label(self.settings.flash).into());
        ui.set_flash_active(self.settings.flash == FlashMode::On);
        ui.set_flash_off(self.settings.flash == FlashMode::Off);
        ui.set_timer_text(timer_label(self.settings.timer).into());
        ui.set_timer_active(self.settings.timer != SelfTimer::Off);
        ui.set_grid_mode(self.settings.grid.as_index());
        ui.set_grid_text(grid_label(self.settings.grid).into());
        ui.set_aspect_text(self.settings.aspect.label().into());
        ui.set_is_wide(self.settings.aspect == model::AspectRatio::SixteenNine);
        ui.set_lens_text(lens_label(self.settings.lens).into());

        ui.set_pro_open(self.settings.pro_open);
        ui.set_pro_manual(self.settings.pro.is_manual());
        ui.set_active_dial(self.active_dial.map_or(-1, ProDial::as_index));

        let pills = [
            ProPill {
                code: "WB".into(),
                name: tr("White balance").into(),
                value: wb_short(self.settings.pro.wb).into(),
                manual: self.settings.pro.wb.is_manual(),
                active: self.active_dial == Some(ProDial::Wb),
            },
            ProPill {
                code: "MF".into(),
                name: tr("Manual focus").into(),
                value: focus_label(self.settings.pro.focus).into(),
                manual: self.settings.pro.focus.is_manual(),
                active: self.active_dial == Some(ProDial::Focus),
            },
            ProPill {
                code: "ISO".into(),
                name: "ISO".into(),
                value: iso_label(self.settings.pro.iso).into(),
                manual: self.settings.pro.iso.is_manual(),
                active: self.active_dial == Some(ProDial::Iso),
            },
            ProPill {
                code: "S".into(),
                name: tr("Shutter speed").into(),
                value: shutter_label(self.settings.pro.shutter).into(),
                manual: self.settings.pro.shutter.is_manual(),
                active: self.active_dial == Some(ProDial::Shutter),
            },
            ProPill {
                code: "EV".into(),
                name: tr("Exposure").into(),
                value: self.settings.pro.ev.label().into(),
                manual: self.settings.pro.ev.is_manual(),
                active: self.active_dial == Some(ProDial::Ev),
            },
        ];
        ui.set_pro_pills(azulejo::list(pills));

        match self.active_dial {
            Some(ProDial::Wb) => {
                ui.set_dial_title(tr("White balance").into());
                ui.set_dial_value(wb_label(self.settings.pro.wb).into());
                let sel = self.settings.pro.wb.index();
                ui.set_dial_options(azulejo::list(WhiteBalance::ALL.iter().enumerate().map(
                    |(i, &v)| DialOption {
                        label: wb_label(v).into(),
                        selected: i == sel,
                    },
                )));
            }
            Some(ProDial::Focus) => {
                ui.set_dial_title(tr("Manual focus").into());
                ui.set_dial_value(focus_label(self.settings.pro.focus).into());
                let sel = self.settings.pro.focus.dial_index();
                ui.set_dial_options(azulejo::list(FocusMode::DIAL_STEPS.iter().enumerate().map(
                    |(i, &v)| DialOption {
                        label: focus_label(v).into(),
                        selected: i == sel,
                    },
                )));
            }
            Some(ProDial::Iso) => {
                ui.set_dial_title("ISO".into());
                ui.set_dial_value(iso_label(self.settings.pro.iso).into());
                let sel = self.settings.pro.iso.index();
                ui.set_dial_options(azulejo::list(IsoSetting::ALL.iter().enumerate().map(
                    |(i, &v)| DialOption {
                        label: iso_label(v).into(),
                        selected: i == sel,
                    },
                )));
            }
            Some(ProDial::Shutter) => {
                ui.set_dial_title(tr("Shutter speed").into());
                ui.set_dial_value(shutter_label(self.settings.pro.shutter).into());
                let sel = self.settings.pro.shutter.index();
                ui.set_dial_options(azulejo::list(ShutterSpeed::ALL.iter().enumerate().map(
                    |(i, &v)| DialOption {
                        label: shutter_label(v).into(),
                        selected: i == sel,
                    },
                )));
            }
            Some(ProDial::Ev) => {
                ui.set_dial_title(tr("Exposure").into());
                ui.set_dial_value(self.settings.pro.ev.label().into());
                let sel = self.settings.pro.ev.index();
                ui.set_dial_options(azulejo::list(EvCompensation::ALL.iter().enumerate().map(
                    |(i, &v)| DialOption {
                        label: v.label().into(),
                        selected: i == sel,
                    },
                )));
            }
            None => {
                ui.set_dial_title("".into());
                ui.set_dial_value("".into());
                ui.set_dial_options(azulejo::list(std::iter::empty::<DialOption>()));
            }
        }

        ui.set_capture_count(self.capture_count);
        ui.set_last_capture_name(
            self.last_capture
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
        );
    }

    fn report_error(&self, err: CaptureError) {
        let msg = match err {
            CaptureError::PermissionDenied => tr("Camera permission denied"),
            CaptureError::NoCamera => tr("Camera not available"),
            CaptureError::Busy => tr("Camera is busy"),
            CaptureError::Failed(_) => tr("The camera couldn't capture that"),
        };
        self.say(&msg);
    }

    fn capture_photo_now(&mut self) {
        let dest = next_capture_path(&self.capture_dir, CaptureMode::Photo, now_unix_secs());
        match self.backend.capture_photo(&self.settings, &dest) {
            Ok(saved) => {
                self.capture_count += 1;
                self.last_capture = Some(saved);
                if let Some(ui) = self.ui() {
                    ui.set_shutter_flash(true);
                    let weak = self.ui.clone();
                    self.flash_timer.start(
                        TimerMode::SingleShot,
                        Duration::from_millis(140),
                        move || {
                            if let Some(ui) = weak.upgrade() {
                                ui.set_shutter_flash(false);
                            }
                        },
                    );
                }
                self.say(&tr("Photo saved"));
                self.sync_ui();
            }
            Err(err) => self.report_error(err),
        }
    }

    fn start_or_stop_video(&mut self, this: &Rc<RefCell<Self>>) {
        if self.recording {
            self.record_timer.stop();
            self.recording = false;
            match self.backend.stop_video() {
                Ok(Some(saved)) => {
                    self.capture_count += 1;
                    self.last_capture = Some(saved);
                    self.say(&tr("Video saved"));
                }
                Ok(None) => {}
                Err(err) => self.report_error(err),
            }
            self.elapsed_secs = 0;
            self.sync_ui();
            return;
        }

        let dest = next_capture_path(&self.capture_dir, CaptureMode::Video, now_unix_secs());
        match self.backend.start_video(&self.settings, &dest) {
            Ok(_) => {
                self.recording = true;
                self.elapsed_secs = 0;
                let weak_ctrl = Rc::downgrade(this);
                self.record_timer
                    .start(TimerMode::Repeated, Duration::from_secs(1), move || {
                        if let Some(ctrl) = weak_ctrl.upgrade() {
                            let mut c = ctrl.borrow_mut();
                            c.elapsed_secs += 1;
                            c.sync_ui();
                        }
                    });
                self.sync_ui();
            }
            Err(err) => self.report_error(err),
        }
    }

    fn trigger_shutter(&mut self, this: &Rc<RefCell<Self>>) {
        match self.hardware.state {
            CameraState::PermissionDenied => {
                self.report_error(CaptureError::PermissionDenied);
                return;
            }
            CameraState::NoCamera => {
                self.report_error(CaptureError::NoCamera);
                return;
            }
            CameraState::Ready => {}
        }

        if self.settings.mode == CaptureMode::Video {
            self.start_or_stop_video(this);
            return;
        }

        // Cancel an active countdown if tapped again.
        if self.countdown_left > 0 {
            self.countdown_timer.stop();
            self.countdown_left = 0;
            self.sync_ui();
            return;
        }

        let secs = self.settings.timer.seconds();
        if secs == 0 {
            self.capture_photo_now();
        } else {
            self.countdown_left = secs;
            let weak_ctrl = Rc::downgrade(this);
            self.countdown_timer
                .start(TimerMode::Repeated, Duration::from_secs(1), move || {
                    if let Some(ctrl) = weak_ctrl.upgrade() {
                        let mut c = ctrl.borrow_mut();
                        if c.countdown_left <= 1 {
                            c.countdown_timer.stop();
                            c.countdown_left = 0;
                            c.capture_photo_now();
                        } else {
                            c.countdown_left -= 1;
                            c.sync_ui();
                        }
                    }
                });
            self.sync_ui();
        }
    }
}

/// Opens the Camera app with the default Linux camera backend and user paths.
pub fn open() -> Result<MainWindow, slint::PlatformError> {
    open_with_backend(
        Box::new(LinuxCameraBackend::new()),
        capture_dir(),
        CameraSettings::default_path(),
    )
}

/// Opens the Camera app with an injected `CameraBackend` and custom directories (for tests).
pub fn open_with_backend(
    mut backend: Box<dyn CameraBackend>,
    out_dir: PathBuf,
    settings_path: PathBuf,
) -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let hardware = backend.probe();
    let mut settings = CameraSettings::load_from(&settings_path);
    if !hardware.lenses.is_empty() && !hardware.lenses.contains(&settings.lens) {
        settings.lens = hardware.lenses[0];
    }

    let ctrl = Rc::new(RefCell::new(Controller {
        ui: ui.as_weak(),
        backend,
        hardware,
        settings,
        settings_path,
        capture_dir: out_dir,
        active_dial: None,
        recording: false,
        elapsed_secs: 0,
        countdown_left: 0,
        capture_count: 0,
        last_capture: None,
        record_timer: Timer::default(),
        countdown_timer: Timer::default(),
        flash_timer: Timer::default(),
    }));
    ctrl.borrow().sync_ui();

    // The window can outlive the page: it must not keep the camera.
    ui.window().on_close_requested({
        let ctrl = Rc::downgrade(&ctrl);
        move || {
            if let Some(ctrl) = ctrl.upgrade() {
                ctrl.borrow_mut().backend.release();
            }
            slint::CloseRequestResponse::HideWindow
        }
    });

    ui.on_cycle_flash({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.settings.flash = c.settings.flash.next();
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_cycle_timer({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.settings.timer = c.settings.timer.next();
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_cycle_grid({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.settings.grid = c.settings.grid.next();
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_toggle_aspect({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.settings.aspect = c.settings.aspect.toggle();
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_cycle_lens({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            let lenses = c.hardware.lenses.clone();
            c.settings.lens = c.settings.lens.next_in(&lenses);
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_toggle_pro({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.settings.pro_open = !c.settings.pro_open;
            if !c.settings.pro_open {
                c.active_dial = None;
            }
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_select_dial({
        let ctrl = ctrl.clone();
        move |idx| {
            let mut c = ctrl.borrow_mut();
            let target = ProDial::from_index(idx);
            c.active_dial = if c.active_dial == target { None } else { target };
            c.sync_ui();
        }
    });

    ui.on_close_dial({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.active_dial = None;
            c.sync_ui();
        }
    });

    ui.on_choose_dial_option({
        let ctrl = ctrl.clone();
        move |opt_idx| {
            if opt_idx < 0 {
                return;
            }
            let idx = opt_idx as usize;
            let mut c = ctrl.borrow_mut();
            match c.active_dial {
                Some(ProDial::Wb) => c.settings.pro.wb = WhiteBalance::from_index(idx),
                Some(ProDial::Focus) => c.settings.pro.focus = FocusMode::from_dial_index(idx),
                Some(ProDial::Iso) => c.settings.pro.iso = IsoSetting::from_index(idx),
                Some(ProDial::Shutter) => c.settings.pro.shutter = ShutterSpeed::from_index(idx),
                Some(ProDial::Ev) => c.settings.pro.ev = EvCompensation::from_index(idx),
                None => return,
            }
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_reset_pro({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.settings.pro.reset_auto();
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_toggle_mode({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            if c.recording {
                return;
            }
            c.settings.mode = c.settings.mode.toggle();
            c.save_settings();
            c.sync_ui();
        }
    });

    ui.on_trigger_shutter({
        let ctrl = ctrl.clone();
        move || {
            let mut c = ctrl.borrow_mut();
            c.trigger_shutter(&ctrl);
        }
    });

    ui.on_open_photos({
        let ctrl = ctrl.clone();
        move || {
            let arg = ctrl
                .borrow()
                .last_capture
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !azulejo::open_app("azulejo.photos", &arg) {
                ctrl.borrow().say(&tr("Photos app is not installed"));
            }
        }
    });

    Ok(ui)
}
