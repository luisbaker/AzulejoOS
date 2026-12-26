# Central Engineering Task Backlog — AzulejoOS

> **Status Legend:** `IDENTIFIED` | `NEEDS INVESTIGATION` | `PLANNED` | `READY` | `IN PROGRESS` | `IN REVIEW` | `IN TESTING` | `BLOCKED` | `COMPLETED`  
> **Priority Legend:** `P0` (Critical) | `P1` (High) | `P2` (Medium) | `P3` (Low)
>
> **Multi-Device Gate (Mandatory for Every Task):** Before merging any branch, confirm it introduces **zero** device-specific hardcodes (board codenames, fixed sysfs paths, vendor package names, or single-modem assumptions). Device-specific logic MUST live under `device/<codename>/` or behind a hardware trait.

The [system architecture comparison](../AOSP_ARCHITECTURE_COMPARISON.md) breaks device integration, service IPC, multi-SIM, NFC and updates into increments with separate CI and device acceptance tests.

---

## Milestone 1 (M1) — Daily Driver Core (Hardware, Telephony, Battery & Security)

*Goal: Safe, reliable, all-day usable phone on reference hardware with voice calls, 5G, low standby drain, and core security boundaries.*

| Task ID | Priority | Status | App / Module | Title | Dependencies | Acceptance Criteria |
|---|---|---|---|---|---|---|
| `TSK-001` | **P0** | `IN TESTING` | `apps/recorder` | Fix microphone privacy bug on pause, replace `SIGKILL` with `SIGTERM`/native capture, remove silent WAV fallback | None | Pausing stops/pauses real mic capture; capture failures display error toast; unit & UI tests pass. |
| `TSK-002` | **P0** | `IN TESTING` | `crates/sandbox`, `shell`, `apps/browser` | Launch `apps/browser` inside `crates/sandbox` (`bwrap` + Landlock + seccomp) | None | Browser cannot read `~/` or connect to `azulejo-system/owner`; web browsing works normally. |
| `TSK-003` | **P0** | `IN TESTING` | `system/files/units/` | Harden all 7 root `systemd` daemons (`NoNewPrivileges`, `ProtectSystem=strict`, `CapabilityBoundingSet`, `MemoryMax`, syscall filters) | None | `systemd-analyze security` < 3.0 across all `azulejo-*` daemons; boot & IPC pass without regression. |
| `TSK-004` | **P0** | `BLOCKED` (ALSA/AoC HW) | `crates/modem`, `crates/audio`, `apps/phone` | Wire bidirectional VoLTE call audio (`AoC ↔ S5300`) and enable mute/speaker controls | Kernel AoC audio routing | Live call >2 min with clear audio both ways; `Err("Calls have no sound yet")` removed. |
| `TSK-005` | **P0** | `PLANNED` | `recovery/`, `system/`, `shell` | Implement `data` partition encryption (`LUKS2`/`fscrypt` v2) + persistent PIN retry limit | `TSK-016` | Unauthenticated offline disk inspection reveals no plaintext user data; reboot preserves PIN backoff. |
| `TSK-006` | **P0** | `IN TESTING` | `system/files/units/azulejo-session@.service` | Decouple `azulejo-shell` restart lifecycle from `labwc` compositor | None | Killing `azulejo-shell` restarts shell automatically without closing `labwc` or open apps. |
| `TSK-009` | **P1** | `BLOCKED` (`TSK-004`) | `crates/modem`, `apps/phone`, `shell` | Implement emergency calls (`112`/`911`) from LockScreen + CS fallback + AML | `TSK-004` | Emergency dialer accessible on LockScreen; IMS/CS emergency call flow verified in simulator/network. |
| `TSK-010` | **P1** | `BLOCKED` (ISP/libcamera) | `apps/camera`, `apps/photos` | Complete `libcamera`/V4L2 capture & video recording in `apps/camera` + video playback in `apps/photos` | Kernel camera drivers | Real JPEG/RAW photos & videos captured on hardware and played in Photos. |
| `TSK-026` | **P1** | `IN TESTING` | `shell`, `crates/sensors`, `crates/power` | Fix brightness slider lag/snap-back & implement smooth perceptual backlight dimming (decouple writes from `system.rs`, `Slide` drag-lock & gesture isolation, gamma 2.2 curve + ~0.5% OLED floor, smooth fade in `azulejo-power`) | None | Dragging brightness tracks finger smoothly without snapping back or closing panel; low-end dimming is perceptually gradual; screen fades smoothly on dim/off/wake. |
| `TSK-031` | **P0** | `IN TESTING` | `crates/{updater,alarms,sensors,audio,azulejo}`, `apps/clock` | Eliminate 80+ Hz idle daemon wakeup storm (`updated` 25 ms sleep, `alarms`/`sensors` 100 ms signal threads, `audiod`/`Phone` polling, idle 20 Hz `apps/clock` timer) | None | Idle CPU wakeups drop from ~80–85 Hz to <1 Hz with zero active apps; all daemon unit & IPC tests pass. |
| `TSK-032` | **P0** | `READY` | `shell/src/`, `crates/bluetooth/` | Eliminate 100–144+ idle subprocess spawns/min (`nmcli`/`timedatectl`/`df` every 5 s in `shell/src/system.rs`, `2+N` `bluetoothctl` spawns in `azulejo-btd`, and 2 s UI-thread `shown()` rescans) | None | Zero background `nmcli`/`bluetoothctl`/`df` spawns when idle or screen off; Settings/Quick Panel remain responsive. |
| `TSK-033` | **P1** | `IN TESTING` | `crates/web/`, `apps/browser/` | Optimize browser CPU/RAM/GPU pipeline (disable nested WebKit `bwrap` under `AZULEJO_SANDBOX=1`, pause rendering when hidden/screen-off, fast `to_rgba` & reduced frame copy overhead; follow up with zero-copy DMA-BUF) | `TSK-002` | Browser stops burning CPU in background/screen-off, runs cleanly inside `azulejo-sandbox`, and reduces frame copy overhead. |
| `TSK-034` | **P1** | `READY` | `system/`, `Cargo.toml`, `shell/src/behind.rs`, `crates/{azulejo,chrome,keyboard}` | System RAM & storage hardening: enable `zram` (`zstd`), add `OOMScoreAdjust=-500` on session/modem, cap `journald` (`SystemMaxUse=64M`), clear `Device.shots` (~93 MB) on picker close, lower decode `max_alloc` to 128 MB, `codegen-units=1` + `panic="abort"`, `mmap` `wl_shm` in `chrome`/`keyboard` | None | `zram` active on boot, `journald` capped, wallpaper picker reclaims thumbnail RAM, and `chrome`/`keyboard` avoid per-frame pixel copies. |
| `TSK-035` | **P1** | `IN TESTING` | `crates/modem/src/shannon/` | Enable 5G Standalone (SA) & remove carrier PLMN whitelists for SA and CA/EN-DC combos in memory without modifying factory NV | None | 5G SA registers cleanly when network supports it; zero vendor blobs committed; modem unit tests pass. |

