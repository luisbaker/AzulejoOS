# AzulejoOS — System Architecture

> **Source of Truth:** Inspected repository at `d99d782`.

## 1. High-Level Architecture

AzulejoOS is a Linux-based mobile operating system written in **Rust + Slint**, running on a Wayland compositor (`labwc`) with `systemd` managing hardware daemons over UNIX domain sockets (`SO_PEERCRED` + newline-delimited JSON).

```mermaid
flowchart TB
    subgraph HW["Hardware & Kernel Layer (ARM64 — Pixel 7 Pro / Multi-Device Target)"]
        K["Linux Kernel (DRM/KMS, Input, V4L2, ALSA/AoC, Shannon S5300 /dev/umts_ipc*, BT, Wi-Fi)"]
    end

    subgraph SYS["System Daemons (systemd — Currently Root, Unhardened)"]
        MODEM["azulejo-modemd<br/>/run/azulejo-modem/{socket,state.json}"]
        AUDIO["azulejo-audiod<br/>PipeWire / ALSA"]
        BT["azulejo-btd<br/>Bluetooth"]
        SENS["azulejo-sensord<br/>Brightness / Orientation / Proximity"]
        ALARM["azulejo-alarmd<br/>RTC Alarms"]
        NOTIF["azulejo-notifyd<br/>Notifications"]
        UPD["azulejo-updated<br/>OTA Updater"]
        DBG["azulejo-debug.socket<br/>USB SSH (172.16.42.1:2222)"]
    end

    subgraph SESS["User Session (azulejo-session@.service)"]
        COMP["Wayland Compositor (labwc)"]
        SHELL["azulejo-shell (Slint)<br/>Home, Live Tiles, App List, LockScreen, Settings, SIM PIN"]
        BROKER["crates/system Broker<br/>SO_PEERCRED JSON-line IPC"]
        SBX["crates/sandbox<br/>bwrap + Landlock + seccomp + wp-security-context"]
    end

    subgraph APPS["Applications"]
        BUILTIN["16 Built-in Apps (Unsandboxed today!)<br/>phone, messages, contacts, browser, camera, photos,<br/>files, clock, calendar, notes, calculator, weather,<br/>music, tasks, recorder, maps"]
        THIRD["Third-Party Apps (Sandboxed via crates/sandbox)"]
    end

    subgraph REC["Autonomous Boot Recovery (init_boot)"]
        RECO["azulejo-recovery (musl + Slint DRM)<br/>USB Web Installer (172.16.42.1), Wi-Fi OTA, Repair, Radio Backup"]
    end

    K --> SYS
    SYS --> SHELL
    SYS --> BROKER
    COMP --> SHELL
    SHELL --> BUILTIN
    SHELL --> SBX --> THIRD
    THIRD --> BROKER
    BUILTIN -->|"Direct SDK / sockets & XDG files"| SYS
    BUILTIN -->|"Live Tiles ($XDG_STATE_HOME)"| SHELL
```

---

## 2. Boot & Session Flow

1. **Bootloader → `init_boot`:** If Volume Up is held or no valid system exists, `azulejo-recovery` starts directly on DRM framebuffer with touch + hardware keys.
2. **Normal Boot (`systemd`):**
   - `azulejo-splash.service` renders the boot splash (`crates/splash`).
   - `azulejo-firstboot.service`, `azulejo-firmware.service`, and `azulejo-modem.service` initialize device firmware and modem bring-up *(currently still containing Pixel 7 Pro / `/etc/omamobile/*` references — see `TECHNICAL_DEBT.md`)*.
   - Hardware daemons start: `azulejo-modemd`, `azulejo-audiod`, `azulejo-btd`, `azulejo-sensord`, `azulejo-alarmd`, `azulejo-notifyd`, `azulejo-updated`.
   - `azulejo-session@.service` launches `labwc` + `azulejo-shell`.
3. **Critical Architectural Weakness:** `azulejo-shell` and `labwc` are tightly coupled in the session lifecycle; a crash in `azulejo-shell` tears down the Wayland compositor and every open application (`FND-007`).

---

## 3. IPC, Permissions & Sandbox Boundaries

### 3.1. Sandbox (`crates/sandbox`)
- Uses `bubblewrap` (mount/PID/IPC/UTS namespaces), **Landlock** (hard requirement, including `Scope::AbstractUnixSocket | Scope::Signal`), **seccomp** BPF syscall filtering, Wayland `wp-security-context`, `close_range(CLOEXEC)`, and `memfd`.
- **Current Enforcement Boundary:** Only third-party apps (`packages::outside`) are launched inside `crates/sandbox`. All 16 built-in apps — **including `apps/browser`** — run unsandboxed as the owner user (`SEC-002`).

### 3.2. Broker (`crates/system/src/broker.rs`)
- Listens on a UNIX domain socket, identifies the calling process via `SO_PEERCRED`, checks declared permissions in `azulejo.json`, and serves newline-delimited JSON requests.
- **Served today (6):** `contacts` (read-only), `calendar` (read-only via direct read of `azulejo.calendar/events.json`), `notify`, `tile`, `home`, `search`.
- **Declared in `crates/azulejo/src/permissions.rs` but NOT served (`served() == false`) (5):** `Calls`, `Texts`, `Position`, `Alarms`, `Background`.
- **Missing system portals:** Scoped File/Photo Picker (`SCM_RIGHTS`), Share Sheet, Clipboard manager, Keystore, Audio Focus / MediaSession, and `open_app()` dispatch inside sandbox.

---

## 4. Storage & Persistence Architecture

- **No central SQL database:** All apps store data as atomic JSON files (`azulejo::paths::write_atomic`) under `$XDG_DATA_HOME/<app_id>/` (e.g., `weather.json`, `library.json`, `tasks.json`, `recordings.json`, `places.json`, `offline.json`, `events.json`).
- **Live Tiles:** Written via `azulejo::Tile` to `$XDG_STATE_HOME` / broker and rendered by `azulejo-shell`.
- **Key-Value Settings:** `azulejo::Storage::open("<app_id>")`.
- **Media:** Shared user folders (`~/Pictures`, `~/Music`, `~/Documents`).
- **Encryption:** None today (`data` partition is plain `ext4`, documented in `recovery/README.md`).

---

## 5. Process & Memory Management

- **No `cgroup v2` per-app isolation:** All apps run in the single user session cgroup.
- **No App Freezer:** Background apps keep consuming CPU/RAM until manually closed.
- **No Mobile OOM Killer:** Under memory pressure, the Linux kernel OOM killer can terminate `labwc` or `azulejo-shell` instead of background apps.
