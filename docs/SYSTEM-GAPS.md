# System management gap audit

*Code-grounded audit against `main` (`d99d782`, 26 December 2026).*

AzulejoOS already has 16 built-in apps, 11 system/session daemons (`azulejo-modemd`, `azulejo-power`, `azulejo-audiod`, `azulejo-sensord`, `azulejo-alarmd`, `azulejo-notifyd`, `azulejo-btd`, `azulejo-updated`, `azulejo-system`, `azulejo-chrome`, `azulejo-keyboard`), a Linux sandbox (`crates/sandbox`), and a web engine (`crates/web`).

This document lists **what is still genuinely missing in the core OS management layer** — the pieces that turn separate daemons and apps into one cohesive, safe, daily-use mobile operating system.

---

## 1. Permission broker (`crates/system`) vs real daemons

`crates/system/src/broker.rs` already implements a strong foundation: a private `owner` socket, per-run sandbox sockets (`run/N/socket`), `pidfd` tracking, strict `#[serde(deny_unknown_fields)]` request parsing (`request.rs`), and live permission prompts (`questions`).

However, inspecting `crates/azulejo/src/permissions.rs` and `crates/system/src/broker.rs` shows the exact remaining gaps:

| Permission / capability | Declared in `permissions.rs` | Served in `azulejo-system` today? | Gap |
| --- | --- | --- | --- |
| `contacts` | Yes | Read-only (`contacts`) | No create/update/delete, no single-contact picker |
| `calendar` | Yes | Read-only (`calendar`) | No create/update/delete, no shared calendar store |
| `notifications` | Yes | Yes (`notify` → `azulejo-notifyd`) | No interactive actions, quick reply, or cancel-by-tag |
| `calls` | Yes | **No (`served() == false`)** | Not bridged to `azulejo-modemd` |
| `texts` | Yes | **No (`served() == false`)** | Not bridged to `azulejo-modemd` |
| `position` | Yes | **No (`served() == false`)** | Not bridged to GNSS/location service |
| `alarms` | Yes | **No (`served() == false`)** | Not bridged to `azulejo-alarmd` |
| `background` | Yes | **No (`served() == false`)** | No background job scheduler or wake quota |
| `photos`, `files` | Yes (`at_start`) | Full folder bind-mount only | All-or-nothing access; no scoped single-item picker (`SCM_RIGHTS`) |
| `camera`, `microphone` | Yes (`at_start`) | Sandbox mount only | No active-use privacy indicator or runtime revocation |
| `audio` / `media` | Not yet | **No** | No audio-focus arbitration or lock-screen media controls |
| `sensors` / `haptics` | Not yet | **No** | No brokered haptics, orientation, or sensor access |
| `power` (wakelock) | Not yet | **No** | No scoped temporary wakelocks for calls, navigation, or downloads |
| `bluetooth` | Not yet | **No** | No brokered Bluetooth access |
| `open_app` / Share / Links | Partial | **Disabled in sandbox** | `azulejo::open_app()` returns `false` when `broker::sandboxed()` |

---

## 2. Missing core OS managers

### 2.1 App lifecycle, background freezer, and low-memory killer
- **Today:** `azulejo-system` tracks open app `pidfd`s and can `SIGKILL` an app when a start-time permission is revoked, and `azulejo-shell` launches apps.
- **Missing:**
  - Per-app `cgroup v2` slices with memory/CPU limits.
  - Automatic background freezing (`cgroup.freeze`) after a grace period so background apps cannot drain battery.
  - Lifecycle signals (`pause` / `save-state` / `resume`) before freezing or evicting an app.
  - Mobile low-memory killer (`lmkd`-equivalent) that closes least-recently-used background apps cleanly before the kernel OOM killer kills the shell or compositor.

### 2.2 Scoped File & Photo Picker (`SCM_RIGHTS`) and Share / Intents
- **Today:** `Files` and `Photos` permissions expose entire user folders at start; `open_app()` is disabled inside the sandbox.
- **Missing:**
  - **System File & Photo Picker:** an unprivileged app requests one file or photo; the shell/picker shows the UI, opens the chosen file, and passes **only that file descriptor** (`SCM_RIGHTS`) across the broker socket.
  - **Share Sheet & URI / MIME routing:** opening `https://`, `tel:`, `mailto:`, `.pdf`, `.jpg`, `.mp3` from any sandboxed app via the broker, with user-chosen default apps.

### 2.3 Unified Connectivity Manager
- **Today:** Wi-Fi is owned by `NetworkManager`, mobile data (`rmnet*`) by `azulejo-modemd`, and Bluetooth by `azulejo-btd`.
- **Missing:**
  - Single connectivity state for apps (`offline`, `wifi`, `cellular`, `metered`, `captive_portal`).
  - Clean Wi-Fi ↔ cellular handoff policy and VPN / Private DNS / Wi-Fi Hotspot / USB tethering management.
  - Per-app network traffic accounting and per-app "Wi-Fi only / no background data" rules.