---

## Milestone 2 (M2) — UX Craft, Core Apps & Cross-App Platform

*Goal: Cohesive visual polish, tactile responsiveness, complete built-in apps, full 10-language localization, and sandboxed cross-app workflows.*

| Task ID | Priority | Status | App / Module | Title | Dependencies | Acceptance Criteria |
|---|---|---|---|---|---|---|
| `TSK-007` | **P1** | `IN TESTING` | `apps/maps` | Render OSM PNG tiles in Slint canvas + move Nominatim/OSRM to async threads + enable Nominatim in route resolution | None | Real OSM map tiles visible at zoom 2–18 (online & offline); UI never blocks during search/routing. |
| `TSK-008` | **P1** | `READY` | `apps/music` | Replace `pw-play`/`ffplay` shell-out with native audio engine (real pause, seek, exact duration, ID3/Vorbis/FLAC tags, cover art) | None | Pause/resume continues at exact timestamp; MP3/FLAC/OGG/Opus report real durations and tags. |
| `TSK-011` | **P1** | `NEEDS INVESTIGATION` | `apps/maps`, `apps/messages`, `crates/modem` | Verify GNSS fix flow in Maps; implement MMS support & message search in `apps/messages` | None | GNSS fix verified with consent; MMS photo send/receive and message search pass tests. |
| `TSK-012` | **P1** | `PLANNED` | `crates/system`, `crates/azulejo` | Serve remaining 5 broker permissions (`Calls, Texts, Position, Alarms, Background`), decouple `calendar/events.json`, enable sandboxed `open_app()` | None | `Permission::served()` returns `true` for all permissions; sandboxed apps can launch URIs via shell. |
| `TSK-013` | **P1** | `PLANNED` | `crates/system`, `crates/sandbox`, `crates/audio`, `shell`, `apps/*` | Implement `SCM_RIGHTS` File/Photo Picker, Share Sheet, Clipboard, Audio Focus + MediaSession LockScreen controls, and sandbox all 16 built-in apps | `TSK-002`, `TSK-008`, `TSK-012` | All 16 built-in apps run sandboxed; music pauses on call & shows LockScreen controls; file sharing works via `SCM_RIGHTS`. |
| `TSK-014` | **P2** | `IN PROGRESS` | `apps/*/lang/`, `recovery/` | Complete 10-language `.po` catalogs & `azulejo.json` `names` for remaining 8 apps (`browser, camera, clock, calendar, maps, music, recorder, tasks`) + localize `recovery/` *(Calculator & Weather done)* | None | `cargo test -p azulejo --test languages` and workspace i18n check pass for all 10 languages across all 18 apps. |
| `TSK-015` | **P2** | `IN PROGRESS` | `apps/{weather,clock,calendar,files,maps}` | Add `weather` auto-refresh, add `alarms`/`notifications` to `clock`/`calendar` manifests, replace `curl`/`df` with Rust HTTP & `statvfs` *(Tasks local date & Weather custom-city delete done)* | None | Zero `curl`/`df` invocations in `apps/`; all targeted unit tests pass. |
| `TSK-017` | **P2** | `PLANNED` | `shell`, `crates/audio`, `crates/system` | Add StatusBar privacy indicators (microphone, camera, location active dots) and active-call/recording accent bar | `TSK-012` | StatusBar displays active dot whenever mic, camera, or GNSS is open. |
| `TSK-023` | **P1** | `PLANNED` | `shell`, `crates/modem` | Complete Cellular & Connectivity Settings: manual PLMN network search, 5G/4G/3G mode selector, APN editor, SIM PIN change, Wi-Fi Hotspot / USB Tethering, VPN & Private DNS | `TSK-004` | Manual operator scan, APN edit, RAT switch, and Hotspot verified on hardware (`SETTINGS_SPEC.md`). |
| `TSK-024` | **P1** | `PLANNED` | `shell`, `crates/system`, `crates/power` | Complete App Manager (storage/cache/uninstall/defaults), Do Not Disturb schedule, Developer Options toggle, Flashlight & Screenshot | `TSK-013` | All everyday Settings & Quick Panel utilities pass UI and hardware tests (`SETTINGS_SPEC.md`). |
| `TSK-027` | **P1** | `READY` | `apps/*/icon.svg`, `shell/ui/icons/`, `crates/azulejo/ui/icons/`, `crates/chrome` | Unify app & system iconography (convert `apps/contacts/icon.svg` to filled 24×24, harmonize stroke weight across Settings/Quick Settings, balance `start.svg`, add 6 missing icons: `torch`, `location`, `rotate-lock`, `hotspot`, `quiet-hours`, `permissions`, align `crates/chrome` status icons) | None | All 16 app icons share consistent filled 24×24 safe-area styling; zero reused/mismatched icons; nav bar optical weight is balanced. |
| `TSK-028` | **P1** | `READY` | `shell`, `crates/azulejo`, `crates/keyboard`, `crates/sensors` | Wire tactile haptics via `azulejo-sensord` (`tap` on keyboard/PIN keys, long-press, toggles, nav buttons; `notify`/`ring`/`alarm` on system events) | None | Key presses, long-presses, toggles, and notifications trigger configured `azulejo-sensord` haptic patterns without blocking UI. |
| `TSK-029` | **P2** | `READY` | `shell/ui/`, `crates/azulejo/ui/` | Eliminate 0 ms shell transition snaps, enlarge undersized touch targets (<44 px), unify press-scale feedback, and propagate hold-Back/hold-Start into SDK `NavButton` | None | Settings subpages, overlays, panel expand/collapse, and card swipe-cancel animate smoothly (respecting `reduced-motion`); Reach & Switcher work inside SDK apps; all targets >= 44 px. |
| `TSK-030` | **P1** | `PLANNED` | `shell/ui/{panel,lock,settings}.slint`, `shell/src/`, `crates/bluetooth` | Add expandable notifications with inline quick reply & action buttons, Lock PIN change in Settings, Bluetooth passkey pairing dialog, and live Task Switcher thumbnails | `TSK-013` | Inline replies, Lock PIN changes, BT passkey pairing, and live switcher previews pass UI and integration tests. |

