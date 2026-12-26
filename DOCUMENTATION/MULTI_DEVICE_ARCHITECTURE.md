# Multi-Device Architecture — AzulejoOS

> **Strategic Mandate:** AzulejoOS MUST be designed from the beginning as a **multi-device mobile operating system**. The **Pixel 7 Pro (`cheetah`)** is the initial reference device, **NOT** the architectural target or a hardcoded dependency.

---

## 1. Strict Separation of Concerns

All code, configuration, and build artifacts MUST respect the following layer boundaries:

| Layer | Repository Location | Responsibility | Forbidden Content |
|---|---|---|---|
| **Generic OS & Apps** | `shell/`, `apps/`, `crates/azulejo`, `crates/chrome`, `crates/keyboard`, `crates/sandbox`, `crates/system`, `crates/notifications`, `crates/alarms`, `crates/updater`, `crates/web` | UI, SDK, broker, sandbox, app logic, OTA orchestration | Any SoC, board, codename (`cheetah`/`gs201`), firmware filename, or vendor path |
| **Shared Hardware Interfaces** | `crates/modem/src/service.rs`, `crates/audio/`, `crates/bluetooth/`, `crates/sensors/`, `crates/power/` | Stable UNIX socket protocols (`SO_PEERCRED` + JSON) and Rust traits for each hardware domain | Hardcoded sysfs paths or modem protocols leaked to callers |
| **Hardware-Specific Backends** | e.g., `crates/modem/src/shannon/`, future `qmi/` / `at/`, kernel HAL adapters | Protocol- or driver-specific implementations behind shared traits | Direct coupling to `shell/` or `apps/` |
| **Device Profiles & Config** | `device/<codename>/` (installed to `/etc/azulejo/device.conf`) | Board metadata, kernel/DTB selection, firmware manifest, display/touch/audio/power tuning, recovery boot format | Duplicated OS services or apps |
| **Firmware & Proprietary Blobs** | Extracted on-device (`recovery/vendor/`) or provisioned per device — **NEVER committed to Git** | Wi-Fi/BT/modem/DSP firmware | Any committed binary blobs or calibration partitions |
| **Kernel, Drivers & Device Trees** | External kernel repo (`luisbaker/linux-azulejo`) + `.github/workflows/{kernel,driver}.yml` | SoC drivers, DTS/DTBO, boot images | User-space OS logic |

### Current Multi-Device Violations Confirmed in Audit (`d99d782`)
These existing hardcodes MUST be moved into `device/cheetah/` (`TSK-020`):
1. `system/files/units/azulejo-firmware.service` hardcodes `brcmfmac4389c1-pcie.google,gs201-cheetah.bin`.
2. `system/files/units/azulejo-firstboot.service` and `azulejo-modem.service` still reference `/etc/omamobile/*`.
3. `recovery/` currently assumes `init_boot` + external `boot`/`vendor_boot`/`vendor_kernel_boot`/`dtbo` images (Pixel 7+ layout).

---

## 2. Stable Hardware Abstractions (10 Domains)

Every hardware capability MUST expose a device-agnostic interface so `shell/` and `apps/` never assume identical hardware across phones:

| # | Domain | Stable AzulejoOS Interface | Expected Device/Backend Implementations |
|---|---|---|---|
| 1 | **Display & Touch** | Wayland (`labwc`) + DRM/KMS + `libinput` | Device profile supplies resolution, DPI scale, safe areas/cutouts, refresh rate, panel blanking |
| 2 | **Audio** | `azulejo-audiod` (PipeWire + ALSA UCM) | Device-specific ALSA UCM profiles (earpiece, speaker, mic, call voice routing, BT HFP/A2DP) |
| 3 | **Camera** | `libcamera` / V4L2 abstraction | Per-SoC ISP pipeline + sensor tuning files; graceful degradation when capabilities differ |
| 4 | **Sensors** | `azulejo-sensord` (IIO / input) | Accelerometer, gyroscope, proximity, ambient light mappings per device |
| 5 | **Location & GNSS** | Location daemon + `Permission::Position` in broker | Modem-integrated GNSS, dedicated GNSS chip, or NMEA/QMI backend |
| 6 | **Cellular Modem** | `azulejo-modemd` (`service.rs` UNIX socket + `state.json`) | Pluggable radio backends: `shannon/` (Pixel 7/8/9), future `qmi/`/`mbim/` (Qualcomm), `at/` |
| 7 | **Wi-Fi & Bluetooth** | NetworkManager + `azulejo-btd` (BlueZ) | Device firmware extraction + regulatory/interface naming via `device.conf` |
| 8 | **USB & Charging** | `azulejo-power` + USB gadget config (`configfs`) | Per-device `power_supply` sysfs paths, fast-charge limits, USB role switching |
| 9 | **Battery & Thermal** | `azulejo-power` (`s2idle` / suspend + thermal zones) | Per-device `thermal_zone` policies, CPU/GPU frequency governors, wake-source allowlists |
| 10 | **Hardware Keys & Haptics** | `libinput` (`KEY_POWER`, `KEY_VOLUME*`) + `ff-memless`/haptics | Per-device key mappings and vibration actuator intensity calibration |

