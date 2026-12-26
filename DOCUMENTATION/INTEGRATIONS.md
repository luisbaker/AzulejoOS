# AzulejoOS — System & Application Integrations

> **Audited Commit:** `d99d782`.

## 1. Verified IPC & Data Bridges

| Producer / Caller | Consumer / Target | Transport | Status | Verified Notes |
|---|---|---|---|---|
| `shell` | `azulejo-modemd` | `/run/azulejo-modem/state.json` + UNIX socket | `IMPLEMENTED AND VERIFIED` | Signal, 4G/5G status, SIM PIN, mobile data, radio toggle. |
| `apps/phone`, `apps/messages` | `azulejo-modemd` | `crates/azulejo/src/phone.rs` → UNIX socket | `IMPLEMENTED BUT DEFECTIVE` | Dial/answer/hangup/SMS work; `audio` returns `Err("Calls have no sound yet")`. |
| `shell` | `azulejo-audiod`, `btd`, `sensord`, `notifyd`, `updated` | Dedicated UNIX sockets | `IMPLEMENTED BUT PARTIAL` | System toggles work; `audiod` not wired to `modemd` voice or app Audio Focus; `updated` not wired to `recovery/` rollback. |
| `apps/clock` | `azulejo-alarmd` | UNIX socket | `IMPLEMENTED BUT PARTIAL` | Works unsandboxed; `apps/clock/azulejo.json` omits `"alarms"`. |
| Third-party apps | `crates/system` Broker | UNIX socket (`SO_PEERCRED`, JSON-line) | `IMPLEMENTED BUT PARTIAL` | Serves 6/13 permissions (`contacts` RO, `calendar` RO, `notify`, `tile`, `home`, `search`). |
| `crates/system` Broker | `apps/calendar` | Direct file read of `azulejo.calendar/events.json` | `IMPLEMENTED BUT PARTIAL` | Tight coupling to internal JSON schema; fragile to schema refactors. |
| Built-in apps (10+) | `shell` Live Tiles | `azulejo::Tile` → `$XDG_STATE_HOME` | `IMPLEMENTED AND VERIFIED` | Updates tile badge count, title, and body on Home screen. |
| `apps/music`, `apps/recorder` | PipeWire / ALSA | Direct `Command::new("pw-play"\|"pw-record"\|"arecord")` | `IMPLEMENTED BUT DEFECTIVE` | Completely bypasses `azulejo-audiod`; zero Audio Focus or MediaSession coordination. |

---

## 2. Missing Critical Integrations

1. **`azulejo-modemd` ↔ `azulejo-audiod` (Call Audio + Audio Focus):** Required for audible VoLTE calls and automatic music pause on incoming call/alarm.
2. **Broker Permissions (`Calls`, `Texts`, `Position`, `Alarms`, `Background`):** Currently `Permission::served()` returns `false` for all five.
3. **`azulejo::open_app()` Inside Sandbox:** Returns `false` when `broker::sandboxed()`; needs shell-mediated URI/intent dispatch (`tel:`, `sms:`, `https:`, `mailto:`).
4. **Scoped File/Photo Picker (`SCM_RIGHTS`) & Share Sheet:** Needed so sandboxed apps (`messages`, `browser`, `recorder`, `photos`) can exchange files without blanket `files` permission.
5. **MediaSession (`apps/music` ↔ `shell` LockScreen):** No lock-screen or notification-shade playback controls.
6. **Reminder Wiring (`apps/tasks` & `apps/calendar` ↔ `azulejo-alarmd` / `azulejo-notifyd`):** Due tasks and calendar events do not fire background reminders.
7. **OTA Rollback Bridge (`azulejo-updated` ↔ `recovery/`):** Missing `azulejo-boot-confirm.service` and shared boot-attempt state for automatic rollback.