---

## Milestone 3 (M3) — True Multi-Device Architecture & Hardware Parity

*Goal: Zero single-device hardcodes; build, recovery, and daemons driven by `device/<codename>/profile.json`; full daily hardware feature set across multiple phones.*

| Task ID | Priority | Status | App / Module | Title | Dependencies | Acceptance Criteria |
|---|---|---|---|---|---|---|
| `TSK-016` | **P2** | `NEEDS INVESTIGATION` | `recovery/` | Validate single-system GPT layout (`system` + `data`) and Wi-Fi installer on physical hardware | Hardware test window | Clean USB & Wi-Fi install succeeds preserving `data` across upgrade. |
| `TSK-019` | **P2** | `PLANNED` | `crates/system`, `crates/power`, `system/files/units/` | Add `cgroup v2` per-app scopes, App Freezer, Mobile OOM Killer, and lock-screen guard on `azulejo-debug.socket` | `TSK-013` | Background apps freeze cleanly; OOM protects `labwc`/`shell`; USB SSH blocked while locked. |
| `TSK-020` | **P2** | `READY` | `system/`, `base/`, `shell/`, `device/` | Remove `/etc/omamobile/*` & `gs201-cheetah` hardcodes, integrate `recovery/vendor`, modularize `shell/src/lib.rs`, remove legacy `plugin/`/`sdk/`/`preview/` | `TSK-016` | `grep -ri omamobile system/ crates/ apps/ shell/` returns 0 matches; CI uses pure Rust/Slint tests. |
| `TSK-036` | **P1** | `PLANNED` | `device/`, `system/build-inside`, `recovery/`, `crates/*` | Wire `device/<codename>/profile.json` contract directly into image build, recovery installer, firmware loader, and hardware daemons (`MULTI_DEVICE_ARCHITECTURE.md`) | `TSK-020` | Switching `DEVICE=<codename>` builds a complete image with zero code edits in `crates/` or `shell/`. |
| `TSK-037` | **P2** | `PLANNED` | `crates/modem/` | Implement second generic modem backend (QMI / MBIM via `Modem` trait) alongside Shannon so non-Shannon phones work out of the box | `TSK-036` | QMI/MBIM backend passes modem state-machine, data, SMS, and call unit tests. |
| `TSK-038` | **P2** | `PLANNED` | `crates/sensors/`, `shell/`, `system/` | Add generic hardware daily-driver support: auto-rotation (`sensord` accelerometer → `labwc`), fingerprint biometrics (`libfprint` unlock), NFC toggle, and USB MTP file transfer | `TSK-036` | Rotation lock/auto-rotate, fingerprint enrollment/unlock, NFC, and USB MTP work cleanly on supported devices and degrade gracefully when absent. |

