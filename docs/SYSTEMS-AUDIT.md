# Deep systems engineering audit

*Low-level architecture, security boundary, lifecycle, and reliability audit of `main` (`d99d782`, 26 December 2026).*

While [SYSTEM-GAPS.md](SYSTEM-GAPS.md) maps feature parity, this document audits **how the running Linux system actually behaves under real failure modes, hostile inputs, memory pressure, sleep cycles, and multi-device builds**.

---

## 1. What is already architecturally strong

- **Real Linux app sandbox (`crates/sandbox`):** combines `bubblewrap`, `Landlock` (`Scope::AbstractUnixSocket | Scope::Signal`, hard requirement), `seccomp` BPF (`filter.rs`), Wayland `wp-security-context` (`screen.rs`), `close_range(CLOEXEC)`, and `memfd` synthetic identity files.
- **Strict broker protocol (`crates/system`):** separates `owner` from per-run sandbox sockets (`run/N/socket`), tracks app lifetimes with `pidfd`, enforces `#[serde(deny_unknown_fields)]`, and rejects forged caller identity fields.
- **Sans-I/O state machines:** `crates/modem`, `crates/power`, `crates/audio`, `crates/sensors`, `crates/alarms`, `crates/notifications`, `crates/bluetooth`, and `crates/updater` keep protocol/policy logic separable from Linux I/O.

---

## 2. Critical low-level systems findings (ordered by risk)

