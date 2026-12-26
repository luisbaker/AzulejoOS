# AzulejoOS — Development Roadmap (Phases 1–8)

> **Baseline:** `d99d782` (with `origin/main` at `e27aae1`).  
> **Note:** Phases are ordered by risk and technical dependencies. Do not execute risky or irreversible operations without owner approval.

```mermaid
flowchart TD
    P1["PHASE 1: Complete Audit & Shared Context<br/>(DONE on audit-docs)"]
    P2["PHASE 2: Critical Defects & Security Stoppers<br/>(VoLTE Audio, Browser Sandbox, Recorder Pause, Daemon Hardening, Shell Crash)"]
    P3["PHASE 3: Complete Existing Partial Features<br/>(Maps Tiles, Music Engine, 10 Languages, Manifests, Rust HTTP, Recovery GPT Test)"]
    P4["PHASE 4: Missing Essential Mobile Capabilities<br/>(112/911 Emergency, LUKS2/fscrypt, Camera libcamera, GNSS, MMS, Privacy Dots)"]
    P5["PHASE 5: Cross-App Integrations & Portals<br/>(Full Broker, open_app, SCM_RIGHTS Picker, Share Sheet, Audio Focus, OTA Rollback)"]
    P6["PHASE 6: Security, Performance & Multi-Device<br/>(cgroup v2 Freezer/OOM, Debug Lock Guard, Zero Omamobile, Keystore, SQLite)"]
    P7["PHASE 7: Comprehensive Testing & Validation<br/>(CI Gates, Sandbox E2E, 72h Hardware Field Tests)"]
    P8["PHASE 8: Production Readiness (v1.0)<br/>(Ed25519 Signing, Self-Provisioning Recovery, SDK 1.0 Docs, Release)"]

    P1 --> P2 --> P3 --> P5 --> P6 --> P7 --> P8
    P2 --> P4 --> P5
```

---

## PHASE 1 — Complete Audit & Documentation *(COMPLETED on `audit-docs`)*
- Full inventory of 18 applications, 17 crates, 14 systemd units, 7 workflows.
- Android/iOS comparative audit, security audit, technical debt, code/feature maps, and task backlog.

## PHASE 2 — Critical Defects (P0)
- `TSK-001`: Fix `apps/recorder` pause privacy bug (`pause_recording()` must halt capture) + `SIGTERM` WAV finalization + real error reporting.
- `TSK-002`: Sandbox `apps/browser` via `crates/sandbox` (`bwrap` + `Landlock` + `seccomp`).
- `TSK-003`: Harden all 7 root `systemd` daemons (`system/files/units/`).
- `TSK-004`: Wire VoLTE voice audio (`AoC ↔ S5300`) in `crates/modem` + `crates/audio` + `apps/phone`.
- `TSK-006`: Decouple `azulejo-shell` restart lifecycle from `labwc` compositor.

## PHASE 3 — Existing Incomplete Functionality (P1)
- `TSK-007`: Render real OpenStreetMap PNG tiles in `apps/maps` + async Nominatim/OSRM threads.
- `TSK-008`: Replace `pw-play` shell-out in `apps/music` with native audio playback (real pause, seek, exact duration, ID3/FLAC/Vorbis tags).
- `TSK-014`: Complete all 10 mandatory languages across the 10 incomplete apps and `recovery/`.
- `TSK-015`: Fix `apps/tasks` UTC `today_iso()`, `apps/weather` custom city deletion/auto-refresh, `apps/clock` & `apps/calendar` manifests, and replace `curl`/`df` with Rust crates/`statvfs`.
- `TSK-016`: Hardware-validate `recovery/` single-system GPT layout and Wi-Fi installer on Pixel 7 Pro.

## PHASE 4 — Missing Essential Mobile Capabilities (P0/P1)
- `TSK-005`: File-based encryption (**`fscrypt` v2** preferred over whole-disk LUKS2 so alarms/calls work before first unlock — see `ADR-001`) + persistent PIN retry counter.
- `TSK-009`: Emergency calls (`112` / `911`) from LockScreen + CS fallback + AML.
- `TSK-010`: Real `libcamera`/V4L2 capture & video recording in `apps/camera` + video playback in `apps/photos`.
- `TSK-011`: Verify/complete GNSS location (`9419f8f` on `main`) + MMS support in `apps/messages`.
- `TSK-017`: StatusBar privacy indicators (microphone, camera, location).
- **WebApps (PWAs) with Live Tiles (`ADR-003`):** Pin HTTPS sites as isolated sandboxed apps on the Home screen after `TSK-002`.

## PHASE 5 — Cross-Application Integrations (P1)
- `TSK-012`: Serve remaining 5 permissions in `crates/system/src/broker.rs` + decouple direct `calendar/events.json` read + enable sandboxed `open_app()`.
- `TSK-013`: Implement `SCM_RIGHTS` File/Photo Picker, Share Sheet, Clipboard API, Audio Focus + MediaSession LockScreen controls, and sandbox all remaining 15 built-in apps.
- `TSK-018`: Wire `azulejo-updated` ↔ `recovery/` boot confirmation & automatic rollback.

## PHASE 6 — Security, Performance & Multi-Device Independence (P2)
- `TSK-019`: `cgroup v2` per-app scopes + App Freezer + Mobile OOM Killer + lock-state guard on `azulejo-debug.socket`.
- `TSK-020`: Eliminate all remaining `/etc/omamobile/*` and Pixel 7 Pro hardcodes (`azulejo-firmware.service`, `base/`, integrate `recovery/vendor`), modularize `shell/src/lib.rs`, remove legacy `plugin/`/`sdk/`/`preview/`.
- `TSK-021`: System Keystore (`azulejo-keystored`) + selective JSON → SQLite migration for SMS/Contacts/Calls/Music.

## PHASE 7 — Testing & CI Gates
- Enforce `cargo test`, 10-language coverage, `cargo audit`, and sandbox escape tests in GitHub Actions.
- Run 72-hour real-hardware field validation (calls, 5G, SMS/MMS, Wi-Fi, BT, camera, GNSS, s2idle suspend, OTA rollback).

## PHASE 8 — Production Readiness (v1.0)
- `TSK-022`: Mandatory Ed25519 signing for OTA images, recovery, and third-party packages; autonomous firmware extraction in `recovery/`; SDK 1.0 release & docs.
