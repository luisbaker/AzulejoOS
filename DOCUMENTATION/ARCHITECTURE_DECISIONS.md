# Architecture Decisions & Strategic Recommendations (ADRs) — AzulejoOS

> **Scope:** Authoritative architectural decisions for **AzulejoOS**, an independent Linux mobile operating system built in **Rust + Slint + Wayland (`labwc`) + systemd**.  
> **Non-Negotiable Identity:** AzulejoOS is **NOT** Android, AOSP, an Android ROM, or an Android launcher. Do not introduce Android SDK, Kotlin, Jetpack Compose, AOSP frameworks, or Android repository layouts. External open-source Linux infrastructure (`systemd`, Mesa, NetworkManager, PipeWire, BlueZ, `labwc`) is permitted when properly licensed, maintained, and integrated into AzulejoOS's own build and release pipeline.

---

## ADR-001 — File-Based Encryption (`fscrypt` v2) Over Whole-Disk LUKS2
- **Status:** `RECOMMENDED` (Target: `TSK-005`)
- **Context:** The `data` partition is currently unencrypted `ext4` (`recovery/README.md`). Whole-disk LUKS2 blocks boot before `systemd` starts, preventing RTC alarms, incoming calls, and emergency dialer availability after an overnight reboot.
- **Decision:** Use **`fscrypt` v2** (ext4 native file-based encryption) for user data directories (`$HOME`, app data, SMS, contacts, photos, recordings), with key wrapping backed by the user PIN and hardware security chip (e.g., Titan M2 when available).
- **Consequences:** Device boots directly to LockScreen with alarms and emergency calls operational, while all personal data remains ciphertext until first unlock.

## ADR-002 — `cgroup v2` Per-App Isolation, App Freezer & Mobile OOM Killer
- **Status:** `RECOMMENDED` (Target: `TSK-019`)
- **Context:** All apps currently run inside the single `azulejo-session@.service` cgroup. Background apps drain battery and can trigger kernel OOM kills against `labwc` or `azulejo-shell`.
- **Decision:** Launch every app (built-in and third-party) inside its own `cgroup v2` scope, automatically freeze (`cgroup.freeze`) background apps lacking `background` permission after a grace window, and run a lightweight Rust OOM watcher that terminates background apps first while strictly protecting `labwc`, `azulejo-shell`, and active foreground/call processes.

## ADR-003 — Sandboxed First-Class WebApps (PWAs) with Live Tiles
- **Status:** `RECOMMENDED` (Target: Post-`TSK-002`)
- **Context:** As an independent non-Android mobile OS, everyday usability requires access to banking, transit, messaging, and media services that do not ship native Rust/Slint apps.
- **Decision:** Once `apps/browser` runs inside `crates/sandbox` (`TSK-002`), support pinning any HTTPS origin to the Home screen as an isolated WebApp with its own sandboxed profile/storage, monochrome Metro icon, Live Tile badge support, and chromeless window mode.

## ADR-004 — System Portals in `crates/system` Broker Before Third-Party SDK 1.0
- **Status:** `RECOMMENDED` (Target: `TSK-012`, `TSK-013`)
- **Context:** `crates/sandbox` already provides strong isolation (`bwrap` + Landlock + seccomp + `wp-security-context`), but built-in apps cannot move into it cleanly without safe inter-app portals.
- **Decision:** Implement three core broker portals before freezing SDK 1.0:
  1. **Scoped File & Photo Picker (`SCM_RIGHTS`)** — passes only user-selected file descriptors without granting global `files` permission.
  2. **System Share Sheet** — lets any app share files, photos, audio clips, or URLs to another app.
  3. **Sandboxed `open_app()` / URI Dispatch (`tel:`, `sms:`, `https:`, `mailto:`)** — mediated by `azulejo-shell`.

## ADR-005 — Multi-Device Modem Backend Abstraction in `crates/modem`
- **Status:** `RECOMMENDED`
- **Context:** `azulejo-modemd` implements a direct Rust Shannon S5300 SIT stack (`crates/modem/src/shannon/`), ideal for Pixel 7/8/9. Future multi-device ports will encounter Qualcomm QMI/MBIM or AT modems.
- **Decision:** Keep a strict internal boundary between radio transport/protocol backends (`shannon/`, future `qmi/` or `at/`) and the stable UNIX socket service (`service.rs`). No app or shell code may depend on Shannon-specific concepts.

## ADR-006 — Selective JSON → SQLite (`rusqlite` + FTS5) Migration
- **Status:** `RECOMMENDED` (Target: `TSK-021`)
- **Context:** Atomic JSON files work well for small stores (settings, tasks, weather, short notes), but rewriting full JSON files on every mutation scales poorly and increases flash wear on high-volume datasets.
- **Decision:** Migrate the four high-volume stores — **Messages (SMS/MMS)**, **Contacts**, **Call History**, and **Music Library** — to SQLite with FTS5 full-text indexing; keep atomic JSON for lightweight config/state stores.

## ADR-007 — Clean Rust/Slint CI with Mandatory 10-Language & Security Gates
- **Status:** `RECOMMENDED` (Target: `TSK-014`, `TSK-020`)
- **Context:** `.github/workflows/test.yml` still installs `PySide6-Essentials` for legacy `preview/preview.py`, while 10 newer apps are missing 8 of the 10 mandatory languages and no automated vulnerability scan runs.
- **Decision:** Remove legacy `plugin/`, `sdk/`, `preview/` and PySide6 CI steps once confirmed obsolete, and enforce two mandatory CI gates:
  1. **Workspace 10-language coverage gate** across `crates/azulejo`, `shell`, all 16 `apps/*`, and `recovery/`.
  2. **`cargo audit` / `cargo deny`** security advisory and license compliance check.

## ADR-008 — Definition of Done: PC-Tested vs. Hardware-Verified
- **Status:** `ADOPTED`
- **Context:** Compiling or passing desktop/headless simulation does not prove real mobile hardware readiness (VoLTE audio, `libcamera`, `s2idle` suspend, GNSS, recovery GPT layout).
- **Decision:** Every hardware-facing feature in `PROJECT_STATUS.md` and `TASKS/BACKLOG.md` must explicitly record both **PC/CI verification** and **physical target device verification (Pixel 7 Pro)** before being marked production-ready.

## ADR-009 — Multi-Device Architecture as a First-Class Mandate
- **Status:** `ADOPTED` (Full spec: [MULTI_DEVICE_ARCHITECTURE.md](MULTI_DEVICE_ARCHITECTURE.md))
- **Context:** Pixel 7 Pro (`cheetah`) is the initial reference hardware, not the architectural target.
- **Decision:** Enforce strict separation between generic OS code, stable hardware abstractions (10 domains), device profiles (`device/<codename>/`), and target-selectable builds (`--device <codename>`), tracked via an explicit 4-level Hardware Compatibility Matrix (`experimental | partial | supported | fully validated`).