### Finding 1 — Root daemons have zero systemd hardening and infinite 1-second crash loops
**Evidence:** `system/files/units/azulejo-{modemd,audiod,sensord,alarmd,notifyd,btd,updated}.service` all run as full `root` with `StartLimitIntervalSec=0`, `Restart=on-failure`, `RestartSec=1`, and **no** sandboxing directives (`NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, `CapabilityBoundingSet`, `RestrictNamespaces`, `MemoryMax`).

**Impact:**
- `azulejo-notifyd` parses untrusted strings from sandboxed apps; `azulejo-btd` parses untrusted over-the-air Bluetooth metadata. Running them as unrestricted `root` turns any parser or dependency bug into full device compromise.
- A persistent fault causes a 1 Hz restart loop forever, pinning the CPU awake and draining the battery in hours.

**Fix:**
1. Move `azulejo-notifyd` and `azulejo-btd` (and wherever possible `audiod`/`sensord`/`alarmd`) to dedicated unprivileged system users or `DynamicUser=yes` with minimal `SupplementaryGroups=` (`audio`, `input`, `video`) and `CapabilityBoundingSet=`.
2. Add `NoNewPrivileges=yes`, `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`, `ProtectKernelModules=yes`, `MemoryMax=`, and bounded restart backoff (`RestartSteps=` / `RestartMaxDelaySec=30s`) to every unit.

---

### Finding 2 — Built-in high-risk apps (especially `apps/browser`) run unsandboxed as the owner
**Evidence:** `crates/sandbox` isolates third-party installed apps (`packages::outside`), while all 16 built-in apps — including `apps/browser` (`crates/web`, executing untrusted internet JavaScript/HTML/images) and `apps/photos` / `apps/files` — run directly as the owner user with access to `~/.config`, `~/.local/share`, `/run/azulejo-modem/socket`, and `azulejo-system`'s `owner` socket.

**Impact:** Any web-engine vulnerability in `apps/browser` immediately compromises the entire user session and can talk to `azulejo-system/owner` to grant itself any permission.

**Fix:**
1. Run `apps/browser` (and ideally every built-in app with untrusted input: `photos`, `files`, `messages`, `music`, `maps`) through `crates/sandbox` using the exact same broker path as third-party apps.
2. Never leave `azulejo-system/owner` reachable by any app process (only `azulejo-shell` and `azulejo-sandbox`).

---

### Finding 3 — No `cgroup v2` process isolation, background freezer, or mobile OOM killer
**Evidence:** `azulejo-session@.service` runs `labwc`, `azulejo-shell`, `azulejo-chrome`, `azulejo-keyboard`, `azulejo-system`, `azulejo-power`, and every opened app inside one flat user session cgroup.

**Impact:**
- Under memory pressure (e.g. a heavy web page or large photo album), the kernel OOM killer can terminate `labwc` or `azulejo-shell`, wiping out the entire session.
- Background apps are never frozen (`cgroup.freeze`), so timers and animations keep waking the CPU and burning battery.

**Fix:**
1. Launch each app in its own transient systemd user scope (`app-azulejo-<id>-<run>.scope`) with `MemoryHigh=` / `MemoryMax=` and `OOMScoreAdjust` higher than `labwc`/`azulejo-shell` (`OOMScoreAdjust=-500` for compositor and shell).
2. Freeze background app scopes via `cgroup.freeze` after a short grace period (unless holding an active brokered `audio`/`call`/`wakelock` lease).
3. Add a small Rust OOM watcher (`psi` `/proc/pressure/memory`) that gracefully closes the oldest frozen background app before the kernel OOM killer fires.

---

### Finding 4 — Root-daemon vs session-user socket permission & `SO_PEERCRED` boundary is inconsistent
**Evidence:** `azulejo-alarmd`, `azulejo-audiod`, `azulejo-sensord`, and `azulejo-updated` run as `root` without uniform `RuntimeDirectory=` / group ownership, while `azulejo-system` and `azulejo-shell` run as the owner user (`uid >= 1000`).

**Impact:** Either privileged root daemons refuse `azulejo-system` (`peer_uid != 0`), or world-writable sockets let any unsandboxed process spoof system commands.

**Fix:**
- Standardize one system group (e.g. `azulejo-ipc` or `wheel`) with `RuntimeDirectoryMode=0750` and socket mode `0660` for root daemons.
- Enforce `SO_PEERCRED` checks in every daemon: privileged verbs allowed only for `root` or the session broker/shell UID; unprivileged read-only state stays in atomic `0644` `state.json`.

---

### Finding 5 — Voice-call audio & suspend coordination are still uncoupled
**Evidence:**
- `crates/modem/src/service.rs:282,367` still returns `"Calls have no sound yet"`.
- `azulejo-audiod`, `azulejo-sensord`, and `azulejo-power` independently poll `/run/azulejo-modem/state.json` on timers.

**Impact:**
- Calls cannot carry two-way audio yet (AoC ↔ S5300 voice path not wired to `azulejo-modemd` `audio` action).
- Polling introduces latency on incoming rings, proximity ear-blanking, and pre-suspend handshakes.

**Fix:**
1. Wire `azulejo-modemd` `audio` action to `azulejo-audiod` (switch to `Voice Call`, open AoC↔modem voice path, handle mute/earpiece/speaker/Bluetooth).
2. Replace polling with `subscribe` streams on `/run/azulejo-modem/socket` inside `azulejo-audiod`, `azulejo-sensord`, and `azulejo-power` (with bounded reconnect backoff) so ring/proximity/call-end react in milliseconds instead of 1-second poll ticks.
3. Add an explicit pre-suspend / post-resume handshake so `azulejo-alarmd` programs RTC wake, `azulejo-audiod` pauses cleanly, and `azulejo-modemd` verifies link/bearer health on wake.

---

### Finding 6 — Multi-device boot leaks Pixel 7 Pro filenames and `omamobile` paths
**Evidence:**
- `system/files/units/azulejo-firmware.service` hardcodes `ConditionPathExists=|!/usr/lib/firmware/brcm/brcmfmac4389c1-pcie.google,gs201-cheetah.bin` and `Before=omamobile-wifi.service ... omamobile-aoc.service omamobile-speaker-protection.service`.
- `azulejo-firstboot.service` and `recovery/` still use `/etc/omamobile/firstboot.conf`.
- `azulejo-modem.service` still uses `/etc/omamobile/modem-nv.sha256` and `/var/lib/omamobile-vendor/modem/props.conf`.

**Impact:** Any second phone port (`device/<codename>/`) will trigger or skip `azulejo-firmware` incorrectly and inherit Pixel-specific unit names.

**Fix:**
- Drive firmware extraction and readiness markers from a device-neutral sentinel (`/var/lib/azulejo/firmware.done` + `/usr/share/azulejo/device/device.json`).
- Migrate `/etc/omamobile/*` → `/etc/azulejo/*` in one synchronized commit across `recovery/` and `system/`, then absorb remaining `base/packages/omamobile-*` units ([OURS.md](OURS.md)).

---

### Finding 7 — Security & OTA chain are not closed end-to-end yet
**Evidence:**
- Storage is unencrypted ext4; wrong-PIN retry backoff lives in memory/filesystem and resets on reboot.
- `azulejo-updated` has a verified state machine, but no `azulejo-boot-confirm.service` calls `confirm-boot` after a healthy session boot, and `recovery/` does not yet read A/B rollback markers from `azulejo-updated`.
- `azulejo-debug.socket` allows root SSH over `usb0` regardless of lock state when `authorized_keys` exists.

**Fix:**
1. Add `azulejo-boot-confirm.service` that calls `azulejo-updated confirm-boot` only after `azulejo-shell`, `azulejo-modemd`, and `azulejo-power` stay healthy for 30 s.
2. Implement LUKS2 / `fscrypt` user-data encryption unlocked at the lock screen, with security-chip-backed key derivation and persistent wrong-PIN rate limiting.
3. Require a build-time flag for `azulejo-debug.socket` so release images never ship root SSH over USB.

---

### Finding 8 — Session resilience and observability
**Evidence:** If `azulejo-shell` crashes 5 times in `azulejo-desktop`, the whole `labwc` compositor exits and kills all user apps; there is no structured crash/battery/memory telemetry.

**Fix:**
- Keep `labwc` alive and show a minimal safe-mode recovery prompt if `azulejo-shell` crash-loops.
- Add lightweight local journald-backed crash capture and per-scope `cgroup` CPU/memory/network counters for Settings → Battery & Storage.