---

## Milestone 4 (M4) — v1.0 Ecosystem, Signed OTA & Persistence

*Goal: Production-grade signed updates with automatic rollback, scalable local storage, account sync, and third-party `.azl` app distribution.*

| Task ID | Priority | Status | App / Module | Title | Dependencies | Acceptance Criteria |
|---|---|---|---|---|---|---|
| `TSK-018` | **P2** | `PLANNED` | `crates/updater`, `recovery/`, `system/` | Implement `azulejo-boot-confirm.service` and automatic OTA rollback with `recovery/` | `TSK-016` | Simulated failed boot after OTA automatically rolls back without USB recovery. |
| `TSK-021` | **P3** | `PLANNED` | `crates/`, `apps/{messages,contacts,phone,music}` | Add `azulejo-keystored` and migrate high-volume JSON stores (SMS, Contacts, Calls, Music) to SQLite | `TSK-005` | Instant search on >10k messages/tracks; app secrets stored encrypted in keystore. |
| `TSK-022` | **P2** | `PLANNED` | `crates/updater`, `recovery/`, `crates/system` | Enforce Ed25519 cryptographic signatures on OTA images, recovery installs, and third-party packages + add `cargo audit` CI gate | `TSK-018` | Unsigned or tampered images/packages are rejected in unit and E2E tests. |
| `TSK-025` | **P2** | `PLANNED` | `crates/updater`, `recovery/net`, `crates/system` | Implement static signed OTA & package repository manifest format (`BACKEND_SERVICES.md`) + Backup & Factory Reset flow | `TSK-018`, `TSK-022` | OTA and third-party package install work end-to-end from signed static GitHub Releases / mirror. |
| `TSK-039` | **P2** | `PLANNED` | `shell/`, `apps/{contacts,calendar}`, `crates/` | Add Accounts Settings category with open-standard CardDAV / CalDAV / IMAP sync and UnifiedPush endpoint configuration | `TSK-021` | Contacts and Calendar sync reliably with standard DAV servers without proprietary cloud dependencies. |
| `TSK-040` | **P3** | `PLANNED` | `apps/`, `crates/azulejo` | Build native `.azl` App Catalog / Store client consuming signed static repository manifests | `TSK-025` | Users can browse, verify signatures, install, update, and remove `.azl` apps directly on the phone. |