### 2.4 Audio Focus & Global Media Session
- **Today:** `azulejo-audiod` handles call-vs-media routing and volume keys; `shell/src/sound.rs` talks to it.
- **Missing:**
  - Multi-app audio focus (playing a video in Browser pauses Music; navigation voice ducks Music; incoming call pauses everything and resumes after).
  - Global **Media Session** protocol so Music, Browser, and Video expose track title, artist, and Play/Pause/Next controls on the Lock Screen and Action Center.

### 2.5 Keystore, Accounts, and Hardware-Backed Encryption
- **Today:** Storage is unencrypted ext4; settings and app data live in plain files under `~/.config` and `~/.local/share`.
- **Missing:**
  - Hardware-backed **Keystore** (PIN-derived key bound to the device security chip where present, e.g. Titan M2) exposing per-app encrypted secret storage (`azulejo::secrets`).
  - Shared **Accounts** service for Mail, CardDAV (Contacts), and CalDAV (Calendar) sync without each app storing raw passwords.
  - Full user-data encryption (LUKS2 / fscrypt) unlocked by the lock PIN, hardware wrong-PIN backoff, read-only rootfs, and removal of USB debug in release builds.

### 2.6 Background Scheduler & Unified Push
- **Today:** `azulejo-alarmd` wakes the phone for exact user alarms; there is no general background work manager or shared push transport.
- **Missing:**
  - Constraint-based background jobs (`only_on_wifi`, `only_while_charging`, `min_interval`, per-app CPU/wake budget).
  - One shared push connection (e.g. UnifiedPush) so apps do not open separate persistent sockets that prevent `s2idle`.

### 2.7 Everyday System UX Chrome
- **Global Clipboard & Text Selection:** consistent cut/copy/paste handles across every Slint app and web view, with auto-expiry for copied passwords/OTPs.
- **Hardware Screenshot (`Power + Volume Down`)** saving to `~/Pictures/Screenshots` with preview/share notification.
- **Power Menu (long-press Power):** Power off, Restart, Emergency mode (before hardware PMIC reset).
- **Volume HUD overlay:** visual volume bar on `KEY_VOLUMEUP`/`KEY_VOLUMEDOWN` with quick Ring/Vibrate/Silent toggle and expandable stream sliders.
- **Privacy Indicators:** live status-bar dots whenever Camera, Microphone, or Location is active.
- **First-boot Setup Wizard (OOBE):** language, Wi-Fi, SIM PIN, timezone, lock PIN, and accent colour on first start.
- **USB MTP file transfer** so owners can copy photos/music over USB without SSH.
- **Per-app Battery, Storage, and Data usage** statistics + opt-in local crash reports.

---

## 3. Complete subsystem-by-subsystem matrix (AOSP `SystemServer` → AzulejoOS)

Using AOSP's core `SystemServer` and system daemons purely as an **architectural completeness checklist** (keeping AzulejoOS's own small Rust design rather than copying Java/Binder complexity):

