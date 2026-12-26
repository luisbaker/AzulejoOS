# AzulejoOS — Global Production Readiness Checklist

## Security & Core OS
- [ ] `TSK-001` Fix `apps/recorder` pause privacy bug (stop/pause real capture)
- [ ] `TSK-002` Sandbox `apps/browser` under `crates/sandbox`
- [ ] `TSK-003` Harden all 7 root `systemd` daemons (`system/files/units/`)
- [ ] `TSK-004` VoLTE/VoNR bidirectional call audio (`AoC ↔ S5300`) + working mute/speaker
- [ ] `TSK-005` `data` partition encryption (`LUKS2`/`fscrypt`) + persistent PIN retry limit
- [ ] `TSK-006` Decouple `azulejo-shell` crash recovery from `labwc`
- [ ] `TSK-009` Emergency calls (`112`/`911`) + LockScreen emergency dialer
- [ ] `TSK-012` Complete broker permissions (`Calls, Texts, Position, Alarms, Background`) + sandboxed `open_app()`
- [ ] `TSK-013` `SCM_RIGHTS` File/Photo Picker, Share Sheet, Clipboard, Audio Focus, MediaSession, and sandbox all 16 built-in apps
- [ ] `TSK-017` Privacy indicators (mic/cam/GPS) in `shell` StatusBar
- [ ] `TSK-018` Signed OTA + `boot-confirm` automatic rollback with `recovery/`
- [ ] `TSK-019` `cgroup v2` per-app isolation, App Freezer, Mobile OOM Killer, and lock guard on `azulejo-debug.socket`
- [ ] `TSK-020` Zero Omamobile references & Pixel 7 Pro hardcodes outside `device/`; remove legacy `plugin/`, `sdk/`, `preview/`
- [ ] `TSK-021` System Keystore + SQLite migration for high-volume stores
- [ ] `TSK-022` Mandatory Ed25519 signatures for OTA, recovery, and third-party packages

## Applications (18/18)
- [ ] `APP_01` `azulejo-shell` — modularize `lib.rs`, MediaSession, privacy indicators, decoupled restart
- [ ] `APP_02` `azulejo.phone` — call voice audio, working mute/speaker, emergency calls
- [ ] `APP_03` `azulejo.messages` — MMS, message search, Photo Picker attachments
- [ ] `APP_04` `azulejo.contacts` — Share Sheet vCard, optional CardDAV
- [ ] `APP_05` `azulejo.browser` — **sandboxed**, File Picker downloads, 10 languages
- [ ] `APP_06` `azulejo.camera` — real `libcamera`/V4L2 capture + video recording, 10 languages
- [ ] `APP_07` `azulejo.photos` — video playback, Photo Picker, Share Sheet
- [ ] `APP_08` `azulejo.files` — replace `df` with `statvfs`, system File Picker
- [ ] `APP_09` `azulejo.clock` — declare `"alarms"` in manifest, 10 languages
- [ ] `APP_10` `azulejo.calendar` — declare `"alarms"`/`"notifications"`, real reminders, 10 languages
- [ ] `APP_11` `azulejo.notes` — Share Sheet export
- [ ] `APP_12` `azulejo.calculator` — 10 languages
- [ ] `APP_13` `azulejo.weather` — Rust HTTP client, custom city delete, auto-refresh, geocoding, 10 languages
- [ ] `APP_14` `azulejo.music` — native audio engine (pause/seek/duration), ID3/FLAC tags, Audio Focus/MediaSession, 10 languages
- [ ] `APP_15` `azulejo.tasks` — local timezone `today_iso()`, reminders, search, 10 languages
- [ ] `APP_16` `azulejo.recorder` — real mic pause, `SIGTERM`/native capture, error reporting, 10 languages
- [ ] `APP_17` `azulejo.maps` — render OSM PNG tiles, async network, verify GNSS (`9419f8f`), 10 languages
- [ ] `APP_18` `recovery/` — hardware-validate GPT layout, integrate `recovery/vendor`, Ed25519 signing, encryption, 10 languages
