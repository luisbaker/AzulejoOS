# System services and IPC contracts

Apps and the shell talk to system hardware only through our own daemons and the Rust SDK (`crates/azulejo`). Never add a second side-channel into hardware or private device nodes from an app.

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
- `data` — mobile data settings (`on`, `abroad`, `sim`).
- `calls` — active/ringing/waiting calls.

### Main actions

| Action | Purpose |
| --- | --- |
| `status` | Return the full current state |
| `subscribe` | Stream state updates as JSON lines |
| `radio` | Turn radio on/off (`on: bool`) |
| `data` / `data_sim` | Toggle mobile data or choose the data SIM |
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

- **CLI control:** `azulejo-shell home`, `azulejo-shell lock`, `azulejo-shell search` notify the running shell process.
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