| Reference subsystem (AOSP) | AzulejoOS equivalent (`d99d782`) | State | What is still missing |
| --- | --- | --- | --- |
| `TelephonyService` / RIL | `azulejo-modemd` (`crates/modem`) | **Built (5G NSA live)** | VoLTE two-way audio, verified SMS/MMS, 112/911 + AML, NITZ time, brokered `Calls`/`Texts` |
| `PowerManager` / `ThermalManager` | `azulejo-power` (`crates/power`) | **Built** | Verified `s2idle` full-day standby, scoped per-app wakelocks, `Power Menu` (hold Power) |
| `AudioService` | `azulejo-audiod` (`crates/audio`) | **Built** | Hardware verification of CS35L41 + VoLTE path, multi-app Audio Focus |
| `SensorService` / `VibratorService` | `azulejo-sensord` (`crates/sensors`) | **Built** | Real IIO/CS40L26 calibration on hardware, brokered haptics |
| `AlarmManagerService` | `azulejo-alarmd` (`crates/alarms`) | **Built** | Verified RTC wake from `s2idle`, brokered `Alarms` permission (`served() == true`) |
| `NotificationManagerService` | `azulejo-notifyd` (`crates/notifications`) | **Built (brokered)** | Interactive actions, quick reply, cancel-by-tag, sound/vibrate on arrival |
| `BluetoothManagerService` | `azulejo-btd` (`crates/bluetooth`) | **Built** | Settings pairing UI, hardware A2DP/HFP verification, AVRCP media keys |
| `SystemUI` + `Launcher` | `azulejo-shell` + `azulejo-chrome` | **Built** | Volume HUD, Screenshot (`Power + Vol-`), Privacy dots, Media controls on Lock, OOBE |
| `InputMethodManager` + IME | `labwc` + `azulejo-keyboard` | **Built** | Hardware verification, 10-language dictionaries + RTL Arabic, haptic tap, clipboard bar |
| `PackageManager` + `PermissionManager` | `crates/azulejo/packages` + `crates/system` | **Partial** | Enable `Calls`, `Texts`, `Position`, `Alarms`, `Background`; live Settings permission UI |
| App Sandbox (`SELinux` / UID) | `crates/sandbox` | **Built** | Enable for all apps cleanly once Picker & Share/URI routing work inside sandbox |
| `update_engine` (A/B OTA) | `azulejo-updated` (`crates/updater`) | **Built** | Real A/B slot flashing + signature verification + Settings OTA UI + recovery rollback |
| `WebView` | `crates/web` | **Built** | Process isolation, pinch-to-zoom, downloads, media session, per-site permissions |
| `ActivityManager` + `App Freezer` + `lmkd` | *(none)* | **Missing** | `cgroup v2` freezer for background apps, save-state lifecycle signal, mobile OOM priority killer |
| `IntentResolver` + `URI Grants` + `DocumentsUI` | *(none; `open_app` off in sandbox)* | **Missing** | Scoped File/Photo Picker (`SCM_RIGHTS`), Share sheet, default handlers (`https:`, `tel:`, `mailto:`) |
| `ConnectivityService` + `CaptivePortal` + `Tethering` | Split (`NetworkManager` + `modemd`) | **Missing** | Unified online/metered state in SDK, Captive Portal login, Hotspot/tethering, VPN, Private DNS, per-app data rules |
| `MediaSessionService` | *(none)* | **Missing** | Lock-screen & Action Center playback controls + Bluetooth AVRCP forwarding |
| `AppOpsService` (Privacy history & indicators) | *(none)* | **Missing** | Live Mic/Camera/GPS dots in `azulejo-chrome` + access log in Settings → Privacy |
| `LocationManager` + AML | GNSS firmware/service only | **Missing** | Shared location daemon, coarse/fine consent, brokered `Position`, emergency AML |
| `Keystore2` + `Gatekeeper` + `vold` (FBE) | *(none)* | **Missing** | PIN + Titan M2 disk encryption, persistent wrong-PIN backoff, per-app `azulejo::secrets` |
| `BiometricService` (UDFPS) | *(none)* | **Missing** | Fingerprint unlock & sensitive-action confirmation |
| `AccountManager` + `ContentProvider` | Local files only | **Missing** | Shared accounts (Mail/CardDAV/CalDAV) + background media indexer |
| `JobScheduler` + `Doze` + Push | *(none)* | **Missing** | Constrained background work (`wifi_only`, `charging_only`) + shared UnifiedPush |
| `ClipboardService` | *(none)* | **Missing** | Global copy/paste + text selection handles + auto-clear for secrets/OTPs |
| `UsbService` (MTP + Lock USB guard) | `usb0` debug only | **Missing** | USB MTP file transfer + block USB data while locked + remove debug SSH in releases |
| `TimeZoneDetector` (NITZ) | `systemd-timesyncd` (NTP only) | **Missing** | Automatic time & timezone from cellular network when offline |
| `BatteryStats` + `DropBoxManager` | Global battery only | **Missing** | Per-app battery/storage/network usage breakdown + opt-in local crash reports |

---

## 4. Recommended execution order

1. **Wire `azulejo-system` to all existing daemons** (`Calls`, `Texts`, `Alarms`, `Position`, `Audio`, `Sensors`, `Power`, `Bluetooth`) and expose their typed SDK clients ([SDK-API-PLAN.md](SDK-API-PLAN.md)).
2. **Add Scoped Picker (`SCM_RIGHTS`), Share/URI routing, and Global Clipboard** so sandboxing works seamlessly for every app.
3. **Add App Lifecycle (`cgroup v2` freezer + OOM priority) and Media Session + Volume HUD + Screenshot + Power Menu + Privacy Dots.**
4. **Prove hardware end-to-end on Pixel 7 Pro:** VoLTE two-way call audio, SMS/MMS, emergency calls (112/911 + AML), `s2idle` full-day standby, real Camera ISP, real GNSS, real Bluetooth A2DP/HFP, and fingerprint unlock.
5. **Ship Encryption + Keystore + Accounts + Background Jobs/UnifiedPush + Signed A/B OTA** and remove remaining `base/` packages ([OURS.md](OURS.md)).