---

## 3. Standardized Device Profile Contract (`device/<codename>/`)

Every supported smartphone MUST define a self-contained directory under `device/<codename>/` containing:
- `README.md` — Port notes, hardware quirks, flashing & recovery steps.
- `device.conf` — Machine-readable profile consumed by `system/` and `recovery/`:
  - **Identity:** Manufacturer, model, codename, SoC, CPU architecture (`aarch64`, etc.).
  - **Kernel & Boot:** Kernel source/version, bootloader requirements, boot-image format (`boot`, `init_boot`, `vendor_boot`, `dtbo`, or UEFI/fastboot), device tree (`dtb`/`dtbo`).
  - **Drivers & Firmware:** Required kernel modules and firmware extraction manifest (no blobs committed).
  - **Subsystems:** Display/touch parameters, modem backend type, audio UCM profile, camera/sensor capabilities, power/suspend/thermal configuration.
  - **Lifecycle:** Known hardware limitations, build, installation, recovery, and OTA update procedures.

---

## 4. Target-Selectable Build Architecture

The build pipeline MUST select a target device without modifying shared OS code:

```sh
# Conceptual build contract (aligned with system/ and .github/workflows/system.yml)
build-azulejo --device <device-codename>
```

- **Shared artifacts:** Compiled once per architecture (`aarch64`): `azulejo-shell`, 16 `apps/*`, `crates/*` daemons, shared base rootfs.
- **Device-specific artifacts:** Built per `<codename>` from `device/<codename>/`: kernel/DTBO, boot/recovery images, ALSA UCM, `device.conf`, and device firmware extractor rules.

---

## 5. Hardware Compatibility Matrix

### Support Levels (Strict Definitions)
- **`experimental`**: Boots or partially initializes; major subsystems broken or untested.
- **`partial`**: Boots to `azulejo-shell` with core UI/connectivity working; key mobile capabilities still missing or unverified.
- **`supported`**: Daily-driver core works (calls with audio, SMS, data, Wi-Fi, BT, audio, charging, suspend, recovery, OTA), with minor non-blocking gaps documented.
- **`fully validated`**: Every required subsystem verified on physical hardware across 72h field tests, security checks, and OTA rollback with zero P0/P1 blockers.

> **Rule:** Never mark a device as `supported` or `fully validated` based solely on a successful boot or PC simulation.

### Current Device Matrix (Audited at `d99d782`)

| Device (Codename) | SoC / Arch | Overall Level | Boot | Display & Touch | Audio | Wi-Fi | BT | Cellular | GNSS | Camera | Sensors | Battery & Charging | Suspend / Resume | Thermal | Security | OTA | Recovery |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **Google Pixel 7 Pro (`cheetah`)** | Google Tensor G2 (`gs201`, `aarch64`) | **`partial`** | Verified | Verified | Partial (no call voice) | Verified | Partial | Partial (5G NSA data + SMS; no call audio, no 112) | Unverified (`9419f8f` on `main`) | Partial (ISP unverified) | Partial | Partial | In progress (`s2idle`) | Partial | Partial (unencrypted `data`, unsandboxed browser) | Partial (no Ed25519 / rollback) | Partial (USB verified; 1-system GPT PC-only) |

---

## 6. Mandatory Multi-Device Development Rules

1. **Never hardcode Pixel 7 Pro (`cheetah`/`gs201`) assumptions** into generic crates, systemd units, `shell/`, or `apps/`.
2. **Never duplicate the OS** per device; isolate differences strictly inside `device/<codename>/` and backend modules.
3. **Never assume identical drivers or firmware** across devices, even within the same vendor or SoC family.
4. **Document every hardware dependency** and license/attribution obligation (`NOTICE`).
5. **Prevent regressions:** Any change to shared hardware abstractions MUST be validated against existing supported devices.
6. **One coherent platform:** Build one AzulejoOS with multiple cleanly supported hardware targets — never unrelated device forks.
