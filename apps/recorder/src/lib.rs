// SPDX-License-Identifier: MIT
//! AzulejoOS Voice Recorder app.

mod capture;
pub mod model;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use azulejo::{tr, Tile};
use model::{format_duration, CaptureState, RecorderModel};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

struct Controller {
    model: RecorderModel,
    tile: Tile,
    selected_id: Option<String>,
}

impl Controller {
    fn sync_ui(&self, ui: &MainWindow) {
        let state = self.model.state();
        ui.set_recording(state == CaptureState::Recording);
        ui.set_paused(state == CaptureState::Paused);
        ui.set_capture_pending(self.model.capture_pending());
        ui.set_elapsed(format_duration(self.model.elapsed_s()).into());
        let playing = self.model.playing_id();
        ui.set_recordings(azulejo::list(self.model.recordings().iter().map(|r| {
            let is_playing = playing == Some(r.id.as_str());
            let dur = format_duration(r.duration_s);
            let size = azulejo::bytes(r.size_bytes);
            let subtitle = if is_playing {
                format!("{} · {} · {}", tr("Playing"), dur, size)
            } else {
                format!("{dur} · {size}")
            };
            RecordingRow {
                id: r.id.as_str().into(),
                title: r.title.as_str().into(),
                subtitle: subtitle.into(),
                detail: azulejo::when(r.created_s * 1000).into(),
                playing: is_playing,
            }
        })));
        match self.model.recordings().first() {
            Some(r) => self.tile.update(
                self.model.recordings().len() as u32,
                &r.title,
                &format_duration(r.duration_s),
            ),
            None => self.tile.clear(),
        }
    }
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let mut model = RecorderModel::open_default();
    let weak = ui.as_weak();
    model.set_capture_notify(Arc::new(move || {
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_capture_updated());
    }));
    let ctrl = Rc::new(RefCell::new(Controller {
        model,
        tile: Tile::new("azulejo.recorder"),
        selected_id: None,
    }));
    ctrl.borrow().sync_ui(&ui);

    let tick_timer = Rc::new(Timer::default());
    {
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        tick_timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let mut changed = false;
            if c.model.state() == CaptureState::Recording {
                c.model.tick();
                changed = true;
            }
            if c.model.poll_playback() {
                changed = true;
            }
            if changed {
                c.sync_ui(&ui);
            }
        });
    }

    ui.on_capture_updated({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            match c.model.poll_capture() {
                Ok(false) => {}
                Ok(true) => c.sync_ui(&ui),
                Err(_) => {
                    c.sync_ui(&ui);
                    ui.global::<App>()
                        .invoke_say(tr("Couldn't save the recording").into());
                }
            }
        }
    });

    ui.on_start_record({
        let (weak, ctrl, timer) = (ui.as_weak(), ctrl.clone(), tick_timer.clone());
        move || {
            let _ = &timer;
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.model.start_recording().is_err() {
                ui.global::<App>().invoke_say(tr("Couldn't save the recording").into());
            }
            c.sync_ui(&ui);
        }
    });

    ui.on_toggle_pause({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.model.toggle_pause().is_err() {
                ui.global::<App>()
                    .invoke_say(tr("Couldn't save the recording").into());
            }
            c.sync_ui(&ui);
        }
    });

    ui.on_stop_record({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let n = c.model.recordings().len() + 1;
            let default_title = tr("Recording {}").replace("{}", &n.to_string());
            if c.model.stop_recording(&default_title).is_err() {
                ui.global::<App>().invoke_say(tr("Couldn't save the recording").into());
            }
            c.sync_ui(&ui);
        }
    });

    ui.on_toggle_play({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            c.model.toggle_play(id.as_str());
            c.sync_ui(&ui);
        }
    });

    ui.on_open_recording({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let Some(rec) = c.model.find(id.as_str()).cloned() else {
                return;
            };
            c.selected_id = Some(rec.id.clone());
            ui.set_edit_title(rec.title.into());
            ui.set_title_error("".into());
            ui.set_edit_info(
                format!("{} · {}", format_duration(rec.duration_s), azulejo::bytes(rec.size_bytes)).into(),
            );
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_save_rename({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let title = ui.get_edit_title();
            if title.trim().is_empty() {
                ui.set_title_error(tr("Enter a title.").into());
                return;
            }
            let mut c = ctrl.borrow_mut();
            let Some(id) = c.selected_id.clone() else {
                return;
            };
            match c.model.rename(&id, &title) {
                Ok(true) => {
                    c.selected_id = None;
                    c.sync_ui(&ui);
                    ui.global::<App>().set_page(0);
                }
                _ => {
                    ui.global::<App>().invoke_say(tr("Couldn't rename the recording").into());
                }
            }
        }
    });

    ui.on_delete_recording({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            let Some(id) = c.selected_id.take() else {
                return;
            };
            match c.model.delete(&id) {
                Ok(Some(_)) => {
                    c.sync_ui(&ui);
                    ui.global::<App>().set_page(0);
                    ui.global::<App>()
                        .invoke_offer(tr("Recording deleted").into(), tr("undo").into());
                }
                _ => {
                    ui.global::<App>().invoke_say(tr("Couldn't delete the recording").into());
                }
            }
        }
    });

    ui.global::<App>().on_acted({
        let (weak, ctrl) = (ui.as_weak(), ctrl.clone());
        move || {
            let ui = weak.unwrap();
            let mut c = ctrl.borrow_mut();
            if c.model.undo_delete().is_err() {
                ui.global::<App>().invoke_say(tr("Couldn't save the recording").into());
            }
            c.sync_ui(&ui);
        }
    });

    Ok(ui)
}
