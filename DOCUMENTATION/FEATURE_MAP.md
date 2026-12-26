# AzulejoOS — Feature Map & Code Map

> **Audited Commit:** `d99d782`. Every symbol and file path below was verified directly in the repository.

## 1. Feature Map (By Functional Domain)

| Feature ID | Domain | Feature | App / Crate | Real Status | Primary Files |
|---|---|---|---|---|---|
| `FTR-01` | Shell | Home screen with Live Tiles & App List | `shell/` | `IMPLEMENTED AND VERIFIED` | `shell/src/lib.rs`, `shell/ui/` |
| `FTR-02` | Shell | LockScreen with PIN & SIM PIN unlock | `shell/`, `crates/modem` | `IMPLEMENTED BUT PARTIAL` | `shell/src/lib.rs`, `shell/src/system/modem.rs` (no persistent PIN retry limit) |
| `FTR-03` | Shell | Settings (Wi-Fi, BT, Mobile Data, Display, Updates, Language) | `shell/` | `IMPLEMENTED BUT PARTIAL` | `shell/src/settings.rs`, `shell/src/lib.rs` |
| `FTR-04` | Shell | StatusBar (signal, 4G/5G, battery, clock) | `shell/` | `IMPLEMENTED BUT PARTIAL` | `shell/ui/parts.slint` (missing privacy mic/cam/GPS indicators) |
| `FTR-05` | Telephony | 4G LTE / 5G NSA mobile data | `crates/modem` | `IMPLEMENTED AND VERIFIED` | `crates/modem/src/shannon/{stack,sit}.rs` |
| `FTR-06` | Telephony | VoLTE call signaling + call history | `crates/modem`, `apps/phone` | `IMPLEMENTED BUT DEFECTIVE` | `crates/modem/src/service.rs:282,367` (`Err("Calls have no sound yet")`) |
| `FTR-07` | Telephony | Emergency calls (`112` / `911`) & AML | `crates/modem`, `apps/phone` | `MISSING` | Explicitly refused (`"emergency_calls": false`) |
| `FTR-08` | Messaging | SMS send/receive over IMS | `crates/modem`, `apps/messages` | `IMPLEMENTED AND VERIFIED` | `crates/modem/src/shannon/ims.rs`, `apps/messages/src/` |
| `FTR-09` | Messaging | MMS / RCS / Message search | `crates/modem`, `apps/messages` | `MISSING` | Only plain text SMS implemented |
| `FTR-10` | PIM | Contacts CRUD + caller ID lookup | `apps/contacts`, `crates/system` | `IMPLEMENTED AND VERIFIED` | `apps/contacts/src/`, `crates/system/src/broker.rs` |
| `FTR-11` | PIM | Calendar events & month/day view | `apps/calendar` | `IMPLEMENTED BUT PARTIAL` | `apps/calendar/src/` (missing `alarms`/`notifications` in manifest & reminders) |
| `FTR-12` | PIM | Tasks lists, due dates, priority, undo, Live Tile | `apps/tasks` | `IMPLEMENTED BUT DEFECTIVE` | `apps/tasks/src/model.rs:59` (`today_iso()` uses UTC instead of local timezone) |
| `FTR-13` | PIM | Notes CRUD & persistence | `apps/notes` | `IMPLEMENTED AND VERIFIED` | `apps/notes/src/` |
| `FTR-14` | Web | Web browsing (tabs, history, bookmarks) | `apps/browser`, `crates/web` | `IMPLEMENTED BUT DEFECTIVE` | Runs **unsandboxed** (`SEC-002`); missing 8 `.po` languages |
| `FTR-15` | Media | Camera photo/video with manual Lumia controls | `apps/camera` | `IMPLEMENTED BUT PARTIAL` | UI implemented; real Pixel 7 Pro `libcamera`/ISP capture `UNVERIFIED` |
| `FTR-16` | Media | Photos gallery viewer | `apps/photos` | `IMPLEMENTED BUT PARTIAL` | Images work; no video playback, no `SCM_RIGHTS` Photo Picker |
| `FTR-17` | Media | Music library, playlists, shuffle/repeat, playback | `apps/music` | `IMPLEMENTED BUT DEFECTIVE` | `apps/music/src/library.rs` (pause kills `pw-play` & restarts at 0:00; 180s hardcoded duration; no ID3 tags) |
| `FTR-18` | Media | Voice Recorder (WAV record, pause, play, rename, undo) | `apps/recorder` | `IMPLEMENTED BUT DEFECTIVE` | Capture failures are reported without saving simulated audio. Microphone pause and graceful WAV finalization are still open. |
| `FTR-19` | Utilities | Clock (alarms, timer, stopwatch, world clock) | `apps/clock`, `crates/alarms` | `IMPLEMENTED BUT PARTIAL` | `apps/clock/azulejo.json` omits `"alarms"` permission; missing 8 `.po` files |
| `FTR-20` | Utilities | Files browser & storage info | `apps/files` | `IMPLEMENTED BUT PARTIAL` | Calls external `df`; no system File Picker (`SCM_RIGHTS`) |
| `FTR-21` | Utilities | Calculator (basic + scientific) | `apps/calculator` | `IMPLEMENTED BUT PARTIAL` | Works; missing 8 `.po` languages |
| `FTR-22` | Utilities | Weather (Open-Meteo, 5-day forecast, °C/°F, cache) | `apps/weather` | `IMPLEMENTED BUT PARTIAL` | Uses external `curl`; cannot delete custom cities; missing 8 `.po` languages |
| `FTR-23` | Navigation | Maps (OSM slippy tiles, Nominatim, OSRM, offline areas) | `apps/maps` | `IMPLEMENTED BUT DEFECTIVE` | Canvas does not render PNG tiles; sync `curl` blocks UI; GNSS `HardwareUnavailable` *(check `9419f8f` on `main`)* |
| `FTR-24` | Security | App sandbox (`bwrap` + Landlock + seccomp) | `crates/sandbox` | `IMPLEMENTED BUT PARTIAL` | Applied to third-party apps only; built-in apps excluded |
| `FTR-25` | Security | Storage encryption (LUKS2 / `fscrypt`) | `recovery/`, `system/` | `MISSING` | `data` partition is unencrypted `ext4` |
| `FTR-26` | Recovery | USB web installer, Wi-Fi installer, repair, logs, radio backup | `recovery/` | `IMPLEMENTED BUT PARTIAL` | Single-system GPT layout `UNVERIFIED` on phone; no Ed25519 signature check; English-only |
| `FTR-27` | Updates | OTA updater & A/B rollback | `crates/updater`, `recovery/` | `IMPLEMENTED BUT PARTIAL` | No `boot-confirm` rollback wired; no mandatory Ed25519 signature verification |

