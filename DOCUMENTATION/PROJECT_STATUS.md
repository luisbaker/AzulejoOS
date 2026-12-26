# AzulejoOS — Project Status Dashboard

The tables below record the initial audit. For the later source baseline, verified paths and remaining architecture gaps, see the [AOSP architecture comparison](AOSP_ARCHITECTURE_COMPARISON.md#what-the-evidence-covers) and [work status board](AI/AGENT_STATUS.md).

> **Audited Snapshot:** `d99d782` (worktree `azulejo-audit`, branch `audit-docs`)  
> **Upstream `origin/main` Head:** `e27aae1` (+3 commits since `d99d782`: `9419f8f` Position/Maps, `37bd956` modem simulator, `e27aae1` web engine library path)  
> **Audit Date:** 2026-12-26  
> **Production Readiness:** **NOT PRODUCTION READY** (Pre-Alpha / Developer Prototype — critical blockers remain in voice audio, emergency calls, disk encryption, browser sandboxing, and daemon hardening).

---

## 1. Real Repository Inventory

| Category | Count | Audited | Unaudited | Notes |
|---|---:|---:|---:|---|
| **Core Shell (`shell/`)** | 1 | 1 | 0 | `azulejo-shell` (Home, App List, LockScreen, Settings, Notification Shade, SIM PIN) |
| **Built-in Apps (`apps/`)** | 16 | 16 | 0 | `browser, calculator, calendar, camera, clock, contacts, files, maps, messages, music, notes, phone, photos, recorder, tasks, weather` |
| **Recovery System (`recovery/`)** | 1 | 1 | 0 | `recovery/{app,image,net,vendor,wifi}` |
| **Workspace Crates (`crates/`)** | 17 | 17 | 0 | `alarms, audio, azulejo, bluetooth, build, chrome, cli, keyboard, modem, notifications, power, sandbox, sensors, splash, system, updater, web` |
| **Systemd Units (`system/files/units/`)** | 14 | 14 | 0 | 7 root daemons, 1 debug socket+template, 1 session unit, 4 boot/provision units |
| **CI Workflows (`.github/workflows/`)** | 7 | 7 | 0 | `driver.yml, kernel.yml, recovery.yml, release.yml, site.yml, system.yml, test.yml` |

---

## 2. Audit Findings Summary (Evidence-Based)

| Severity | Confirmed Defects (`DEFECTS_AND_FINDINGS.md`) | Security Findings (`SECURITY_AUDIT.md`) |
|---|---:|---:|
| **CRITICAL (P0)** | 7 (`FND-001`..`FND-007`) | 5 (`SEC-001`..`SEC-005`) |
| **HIGH (P1)** | 7 (`FND-008`..`FND-014`) | 3 (`SEC-006`..`SEC-008`) |
| **MEDIUM (P2)** | 6 (`FND-015`..`FND-020`) | 2 (`SEC-009`..`SEC-010`) |
| **LOW (P3)** | Tracked in `TECHNICAL_DEBT.md` | Tracked in `SECURITY_REMEDIATION_PLAN.md` |

---

## 3. Subsystem Operational Status

| Subsystem | Status | Evidence / Key Blocker |
|---|---|---|
| **Wayland Shell & UI (`shell/`)** | `IMPLEMENTED BUT PARTIAL` | Boots and runs on Pixel 7 Pro; `shell` crash kills `labwc`; `lib.rs` monolithic; lacks MediaSession & privacy indicators. |
| **Modem Data & SMS (`crates/modem`)** | `IMPLEMENTED BUT PARTIAL` | 5G NSA data & SMS over IMS verified; voice audio returns `Err("Calls have no sound yet")`; emergency calls refused (`"emergency_calls": false`). |
| **Audio (`crates/audio`, `music`, `recorder`)** | `IMPLEMENTED BUT DEFECTIVE` | System volume works; call voice path unwired; `music` kills `pw-play` on pause & hardcodes 180s; `recorder` pause does not pause `pw-record` (privacy defect). |
| **Sandbox (`crates/sandbox`)** | `IMPLEMENTED BUT PARTIAL` | Strong primitives (`bwrap`, `Landlock`, `seccomp`, `wp-security-context`) exist, but **only applied to third-party apps** — `apps/browser` and all 16 built-in apps run unsandboxed. |
| **Permission Broker (`crates/system`)** | `IMPLEMENTED BUT PARTIAL` | Serves 6/13 permissions (`contacts`, `calendar`, `notify`, `tile`, `home`, `search`). 5 permissions unserved (`Calls`, `Texts`, `Position`, `Alarms`, `Background`). `open_app()` returns `false` in sandbox. |
| **Storage & Encryption** | `MISSING` | `data` partition is unencrypted `ext4` (`recovery/README.md`). No `fscrypt`/LUKS2, no hardware-backed keystore, no persistent PIN retry counter. |
| **Camera (`apps/camera`)** | `IMPLEMENTED BUT PARTIAL` | Manual Lumia-style UI exists; real Pixel 7 Pro `libcamera`/ISP capture pipeline not yet verified on hardware. |
| **Maps (`apps/maps`)** | `IMPLEMENTED BUT DEFECTIVE` | Mercator math & tile download exist, but canvas draws only geometric grid + markers (no PNG tile rendering); network calls block UI thread. *(Note: `9419f8f` on `origin/main` added Position integration — requires re-verification on `main`.)* |
| **Internationalization (10 languages)** | `IMPLEMENTED BUT DEFECTIVE` | `shell` + 6 older apps have all 10 languages; **10 newer apps** (`browser, camera, clock, calendar, calculator, weather, music, tasks, recorder, maps`) only have `lang/pt.po`; `recovery/` is English-only. |
| **Recovery & OTA (`recovery/`, `crates/updater`)** | `IMPLEMENTED BUT PARTIAL` | USB install & radio backup verified on Pixel 7 Pro; new single-system GPT layout only tested on PC (`UNVERIFIED` on phone); no Ed25519 signature verification; no `boot-confirm` rollback. |
| **Multi-Device Independence** | `IMPLEMENTED BUT PARTIAL` | `azulejo-firmware.service` hardcodes `gs201-cheetah.bin`; `firstboot`/`modem` still reference `/etc/omamobile/*`; `recovery/` still requires external `boot`/`vendor_boot` images. |

---

## 4. Test & Build Status

- **Static Code Audit:** Completed across all 18 applications, 17 crates, 14 systemd units, and 7 workflows.
- **Test Execution in This Audit Phase:** Per Section 2.3 (read-only initial audit), no application code was modified and local `cargo test` was **NOT EXECUTED** in this audit pass (`UNVERIFIED` runtime pass in this session; CI workflows exist in `.github/workflows/test.yml` and `system.yml`).
- **CI Note:** `.github/workflows/test.yml` still installs `PySide6-Essentials` and runs legacy `preview/preview.py --test out` alongside `tests/test_shell.sh`.

---

## 5. Task Backlog Summary (`TASKS/BACKLOG.md`)

- **Total Registered Tasks:** 22 (`TSK-001`..`TSK-022`)
- **P0 — Critical:** 6 (`TSK-001`..`TSK-006`)
- **P1 — High:** 7 (`TSK-007`..`TSK-013`)
- **P2 — Medium:** 6 (`TSK-014`..`TSK-019`)
- **P3 — Low:** 3 (`TSK-020`..`TSK-022`)
- **Status:** All 22 tasks are `IDENTIFIED` / `READY` (code execution deferred until audit review & branch coordination with active `main` work).

---

## 6. Next Recommended Actions (Strict Priority Order)

1. **`TSK-001` (P0):** Capture failures now produce an error. Real microphone pause and graceful WAV finalization remain open.
2. **`TSK-002` (P0):** Sandbox `apps/browser` using `crates/sandbox` (`bwrap` + `Landlock` + `seccomp`).
3. **`TSK-003` (P0):** Harden all 7 root `systemd` daemons in `system/files/units/` (`NoNewPrivileges`, `ProtectSystem=strict`, dedicated users, `CapabilityBoundingSet`, `MemoryMax`).
4. **`TSK-004` (P0):** Wire VoLTE call audio path (`AoC ↔ S5300`) between `crates/modem` and `crates/audio`, enabling `mute`/`speaker` in `apps/phone`.
5. **`TSK-005` (P0):** Implement `data` partition encryption (LUKS2 / `fscrypt`) and hardware-backed PIN retry persistence.
