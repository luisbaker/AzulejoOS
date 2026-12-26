# SDK and internal API integration plan

*Grounded in `crates/azulejo/src/` and `crates/system/src/` at `d99d782` (26 December 2026).*

AzulejoOS follows one strict rule ([PLATFORM.md](PLATFORM.md), [INTERNAL-API.md](INTERNAL-API.md)): **apps talk only to `crates/azulejo`; `crates/azulejo` talks to `azulejo-system` when sandboxed; `azulejo-system` checks permissions and forwards to the owning hardware daemon.**

Today, many hardware daemons already exist under `crates/`, but several are not yet bridged through `azulejo-system` or exposed as typed SDK modules in `crates/azulejo`. This document defines the exact bridge to build.

---

## 1. Current SDK ↔ Daemon matrix

| SDK module (`crates/azulejo/src/`) | Owning daemon | Brokered in `azulejo-system` today? | Missing work |
| --- | --- | --- | --- |
| `phone.rs` | `azulejo-modemd` | No (`Calls`/`Texts` `served() == false`) | Broker read/dial/SMS actions with `Calls` and `Texts` permissions; keep emergency numbers strictly protected |
| `alarms.rs` | `azulejo-alarmd` | No (`Alarms` `served() == false`) | Forward `alarm-set`/`alarm-cancel`/`alarm-list` through `azulejo-system` scoped to caller `app_id` |
| `notifications.rs` | `azulejo-notifyd` | Yes (`notify`) | Add `notify-dismiss`, `notify-update`, action buttons, and quick-reply callbacks |
| `contacts.rs` | Shared vCard store | Read-only (`contacts`) | Add `contacts-pick` (single contact without full-list read) and write actions behind `Contacts` |
| `tile.rs` | Shell live tiles | Yes (`tile`) | Complete for basic tiles; add mosaic/image tile support for People/Photos |
| `permissions.rs` / `broker.rs` | `azulejo-system` | Yes | Flip `served()` on as each broker route lands; add `sdk` version negotiation |
| *(missing)* `audio.rs` | `azulejo-audiod` | No | Audio focus (`request`/`abandon`), stream volume query, mute/route status |
| *(missing)* `media.rs` | `azulejo-audiod` + `shell` | No | `MediaSession` registration (metadata, playback state, lock-screen Play/Pause/Next callbacks) |
| *(missing)* `sensors.rs` | `azulejo-sensord` | No | Haptic feedback (`vibrate(Tap | Notify)`), orientation subscription, proximity (call apps only) |
| *(missing)* `power.rs` | `azulejo-power` | No | Scoped temporary wakelock (`hold(reason, max_duration)`), battery/thermal/saver state |
| *(missing)* `position.rs` | GNSS / location service | No (`Position` `served() == false`) | One-shot and continuous position with coarse/fine precision and active status-bar indicator |
| *(missing)* `picker.rs` | `azulejo-shell` + `azulejo-system` | No | Scoped File & Photo picker passing an open file descriptor via `SCM_RIGHTS` |
| *(missing)* `share.rs` | `azulejo-shell` + `azulejo-system` | No | Open URI (`https:`, `tel:`, `mailto:`), share text/files to user-chosen target app, even inside sandbox |
| *(missing)* `network.rs` | `NetworkManager` + `azulejo-modemd` | No | Connectivity snapshot (`offline`, `wifi`, `cellular`, `metered`) and change subscription |
| *(missing)* `clipboard.rs` | Compositor / `azulejo-system` | No | Read/write text clipboard with secret/auto-expire flag for OTPs and passwords |
| *(missing)* `secrets.rs` | Planned keystore daemon | No | Per-app encrypted key-value store (`get`, `set`, `delete`) isolated by caller `app_id` |
| *(missing)* `background.rs` | Planned job scheduler | No (`Background` `served() == false`) | Register periodic/constrained jobs (`wifi_only`, `charging_only`, `interval_s`) |

---

## 2. Broker protocol extensions (`crates/system/src/request.rs` & `broker.rs`)

Keep the existing security invariants untouched:
- `#[serde(deny_unknown_fields)]` on every request struct.
- Caller identity (`app_id`, `run`) **always** comes from the per-run socket listener, never from JSON fields.
- Every action checks `Permission` and `Answers::load()` dynamically so revocation takes effect immediately.
- Finite read/write deadlines on every daemon hop (`3–5 s`).

### Priority batch 1 — Complete existing declared permissions
1. **`alarms`** (`alarm-set`, `alarm-cancel`, `alarm-list`): namespace alarm IDs by `{app_id}:{id}` in `azulejo-system` before forwarding to `/run/azulejo-alarms/socket`, so an app can never cancel another app's alarm.
2. **`position`** (`position-once`, `position-watch`): check `Permission::Position`, trigger privacy indicator in `azulejo-chrome`/`shell`, return rounded (coarse) or exact (fine) coordinates.
3. **`calls` & `texts`**: gate `dial`, `sms-send`, and read history behind `Permission::Calls` and `Permission::Texts`; never allow a third-party app to bypass emergency-call rules or forge SMS state.

### Priority batch 2 — Cross-app communication inside the sandbox
4. **`picker`** (`pick-file`, `pick-photo`, `save-file`): broker sends a picker prompt to `azulejo-shell`, opens the user-selected path read-only (or create-only for save), and returns the FD to the app over the Unix socket via `SCM_RIGHTS` (`sendmsg`/`recvmsg`). This replaces broad `Photos`/`Files` folder mounts for normal apps.
5. **`share`** (`open-uri`, `share-text`, `share-fd`): allow sandboxed apps to open `https://`, `tel:`, `mailto:` links or share content through a user-confirmed sheet (replacing the currently disabled `open_app()` in sandboxed mode).

### Priority batch 3 — Media, Haptics, Power, Network, Clipboard, Secrets
6. **`audio` & `media`**: `audio-focus` (`gain`, `duck`, `abandon`) forwarded to `azulejo-audiod`; `media-session` updates forwarded to `azulejo-shell` lock screen & Action Center.
7. **`haptics`**: `vibrate` (`tap` | `notify`) forwarded to `azulejo-sensord` with rate limiting (no special permission needed for `tap`).
8. **`power`**: `wakelock` tied to the app's `pidfd` (auto-released if the app crashes or is frozen), visible in Settings → Battery.
9. **`network`**: read-only `network-state` (`online`, `metered`, `kind`) for apps declaring `Permission::Internet`.
10. **`clipboard` & `secrets`**: scoped clipboard access (foreground app only) and per-app encrypted keystore once storage encryption lands.

---

## 3. Testing contract

Every new SDK module and broker route must ship with:
1. Pure unit tests for request/response validation and forged-identity rejection.
2. Hermetic Unix socket integration tests (stand-in broker + stand-in daemon, no root or hardware required).
3. A sandbox test in `crates/sandbox` verifying that a sandboxed app **can** use the allowed broker route and **cannot** reach the underlying `/run/azulejo-*/socket` directly.
