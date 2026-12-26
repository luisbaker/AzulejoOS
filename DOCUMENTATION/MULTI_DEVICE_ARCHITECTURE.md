# Multi-Device Architecture — AzulejoOS

> **Strategic Mandate:** AzulejoOS MUST be designed from the beginning as a **multi-device mobile operating system**. The **Pixel 7 Pro (`cheetah`)** is the initial reference device, **NOT** the architectural target or a hardcoded dependency.

The [AOSP architecture comparison](AOSP_ARCHITECTURE_COMPARISON.md) maps the current code and verification evidence to staged implementation and device tests.

---

## 1. Strict Separation of Concerns

All code, configuration, and build artifacts MUST respect the following layer boundaries:

| Layer | Repository Location | Responsibility | Forbidden Content |
|---|---|---|---|
| **Generic OS & Apps** | `shell/`, `apps/`, `crates/azulejo`, `crates/chrome`, `crates/keyboard`, `crates/sandbox`, `crates/system`, `crates/notifications`, `crates/alarms`, `crates/updater`, `crates/web` | UI, SDK, broker, sandbox, app logic, OTA orchestration | Any SoC, board, codename (`cheetah`/`gs201`), firmware filename, or vendor path |
| **Shared Hardware Interfaces** | `crates/modem/src/service.rs`, `crates/audio/`, `crates/bluetooth/`, `crates/sensors/`, `crates/power/` | Stable UNIX socket protocols (`SO_PEERCRED` + JSON) and Rust traits for each hardware domain | Hardcoded sysfs paths or modem protocols leaked to callers |
| **Hardware-Specific Backends** | e.g., `crates/modem/src/shannon/`, future `qmi/` / `at/`, kernel HAL adapters | Protocol- or driver-specific implementations behind shared traits | Direct coupling to `shell/` or `apps/` |
| **Device Profiles & Config** | [`device/<codename>/`](../device/) | Board metadata and device tuning. The target build will also use this layer to select kernel, boot, recovery, and firmware inputs. | Duplicated OS services or apps |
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
| 6 | **Cellular Modem** | `azulejo-modemd` ([service and socket](../crates/modem/src/service.rs), [`Modem` trait](../crates/modem/src/modem.rs)) | Shannon is the current backend. Add a QMI, MBIM, or AT backend where the actual modem and kernel driver support it. |
| 7 | **Wi-Fi & Bluetooth** | NetworkManager + `azulejo-btd` (BlueZ) | Device firmware extraction + regulatory/interface naming via `device.conf` |
| 8 | **USB & Charging** | `azulejo-power` + USB gadget config (`configfs`) | Per-device `power_supply` sysfs paths, fast-charge limits, USB role switching |
| 9 | **Battery & Thermal** | `azulejo-power` (`s2idle` / suspend + thermal zones) | Per-device `thermal_zone` policies, CPU/GPU frequency governors, wake-source allowlists |
| 10 | **Hardware Keys & Haptics** | `libinput` (`KEY_POWER`, `KEY_VOLUME*`) + `ff-memless`/haptics | Per-device key mappings and vibration actuator intensity calibration |

---

## 3. Device integration contract (`device/<codename>/`)

Today, [`device.json`](../device/cheetah/device.json) records identity, the device-tree compatibility string, shell sizing, the device package and the audio profile filename. [The image builder](../system/build) checks the selected device profile against the kernel artifact, installs its device and audio inputs, and names the image after the target. The [system workflow](../.github/workflows/system.yml) still supplies packages and a kernel for the Pixel 7 Pro. The rest of the table describes the planned build contract.

| Profile area | What a port supplies | What stays shared |
| --- | --- | --- |
| Identity and boot | Device-tree match, CPU architecture, kernel and module set, device tree and overlays, boot image format and recovery layout. | Image assembly and recovery orchestration. Select the device and check image compatibility before offering installation. |
| Display and GPU | Kernel DRM/KMS driver and device tree, matching Mesa driver and any device firmware, panel mode, scale and orientation. | Apps use the SDK and Wayland. The compositor uses DRM/KMS for display output and the graphics driver for rendering. |
| Modem | Kernel transport and a backend that implements the `Modem` trait. Record supported capabilities and SIM slots based on what the hardware exposes. | The modem service socket, app-facing state and telephony UI. A backend is selected by the available hardware transport. |
| Other hardware | Audio routing profile, touch and input settings, sensor and camera capabilities, power paths and wake sources. | Existing subsystem interfaces. Callers handle missing capabilities explicitly. |
| Validation and firmware | Port notes, runtime test results and where the device can obtain its own permitted firmware. | Build checks, boot tests, firmware handling rules and release reporting. |

Keep the profile declarative. Reuse a backend when two devices expose the same protocol, and keep board-specific calibration and wiring in the device integration layer. As a port grows, record the exact paths and driver requirements in its `README.md`. Follow the [porting sequence](../docs/PORTING.md) to verify each layer.

The [service ownership guide](../docs/SERVICES.md#service-ownership-and-boot) explains which boot units, system daemons, and owner-session programs consume those inputs.

---

## 4. Target-selectable builds

The planned build flow resolves the device profile first, selects its kernel and recovery inputs, then combines them with the shared userspace. A new target can use existing kernel drivers and backend implementations wherever its hardware exposes the same interfaces.

- **Shared artifacts:** Compiled once per architecture (`aarch64`): `azulejo-shell`, 16 `apps/*`, `crates/*` daemons, shared base rootfs.
- **Device-specific artifacts:** Kernel configuration and modules, device tree and overlays, boot and recovery images, audio routing, and firmware extraction rules. Name published images by target and include checksums and the package list.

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
