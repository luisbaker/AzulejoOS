# Defects and Audit Findings Registry — AzulejoOS

> **Audited Commit:** `d99d782`. Every finding below is classified strictly as `CONFIRMED DEFECT`, `CONFIRMED FACT`, `POTENTIAL ISSUE`, or `UNVERIFIED` with exact repository evidence.

---

## Critical Findings (P0)

### `FND-001` — VoLTE Calls Have No Audio Path (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected:** `crates/modem`, `crates/audio`, `apps/phone`
- **Evidence:** `crates/modem/src/service.rs:282,367` explicitly returns `Err("Calls have no sound yet")` on `"audio"` action.
- **Expected vs. Actual:** Expected bidirectional voice over earpiece/speaker/BT with working mute; actual call is silent and Phone UI mute/loud buttons fail.
- **Remediation:** Wire AoC ↔ S5300 PCM audio path through `azulejo-audiod` and implement `audio` routing in `azulejo-modemd`.
- **Validation:** Live call >2 min with verified audio both ways and working mute/speaker toggles.

### `FND-002` — Emergency Calls Refused (`CONFIRMED FACT` / `CRITICAL`)
- **Affected:** `crates/modem`, `apps/phone`, `shell`
- **Evidence:** `crates/modem/src/service.rs` exposes `"emergency_calls": false` and refuses `112`/`911`.
- **Impact:** Device cannot be safely used as a primary phone.
- **Remediation:** Implement IMS emergency registration/dialing, CS fallback, LockScreen emergency button, and AML location.

### `FND-003` — `apps/browser` and All 16 Built-in Apps Run Unsandboxed (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected:** `crates/sandbox`, `shell`, `apps/browser`, `apps/*`
- **Evidence:** `crates/sandbox` is only invoked for third-party packages (`packages::outside`); built-in apps execute directly as owner user with access to `azulejo-system/owner`.
- **Impact:** Any web engine vulnerability in `apps/browser` compromises all user data and owner sockets.
- **Remediation:** Launch `apps/browser` (immediate) and all 16 built-in apps inside `crates/sandbox`.

### `FND-004` — `apps/recorder` Pause Does Not Pause Microphone Capture (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected:** `apps/recorder`
- **Evidence:** `apps/recorder/src/model.rs:254-269`: `pause_recording()` only sets `self.state = CaptureState::Paused`; the spawned `pw-record`/`arecord` child process continues capturing microphone audio uninterrupted.
- **Impact:** Severe privacy violation — user believes recording is paused while audio is still captured.
- **Remediation:** Halt/pause actual capture stream on pause (or switch to native PipeWire capture).

### `FND-005` — `apps/music` Destructive Pause & Hardcoded 180s Duration (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected:** `apps/music`
- **Evidence:** `apps/music/src/library.rs`: `DEFAULT_DURATION_SECS = 180` for all non-WAV formats; `toggle_play()` calls `self.audio.stop()` (`child.kill()`) on pause and `self.audio.start()` on resume, restarting playback from `0:00` while UI timer resumes from `elapsed_secs`.
- **Impact:** Playback cannot be paused/resumed accurately; tracks >3 min are truncated at 3:00.
- **Remediation:** Replace `pw-play`/`ffplay`/`aplay` shell-out with an embedded audio playback engine (`symphonia` + PipeWire/`cpal`) and tag reader (`lofty`).

### `FND-006` — `apps/maps` Canvas Does Not Render OSM Map Tiles (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected:** `apps/maps`
- **Evidence:** `apps/maps/src/lib.rs` (`sync_ui`) only passes `grid_offset_x/y` and `markers` to Slint; downloaded PNG tiles in `tiles/{z}/{x}/{y}.png` are never loaded or drawn.
- **Impact:** Users see an abstract grid with pins instead of an actual map.
- **Remediation:** Compose and render cached/fetched PNG tiles in the Slint canvas.

