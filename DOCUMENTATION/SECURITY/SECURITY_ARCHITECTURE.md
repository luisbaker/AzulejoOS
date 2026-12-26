# Target Security Architecture Blueprint — AzulejoOS

> **Purpose:** Defines **how AzulejoOS security will work end-to-end** (from power-on to running apps, IPC, privacy indicators, and OTA updates), complementing [SECURITY_AUDIT.md](SECURITY_AUDIT.md) (current gaps) and [THREAT_MODEL.md](THREAT_MODEL.md).

---

## 1. End-to-End Security Architecture Diagram

```mermaid
flowchart TB
    subgraph BOOT["1. Boot & Storage Layer"]
        BL["Bootloader + init_boot Recovery<br/>(Ed25519 verified images, read-only radio NV)"]
        SYSFS["Read-Only system Partition (ext4 / verity)"]
        DATAFS["Encrypted data Partition (fscrypt v2)<br/>Direct-Boot metadata vs. PIN-wrapped CE keys"]
        HSM["Hardware Security Chip (Titan M2 / TPM)<br/>Persistent PIN retry counter & key weaving"]
    end

    subgraph DAEMONS["2. Hardened System Daemons (systemd)"]
        D1["Dedicated Non-Root Users<br/>NoNewPrivileges, ProtectSystem=strict,<br/>Minimal CapabilityBoundingSet, MemoryMax"]
        DBG["azulejo-debug.socket (USB SSH)<br/>Disabled by default; requires unlocked screen + toggle"]
    end

    subgraph SESSION["3. Graphical Session & Broker"]
        COMP["Wayland Compositor (labwc)<br/>Isolated from shell crashes; wp-security-context"]
        SHELL["azulejo-shell<br/>LockScreen, Permission Prompts, Privacy Dots (Mic/Cam/GPS),<br/>File/Photo Picker UI, Share Sheet UI"]
        BROKER["crates/system Broker (SO_PEERCRED)<br/>Checks azulejo.json + user grants; dispatches SCM_RIGHTS FDs"]
        CGRP["cgroup v2 Manager<br/>Per-app scopes + App Freezer + Mobile OOM Killer"]
    end

    subgraph APPS["4. Sandboxed Applications (ALL Apps — Built-in, Browser, PWAs, Third-Party)"]
        SBX["crates/sandbox<br/>bubblewrap namespaces + Landlock (AbstractUnixSocket|Signal)<br/>+ seccomp BPF + close_range(CLOEXEC)"]
        APP["App Process<br/>Only sees its own $XDG_DATA_HOME/<app_id> + Broker socket"]
    end

    BL --> SYSFS
    BL --> DATAFS
    HSM --> DATAFS
    SYSFS --> DAEMONS
    DAEMONS --> SESSION
    COMP --> SHELL
    SHELL <--> BROKER
    CGRP --> SBX
    BROKER <-->|"JSON-line + SCM_RIGHTS"| APP
    SBX --> APP
```

---

## 2. How Each Security Layer Works (Step-by-Step Flows)

### Flow A — Boot, Direct Boot & `fscrypt` v2 Unlock (`ADR-001`)
1. **Power-On:** Device boots `system` (read-only) and mounts `data`.
2. **Before First Unlock (BFU / Direct Boot):**
   - Only non-sensitive system state (alarm schedules, emergency dialer, LockScreen wallpaper/clock) is readable.
   - All user personal directories (`$HOME`, SMS, contacts, call history, photos, recordings, browser profiles) remain encrypted with **`fscrypt` v2** keys.
   - RTC alarms ring and emergency calls (`112`/`911`) work even after an overnight reboot.
   - `azulejo-debug.socket` (USB SSH) is strictly blocked while locked.
3. **User Enters PIN on LockScreen:**
   - Retry counter is persisted and rate-limited by the hardware security chip (Titan M2 where available) so rebooting cannot reset brute-force backoff.
   - Successful PIN unwraps the `fscrypt` v2 master key into the kernel keyring, making user data readable for the session.

### Flow B — Launching Any App Inside `crates/sandbox` (`SEC-002`)
Every app — **built-in apps, `apps/browser`, pinned PWAs, and third-party apps** — follows the exact same launch path:
1. `azulejo-shell` asks `crates/system` to launch `<app_id>`.
2. `crates/system` creates a dedicated **`cgroup v2` scope** for `<app_id>` (enabling App Freezer & Mobile OOM protection).
3. `labwc` mints a per-app **`wp-security-context`** Wayland socket so the app cannot sniff other apps' input or surfaces.
4. `crates/sandbox` spawns the process inside **`bubblewrap`** + mandatory **`Landlock`** (`Scope::AbstractUnixSocket | Scope::Signal`) + **`seccomp` BPF** + `close_range(CLOEXEC)`.
5. Inside the sandbox, the app can **only** access:
   - Read-only system libraries & its own bundle;
   - Read-write to its own private `$XDG_DATA_HOME/<app_id>/`;
   - Its dedicated Wayland socket and the **`crates/system` Broker socket** (never `azulejo-system/owner`, never `~/`, never raw `/dev/umts_*`).

### Flow C — Permissions, Broker & `SCM_RIGHTS` Portals (`ADR-004`)
1. When an app requests a protected resource (Contacts, Calendar, Calls, Texts, Position, Alarms, Background, Notifications), the Broker identifies the caller via kernel **`SO_PEERCRED`** (unforgeable PID/UID/app-id) and checks both `azulejo.json` and the user's runtime grant.
2. If not yet granted, `azulejo-shell` displays a system-controlled permission prompt (the app cannot spoof or auto-click it).
3. **Files & Photos:** Instead of granting blanket `~/` access, the app calls the Broker's **File/Photo Picker**. `azulejo-shell` opens the picker UI, the user selects specific file(s), and the Broker passes **only those file descriptors** over the UNIX socket via **`SCM_RIGHTS`**.
4. **Hardware Privacy Indicators:** Whenever `azulejo-audiod`, camera, or GNSS opens an active stream for any app, `azulejo-shell` immediately displays a colored **StatusBar privacy dot** (mic / camera / location).

### Flow D — Hardened System Daemons (`SEC-003`)
- `azulejo-{modemd,audiod,btd,sensord,alarmd,notifyd,updated}` run under dedicated non-root system users with `NoNewPrivileges=yes`, `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`, minimal `CapabilityBoundingSet`, `RestrictAddressFamilies`, and `MemoryMax`.
- Each daemon exposes **one door** (UNIX socket) and redacts all PII (phone numbers, SSIDs, MACs, IMEI/IMSI/ICCID) from `journald` logs.

### Flow E — Signed OTA Updates & Automatic Rollback (`TSK-018`, `TSK-022`)
1. `azulejo-updated` fetches `manifest.json` + `manifest.json.sig` (see [BACKEND_SERVICES.md](../BACKEND_SERVICES.md)).
2. Verifies the **Ed25519 signature** against the public key pinned in the read-only OS image; rejects unsigned or tampered manifests.
3. Downloads the image, verifies SHA-256, stages the update, and marks the new boot as *pending confirmation*.
4. On next boot, `azulejo-boot-confirm.service` confirms a healthy boot only after `systemd` + `labwc` + `azulejo-shell` come up cleanly; if boot fails, `recovery/` automatically rolls back without requiring a USB cable.
