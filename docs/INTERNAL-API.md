# Internal daemon API rules

Rules for how AzulejoOS system daemons (`azulejo-modemd`, `azulejo-power`, `azulejo-shell`, and future daemons such as `azulejo-audio`, `azulejo-system`, and `azulejo-update`) talk to each other.

This is **not** the public app SDK ([SDK.md](SDK.md)). Apps never speak these internal protocols directly : installed apps go through `azulejo-system`, and built-in ones use the SDK.

## 1. One owner per hardware resource

Each piece of hardware or system state has **one owning daemon**. Other daemons never open its device nodes or fight over its sysfs files.

| Resource | Owner | Others must NOT touch |
| --- | --- | --- |
| Modem IPC (`/dev/umts_ipc*`), `rmnet*` links, SIM/calls/SMS | `azulejo-modemd` | Direct `/dev/umts_*` opens, NetworkManager on `rmnet*` |
| Display blanking (`zwlr_output_power_v1`, `bl_power`), touch inhibit, `KEY_POWER`, `systemctl suspend` | `azulejo-power` | `labwc` keybinds, direct `bl_power` writes from apps |
| Start screen, lock screen, tiles, Settings UI | `azulejo-shell` | Drawing lock overlays from other daemons |
| Speaker amplifiers, UCM profiles, call audio routing (planned) | `azulejo-audio` | Direct ALSA mixer writes from `azulejo-modemd` or apps |
| Permissions of installed apps, and who is asking | `azulejo-system` | Giving an installed app any other socket |

## 2. Transport and paths

- **System daemons** (running as `root` or dedicated system users):
  - Runtime directory: `/run/azulejo-<name>/` (created with `0755` for public snapshots or `0750` with a dedicated group for restricted sockets).
  - Control socket: `/run/azulejo-<name>/socket` (`AF_UNIX`, `SOCK_STREAM`).
  - Public read-only state snapshot (when safe to read without a round-trip): `/run/azulejo-<name>/state.json`, updated **atomically** (write to temporary file in the same directory, then `rename`).
- **Session daemons** (running as the owner user inside the Wayland session):
  - Socket under `$XDG_RUNTIME_DIR/azulejo-<name>` (mode `0600`).
- **Never use TCP/UDP loopback ports** for internal daemon IPC. Always use Unix domain sockets so kernel peer credentials (`SO_PEERCRED`) and filesystem permissions enforce who can connect.

## 3. Wire format and framing

- **Request/response sockets (`SOCK_STREAM`):** newline-delimited UTF-8 JSON (`\n` terminated), max 1 MiB per line.
  - Request: `{"action": "<verb>", ...}\n` (optional `"v": 1` when introducing breaking changes).
  - Success reply: `{"ok": true, "result": ...}\n`.
  - Error reply: `{"ok": false, "error": "<plain English reason>"}\n`.
  - Connect only when the request is ready; do not hold idle connections open except on explicit `subscribe` streams.
- **Subscriptions:** sending `{"action": "subscribe"}\n` switches the connection to a server-pushed stream of newline-delimited JSON state snapshots. Clients must tolerate missed intermediate states (every event is a full or self-contained state snapshot, not an irreversible delta).
- **Simple session wake/trigger sockets (`SOCK_DGRAM`):** short plain UTF-8 verbs (e.g. `on`, `off`, `toggle`, `settings`) are allowed only for fire-and-forget local session commands with no structured payload.

## 4. Compatibility and evolution

- **Additive by default:** adding new JSON fields to `state.json` or replies is always backwards-compatible. Readers must ignore unknown fields and provide safe defaults when optional fields are absent.
- **No silent semantic flips:** never change the meaning or unit of an existing field; add a new field name instead, migrate callers, then remove the old one.
- **Explicit errors over guesses:** if a daemon lacks a capability (e.g. `audio` in `azulejo-modemd` while call audio is not wired), return `{"ok": false, "error": "..."}` clearly rather than pretending it succeeded.

## 5. Failure, timeouts, and independence

- **Never block boot or crash-loop on a peer:** every daemon must start cleanly even if another daemon is not running yet, and reconnect with bounded backoff when a peer restarts.
- **Strict I/O timeouts:** every socket read/write between daemons must set a finite timeout (typically 2–10 s; longer only for explicitly slow radio/hardware actions).
- **No cyclic synchronous calls:** daemons must form a clear dependency direction so two daemons can never deadlock waiting on each other:
  - `azulejo-shell` → `azulejo-power`, `azulejo-modemd`, `azulejo-audio`
  - `azulejo-power` → reads `azulejo-modemd` `state.json` (never blocks waiting on modem RPC) and triggers `azulejo-shell lock`
  - `azulejo-modemd` → notifies/requests `azulejo-audio` asynchronously (never blocks on `azulejo-shell`)

## 6. Security and privacy on internal APIs

- **Zero PII in `state.json` or logs:** never place IMEI, IMSI, ICCID, SIM PINs, Wi-Fi passwords, serial numbers, or raw auth tokens in world-readable state files or `Debug` logs.
- **Check caller identity on privileged verbs:** system daemons exposing privileged actions must verify `SO_PEERCRED` (UID/GID) or socket permissions before executing state-changing actions.
- **Wipe secrets in memory:** PINs and passphrases sent over a socket must not be logged, cached on disk, or retained after use.

## 7. Testing contract

Every internal daemon API must support overriding its runtime path via an environment variable (or constructor path) so integration tests run hermetically on any Linux/CI machine against a stand-in socket and temporary `state.json` — with no real hardware required.