### `FND-007` — `azulejo-shell` Crash Kills Wayland Compositor `labwc` (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected:** `system/files/units/azulejo-session@.service`, `shell/`
- **Evidence:** Session couples `labwc` lifetime to `azulejo-shell`.
- **Impact:** Any panic in the shell terminates all running user applications.
- **Remediation:** Supervise `azulejo-shell` independently with automatic restart under a persistent `labwc` session.

---

## High Findings (P1)

- **`FND-008` (`UNVERIFIED` / `HIGH`) — `apps/camera` Real Hardware Capture:** UI exists, but Pixel 7 Pro `libcamera`/ISP capture pipeline is not verified on hardware.
- **`FND-009` (`CONFIRMED DEFECT` / `HIGH`) — `apps/recorder` `SIGKILL` Stop & Silent WAV Fallback:** `model.rs:58-63,290-303` kills `pw-record` with `SIGKILL` (risking corrupt WAV headers) and silently writes a blank WAV if capture fails.
- **`FND-010` (`CONFIRMED DEFECT` / `HIGH`) — `apps/maps` Synchronous `curl` on UI Thread & Local-Only Route Resolution:** `lib.rs:283,380` blocks Slint UI up to 5s; `model.rs:640` (`resolve_place`) never queries Nominatim for routes.
- **`FND-011` (`CONFIRMED DEFECT` / `HIGH`) — `azulejo::open_app()` Returns `false` in Sandbox:** Blocks inter-app navigation for third-party apps (`crates/azulejo/src/lib.rs`).
- **`FND-012` (`CONFIRMED FACT` / `HIGH`) — 5 Declared Permissions Unserved in Broker:** `Permission::served()` returns `false` for `Calls`, `Texts`, `Position`, `Alarms`, `Background` (`crates/azulejo/src/permissions.rs`).
- **`FND-013` (`CONFIRMED DEFECT` / `HIGH`) — Missing Manifest Permissions in `clock` & `calendar`:** `apps/clock/azulejo.json` omits `"alarms"`; `apps/calendar/azulejo.json` omits `"alarms"` and `"notifications"`.
- **`FND-014` (`CONFIRMED DEFECT` / `HIGH`) — `apps/tasks` `today_iso()` Uses UTC Instead of Local Time:** `apps/tasks/src/model.rs:59` marks tasks overdue/today at UTC midnight rather than user local time.

---

## Medium Findings (P2)

- **`FND-015` (`CONFIRMED DEFECT` / `MEDIUM`) — Incomplete 10-Language Localization:** 10 apps (`browser, camera, clock, calendar, calculator, weather, music, tasks, recorder, maps`) only have `lang/pt.po` (missing `ar, bn, es, fr, hi, id, ru, zh` + `azulejo.json` `names`); `recovery/` is English-only. Violates `AGENTS.md` Rule #2.
- **`FND-016` (`CONFIRMED DEFECT` / `MEDIUM`) — `apps/weather` Missing Custom City Deletion & Auto-Refresh:** Custom cities cannot be removed; switching cities shows stale previous-city cache until manual refresh (`apps/weather/src/lib.rs:195-210`).
- **`FND-017` (`CONFIRMED FACT` / `MEDIUM`) — `apps/files` Shells Out to `df`:** External CLI dependency breaks strict sandboxing; should use `statvfs`.
- **`FND-018` (`CONFIRMED DEFECT` / `MEDIUM`) — Multi-Device & Omamobile Leaks:** `azulejo-firmware.service` hardcodes `brcmfmac4389c1-pcie.google,gs201-cheetah.bin`; `azulejo-firstboot.service` and `azulejo-modem.service` reference `/etc/omamobile/*`.
- **`FND-019` (`UNVERIFIED` / `MEDIUM`) — `recovery/` Single-System GPT Layout Untested on Real Hardware:** Explicitly noted in `recovery/README.md` as PC-tested only.
- **`FND-020` (`CONFIRMED FACT` / `MEDIUM`) — External `curl` Dependency in `apps/weather` & `apps/maps`:** Breaks strict sandboxes without `curl` in `PATH`.
