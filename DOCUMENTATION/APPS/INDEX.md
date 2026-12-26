# Application Audit Inventory (18/18 Audited — English)

> **Audited Commit:** `d99d782` (with `origin/main` at `e27aae1`).  
> **Scope:** All 18 applications in AzulejoOS (`shell`, 16 `apps/*`, `recovery/`), evaluated strictly against real source code.

## Summary Matrix

| # | App ID / Binary | Path | Status | Languages | Confirmed Defects & Missing Work |
|---|---|---|---|---|---|
| 01 | `azulejo-shell` | `shell/` | `IMPLEMENTED BUT PARTIAL` | 10/10 | Monolithic `lib.rs` (`TD-01`); crash kills `labwc` (`FND-007`); missing MediaSession & StatusBar privacy dots (`SEC-009`); in-memory PIN retry counter (`SEC-007`) |
| 02 | `azulejo.phone` | `apps/phone/` | `IMPLEMENTED BUT DEFECTIVE` | 10/10 | Calls silent (`Err("Calls have no sound yet")`, `FND-001`); mute/speaker fail; emergency calls refused (`FND-002`) |
| 03 | `azulejo.messages` | `apps/messages/` | `IMPLEMENTED BUT PARTIAL` | 10/10 | SMS over IMS works; missing MMS, RCS, message search, and `SCM_RIGHTS` Photo Picker attachments |
| 04 | `azulejo.contacts` | `apps/contacts/` | `IMPLEMENTED AND VERIFIED` | 10/10 | CRUD & caller-ID lookup work; missing Share Sheet vCard export and optional CardDAV sync |
| 05 | `azulejo.browser` | `apps/browser/` | `IMPLEMENTED BUT DEFECTIVE` | 2/10 (`en,pt`) | **CRITICAL:** Runs unsandboxed as owner (`SEC-002`); missing 8 `.po` languages (`FND-015`); no File Picker; planned isolated WebApps/PWAs (`ADR-003`) |
| 06 | `azulejo.camera` | `apps/camera/` | `IMPLEMENTED BUT PARTIAL` | 2/10 (`en,pt`) | Lumia-style manual UI exists; real Pixel 7 Pro `libcamera`/ISP capture & video recording `UNVERIFIED` (`FND-008`); missing 8 `.po` |
| 07 | `azulejo.photos` | `apps/photos/` | `IMPLEMENTED BUT PARTIAL` | 10/10 | Image gallery works; missing video playback, `SCM_RIGHTS` Photo Picker, Share Sheet |
| 08 | `azulejo.files` | `apps/files/` | `IMPLEMENTED BUT PARTIAL` | 10/10 | Shells out to `df` (`FND-017`); missing system File Picker (`SCM_RIGHTS`) |
| 09 | `azulejo.clock` | `apps/clock/` | `IMPLEMENTED BUT PARTIAL` | 2/10 (`en,pt`) | `azulejo.json` omits `"alarms"` (`FND-013`); missing 8 `.po` languages (`FND-015`) |
| 10 | `azulejo.calendar` | `apps/calendar/` | `IMPLEMENTED BUT PARTIAL` | 2/10 (`en,pt`) | `azulejo.json` omits `"alarms"`/`"notifications"` (`FND-013`); no background reminders; broker reads `events.json` directly (`TD-05`); missing 8 `.po` |
| 11 | `azulejo.notes` | `apps/notes/` | `IMPLEMENTED AND VERIFIED` | 10/10 | CRUD & atomic JSON persistence work; missing Share Sheet export |
| 12 | `azulejo.calculator` | `apps/calculator/` | `IMPLEMENTED BUT PARTIAL` | 2/10 (`en,pt`) | Basic + scientific math works; missing 8 `.po` languages (`FND-015`) |
| 13 | `azulejo.weather` | `apps/weather/` | `IMPLEMENTED BUT PARTIAL` | 2/10 (`en,pt`) | Uses external `curl` (`FND-020`); cannot delete custom cities (`FND-016`); no auto-refresh on city switch; no online geocoding; missing 8 `.po` |
| 14 | `azulejo.music` | `apps/music/` | `IMPLEMENTED BUT DEFECTIVE` | 2/10 (`en,pt`) | **CRITICAL:** Pause kills `pw-play` & restarts at `0:00`; 180s hardcoded duration (`FND-005`); no ID3/FLAC/Vorbis tags; bypasses `audiod`; missing 8 `.po` |
| 15 | `azulejo.tasks` | `apps/tasks/` | `IMPLEMENTED BUT DEFECTIVE` | 2/10 (`en,pt`) | `today_iso()` uses UTC instead of local timezone (`FND-014`); no reminders or search; missing 8 `.po` |
| 16 | `azulejo.recorder` | `apps/recorder/` | `IMPLEMENTED BUT DEFECTIVE` | 2/10 (`en,pt`) | **CRITICAL PRIVACY:** Pause does not pause `pw-record`/`arecord` (`FND-004`/`SEC-005`); `SIGKILL` stop & silent WAV fallback (`FND-009`); missing 8 `.po` |
| 17 | `azulejo.maps` | `apps/maps/` | `IMPLEMENTED BUT DEFECTIVE` | 2/10 (`en,pt`) | **CRITICAL:** Canvas does not render OSM PNG tiles (`FND-006`); sync `curl` blocks UI & local-only routing (`FND-010`); GNSS `HardwareUnavailable` at `d99d782` *(re-verify `9419f8f` on `main`)*; missing 8 `.po` |
| 18 | `azulejo-recovery` | `recovery/` | `IMPLEMENTED BUT PARTIAL` | 1/10 (`en`) | Single-system GPT layout `UNVERIFIED` on phone (`FND-019`); no Ed25519 signature check (`SEC-006`); unencrypted `data` (`SEC-001`); `recovery/vendor` not wired into installer; English-only |

---

## Per-App Completion Priorities
- **Immediate P0 Fixes:** `apps/recorder` (`TSK-001`), `apps/browser` sandbox (`TSK-002`), `apps/phone` VoLTE audio (`TSK-004`), `azulejo-shell` crash isolation (`TSK-006`), `recovery/` `fscrypt` v2 encryption (`TSK-005`).
- **High-Priority P1 Fixes:** `apps/maps` PNG tile rendering + async network (`TSK-007`), `apps/music` native audio + tags (`TSK-008`), `apps/phone` emergency calls (`TSK-009`), `apps/camera` real `libcamera` capture (`TSK-010`), `apps/messages` MMS + search (`TSK-011`).
- **Consistency P2 Fixes:** 10-language i18n completion across all 10 incomplete apps + `recovery/` (`TSK-014`), manifest/timezone/Rust-HTTP fixes (`TSK-015`).