---

## 2. Code Map (Core Crates & Entrypoints)

| Crate / Binary | Path | Key Modules / Symbols |
|---|---|---|
| `azulejo` (SDK) | `crates/azulejo/src/` | `lib.rs` (`open_app`, `list`, `tr`, `when`, `bytes`), `paths.rs` (`app_data`, `write_atomic`), `permissions.rs` (`Permission::served`), `phone.rs` (`now_ms`, modem client), `lang.rs` (`.po` parser), `tile.rs` (`Tile`), `storage.rs` (`Storage`) |
| `azulejo-system` | `crates/system/src/` | `broker.rs` (UNIX socket `SO_PEERCRED` permission broker), `packages.rs` (`outside` third-party app registry) |
| `azulejo-sandbox` | `crates/sandbox/src/` | `bwrap` command builder, Landlock ruleset (`Scope::AbstractUnixSocket \| Scope::Signal`), `seccomp` BPF filter, Wayland `wp-security-context` |
| `azulejo-modem` | `crates/modem/src/` | `service.rs` (JSON socket server, `status`, `dial`, `accept`, `hangup`, `sms-send`, `audio`), `shannon/sit.rs` (`ALLOWED` command list), `shannon/stack.rs` (`Stack`, `tick`, `take`, `sim_status`, `power`), `shannon/ims.rs`, `shannon/isim.rs` |
| `azulejo-shell` | `shell/src/` | `main.rs`, `lib.rs` (monolithic shell controller), `settings.rs`, `system/modem.rs` (`cell`, `generation`) |
| `azulejo-recovery` | `recovery/app/src/` | `lib.rs` (`Stage`, `Shared`, `install`, `new_code`, `hash_password`), `menu.rs` (`Menu`, `End`, 3-layer keyboard), `server.rs` (`tiny_http` USB API), `online.rs` (`Net`, `Job`), `gpt.rs`, `system.rs` (`Phone`, `Incoming`, `first_start`) |
