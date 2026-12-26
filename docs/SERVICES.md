# System services and IPC contracts

Apps and the shell talk to system hardware only through our own daemons and the Rust SDK (`crates/azulejo`). Never add a second side-channel into hardware or private device nodes from an app.

## Service ownership and boot

The [systemd units](../system/files/units/) define process identity, startup dependencies and access. The [device integration contract](../DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md) defines which hardware inputs can vary. A port should reuse these services and supply device configuration or a backend where needed.

The [architecture comparison](../DOCUMENTATION/AOSP_ARCHITECTURE_COMPARISON.md#3-service-lifecycle-and-ipc) connects these ownership boundaries to service restart and capability tests.

| Layer | Units or programs | Responsibility |
| --- | --- | --- |
| Storage and provisioning | `azulejo-keep.service`, `azulejo-firstboot.service`, `azulejo-firmware.service`, `azulejo-modem.service` | Prepare persistent state, the owner account and firmware before their consumers start. The modem preparation unit runs before the modem daemon. |
| Boot display | `azulejo-splash.service` | Drive the early display and hand it over to the session. |
| System daemons | `azulejo-modemd`, `azulejo-audiod`, `azulejo-sensord`, `azulejo-alarmd`, `azulejo-btd`, `azulejo-notifyd`, `azulejo-updated` | Provide the persistent hardware and system services described below. Their current system units run as root with per-service restrictions. |
| Owner session | `azulejo-session@.service`, `azulejo-desktop`, the compositor, shell, permission broker and power service | Run as the owner. The permission broker controls app access, and the desktop supervisor restarts the shell within the same compositor session. |

### Adding a service or supporting a new device

1. Reuse an existing service when it already owns the resource. Put hardware transport and board-specific settings behind that service's interface.
2. Select the execution identity from the access required. Keep user-owned work in the session. For privileged work, declare the devices, capabilities and writable paths the unit needs.
3. Keep persistent state and runtime sockets in the unit's declared directories. Route sandboxed app requests through the permission broker and expose only the required operations.
4. Declare the unit's real startup dependencies. Test that it starts with the expected device present, reports an unavailable device cleanly, and keeps its callers working after a restart. Confirm hardware access separately from the container boot test.

## 1. Modem service (`azulejo-modemd`)

Defined in `crates/modem/src/service.rs`; chip internals are in [MODEM.md](MODEM.md).

- **State snapshot:** `/run/azulejo-modem/state.json` (world-readable JSON; contains no IMSI, IMEI, ICCID, or secret keys).
- **Control socket:** `/run/azulejo-modem/socket` (`AF_UNIX`, `SOCK_STREAM`).
- **Framing:** one JSON object per line (`\n`-terminated). Open a connection only when a request is ready, send one line, and read one response line (`{"ok": true, "result": ...}` or `{"ok": false, "error": "..."}`).
- **Live updates:** send `{"action": "subscribe"}\n` to keep the connection open and receive a JSON state line whenever modem state changes.

### Top-level state fields

- `modem` — active/main SIM summary (`present`, `stage`, `radio`, `sim: { state, pin_tries }`, `registration`, `state`, `network`, `tech`, `nsa`, `signal`, `plmn`, `operator_name`, `operator`, `data`, `data_available`, `voice`, `ready`, `calls_by`, `sms`).
- `sims` — array with one object per SIM slot (same shape as `modem`).
- `main` — index of the active SIM.
- `call_sim` — the SIM the owner chose for calls and texts, or `null`.
- `data` — mobile data settings (`on`, `abroad`, `sim`: the one in use, `chosen`: the owner's choice or `null`).
- `calls` — active/ringing/waiting calls.

### Main actions

| Action | Purpose |
| --- | --- |
| `status` | Return the full current state |
| `subscribe` | Stream state updates as JSON lines |
| `radio` | Turn radio on/off (`on: bool`) |
| `data` / `data_abroad` | Toggle mobile data, at home and abroad (`on: bool`) |
| `data_sim` / `call_sim` | The SIM for the internet, and the one for calls and texts (`sim: index`; `null`: the phone chooses) |
| `sim` | Turn one SIM on or off (`sim: index`, `on: bool`); kept after a restart |
| `sim-pin` | Unlock a PIN-locked SIM (`pin`, optional `sim` index) |
| `dial`, `accept`, `hangup`, `delete-call`, `dtmf` | Call control (emergency numbers are refused until emergency calling is verified) |
| `audio` | Call audio control (currently returns `"Calls have no sound yet"`) |
| `sms-list`, `sms-send`, `sms-delete`, `sms-status` | Text messages |

### Network labels

- `5G NSA` (4G anchor with 5G EN-DC available or NR secondary carrier active) → status bar shows `5G`.
- `5G SA` (`RAT = NR`) → status bar shows `5G+`.
- `4G` (`LTE` / `LTE-CA`), `3G`, `2G` → shown as-is.

## 2. Power service (`azulejo-power`)

Defined in `crates/power/`; full behaviour in [POWER.md](POWER.md).

- **Socket:** `$XDG_RUNTIME_DIR/azulejo-power` (`AF_UNIX`, `SOCK_DGRAM`).
- **Commands:** plain UTF-8 words (`on`, `off`, `toggle`, `settings`) sent as one datagram.
- **CLI subcommands:**
  - `azulejo-power run` — run the session daemon.
  - `azulejo-power on|off|toggle` — control the display.
  - `azulejo-power settings` — reload `screenOff` timeout from `~/.config/azulejo/start.json`.
  - `azulejo-power status` — prints `on` or `off` as reported by the Wayland output power protocol.
  - `azulejo-power may-sleep` — exits `0` only if the phone is allowed to suspend (used by `systemd-suspend.service` `ExecStartPre`).

## 3. Start screen (`azulejo-shell`)

- **CLI control:** `azulejo-shell home`, `azulejo-shell lock`, `azulejo-shell search`, `azulejo-shell panel` notify the running shell process. The last pulls the panel down, unless the phone is locked.
- **Settings file:** `~/.config/azulejo/start.json` (shared JSON config for accent, scale, language, lock picture, pinned tiles, `screenOff` timeout in seconds).

## 4. Permission service (`azulejo-system`)

Defined in `crates/system`. It runs as the owner, started by `azulejo-desktop` inside the session, and stands between installed apps and the rest ([SECURITY.md](SECURITY.md)). It refuses to run as root, and there is one at a time.

- **Folder:** `$XDG_RUNTIME_DIR/azulejo-system` (mode 0700), or `AZULEJO_SYSTEM_DIR`.
- **`owner`:** for the owner's own programs. No app sees it.
- **`run/N/socket`:** one for each run of an app, seen inside its sandbox as `/run/azulejo-system/socket`. Which app asks is known by the socket, never by what it sends.
- **Framing:** one JSON line, one reply, and the connection closes; up to 1 MiB, three seconds to send it. Unknown or repeated fields are refused.
- A new service ends the apps the old one had started, as nothing could be taken back from them.

What an app can ask:

| Action | Needs | Reply |
| --- | --- | --- |
| `capabilities` | | `{"version": 1, "services": [...]}`: the permissions it has or may ask for here |
| `ask` (`permission`) | declared | `{"allowed": bool}`, after asking the owner if needed |
| `tile` (`count`, `title`, `body`) | | Its own live tile. No text and no count: clears it |
| `home`, `search` | | Start, or its search |
| `contacts` | `contacts` | `[{"name", "number"}]` |
| `calendar` | `calendar` | The calendar's events |
| `notify` (`title`, `body`) | `notifications` | Posted to `azulejo-notifyd` with the app's real id |

What the owner's programs can ask on `owner`:

| Action | Who | Purpose |
| --- | --- | --- |
| `start` (`app`) | `azulejo-sandbox` | Asks the owner what must be known first, makes the app's socket and says what its sandbox has. The process that asks is the one that is ended later |
| `questions` | Start | Stays open: `{"questions": [{"id", "app", "permission"}]}` now and at each change |
| `answer` (`id`, `allow`) | Start | The owner's answer |
| `set` (`app`, `permission`, `allow`) | Settings, `azulejo permissions` | Changes an answer. Replies once an app that must end has ended |
| `stop` (`app`) | `azulejo install`, `azulejo remove` | Ends it |

To add a service for apps, add its action to `crates/system/src/broker.rs`, call `needs` with its permission first, and take the app's id from there.

## 5. Alarms (`azulejo-alarmd`)

Defined in `crates/alarms/`. It keeps every alarm, timer and reminder, sets the clock chip so that a sleeping phone wakes, and says which ones ring. Kept after a restart in `/var/lib/azulejo`.

- **Socket:** `/run/azulejo-alarms/socket`, for root and the group `wheel` only.
- **State:** `/run/azulejo-alarms/state.json`, for everybody, with the times and never the labels.
- **In an app:** `azulejo::alarms` ([SDK.md](SDK.md#alarms)). The start screen shows what rings, also over the lock, with snooze and dismiss.

| Action | Purpose |
| --- | --- |
| `status`, `subscribe` | `alarms`, `ringing`, `next_wake_epoch_s`, `rtc_available` |
| `set` | One alarm: `id`, `owner`, `trigger_epoch_s`, `label`, `wake_device`, `snooze_s`, and `repeat` (`hour`, `minute`, `days` from Monday, `from_epoch_s`) |
| `replace` | All alarms of one `owner` at once. What rings or was snoozed goes on |
| `cancel` | Ends one, also while it rings |
| `snooze`, `dismiss` | For one that rings |

At most 128 for each owner and 512 in all. A repeating alarm that is more than an hour late isn't rung: the phone was off. `azulejo-power` lights the screen when one begins to ring, and keeps the phone awake for ten minutes at most if nobody answers.

There is no sound yet: see [AUDIO.md](AUDIO.md).

## 6. Notifications (`azulejo-notifyd`)

Defined in `crates/notifications/`. The only place where notifications are kept, also after a restart (`/var/lib/azulejo/notifications.json`, for root alone). The panel, the lock's counts and the tiles show what it says.

- **Socket:** `/run/azulejo-notifications/socket`, for root and the group `wheel` only.
- **State:** `/run/azulejo-notifications/state.json`, for everybody: how many wait and from which app, never what they say.
- **In an app:** `azulejo::notifications` ([SDK.md](SDK.md#notifications)). What programs send over the desktop's bus (`org.freedesktop.Notifications`) is handed to it by the start screen. So are texts and missed calls: the start screen follows the modem's service, so they come with Messages and Phone closed.

| Action | Purpose |
| --- | --- |
| `status`, `subscribe` | `notifications` (the newest first), `unread_by_app`, `unread_total`, `quiet_hours` |
| `post` | `app_id`, `title`, `body`, `tag`, `app_name`, `category` (`message`, `call`, `alarm`, `system`, `app`), `priority` (`low`, `normal`, `high`, `urgent`), `timestamp_s`, `private_on_lock`. The same `tag` of the same app takes the earlier one's place, with a new `id` |
| `dismiss` | One `id`, several `ids`, or an app's `tags` |
| `clear`, `mark-read` | All, or those of an `app_id` |
| `set-quiet-hours` | Follows the owner's setting, which the start screen keeps |

At most 50 for each app and 200 in all. In quiet hours only calls, alarms and what is urgent show as they come. An installed app posts through the [permission service](#4-permission-service-azulejo-system), which says which app it is. The owner's own programs can still say that they are another one.

## 7. Bluetooth (`azulejo-btd`)

Defined in `crates/bluetooth/`. It works BlueZ through its own tool, `bluetoothctl`. Settings (Devices, Bluetooth), the switch on the panel, the status icon and aeroplane mode all go through it.

- **Socket:** `/run/azulejo-bluetooth/socket`, for root and the group `wheel` only.
- **State:** `/run/azulejo-bluetooth/state.json`, for everybody: `present`, `powered`, `discovering`, and how many are `connected`. Names and addresses are only told over the socket, and never logged.
- **Kept:** whether the owner had it on or off, in `/var/lib/azulejo-bluetooth/power`.

| Action | Purpose |
| --- | --- |
| `status`, `subscribe` | `present`, `powered`, `discovering`, `devices` (`address`, `name`, `kind`, `paired`, `trusted`, `connected`, `battery`) |
| `power` (`enabled`) | On or off; refused without an adapter |
| `scan` (`enabled`) | Looks for what is near, for 15 seconds |
| `pair`, `connect`, `disconnect`, `forget` (`address`) | One device. One that asks for a code can't be paired yet |

Without an adapter, `present` is false and the screens say that Bluetooth isn't working. There is no SDK module for it: apps have no permission for Bluetooth yet.

## 8. Sound (`azulejo-audiod`)

Defined in `crates/audio/`: volumes, silent mode, where the sound goes, and the volume keys, which it reads by itself from `/dev/input`. Settings (System, Sound), the switch on the panel and the volume panel go through it.

- **Socket:** `/run/azulejo-audio/socket`, for root and the group `wheel` only.
- **State:** `/run/azulejo-audio/state.json`, for everybody. `present` says whether the kernel has a sound card; `keys` goes up by one with each volume key, also when the volume was at its end.
- **Kept:** the volumes and silent mode, in `/var/lib/azulejo-audio/settings.json`.

| Action | Purpose |
| --- | --- |
| `status`, `subscribe` | The state |
| `set-volume` (`stream`: `media`, `ring`, `call`, `alarm`; `level` 0 to 100) | One volume |
| `set-ringer` (`mode`: `normal`, `vibrate`, `silent`) | Alarms ring in all of them |
| `set-route` (`route`), `set-mute` (`muted`), `volume-step` (`direction`) | Where it goes, nothing at all, and as the keys do |

**The phone makes no sound yet** ([AUDIO.md](AUDIO.md)): the image has no sound server, so the volumes are kept and shown, and change nothing that can be heard. Settings says so. Nothing vibrates either, so *vibrate* isn't offered.
