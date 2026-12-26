---
name: azulejo-multi-device
description: Enforce AzulejoOS multi-device architecture, strict hardware abstraction boundaries, device/<codename>/ profiles, zero Pixel 7 Pro or Omamobile hardcodes, and accurate Hardware Compatibility Matrix tracking.
---

# AzulejoOS Multi-Device Architecture Skill

Use this skill whenever touching `system/`, `device/`, `recovery/`, `crates/modem/`, `crates/audio/`, `crates/power/`, `crates/sensors/`, or adding support for a new smartphone.

## Reference Context
Read `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md`, `docs/PORTING.md`, and `docs/OURS.md`.

## Non-Negotiable Rules
1. **Pixel 7 Pro (`cheetah`) is a reference device, NOT the architecture.** Never hardcode `cheetah`, `gs201`, or board-specific firmware filenames inside `shell/`, `apps/`, generic `crates/`, or generic `system/files/units/`.
2. **Zero New Omamobile Dependencies:** Never introduce `omamobile-*` packages, `/etc/omamobile/*` paths, or downloads from Omamobile. Use `azulejo-*`, `/etc/azulejo/`, `/run/azulejo-*`, and `device/<codename>/`. Standard Linux OSS (`systemd`, Mesa, NetworkManager, PipeWire, BlueZ, `labwc`) is allowed.
3. **Preserve 10 Hardware Abstractions:** Keep protocol/driver backends behind stable daemon IPC interfaces (e.g., `crates/modem/src/shannon/` isolated from `service.rs`).
4. **Device Profile Contract (`device/<codename>/`):** Every supported device must define `README.md` and `device.conf` documenting SoC/arch, kernel/DTB, boot format, firmware manifest (never commit blobs), display/touch, modem backend, audio UCM, camera/sensors, power/thermal, and recovery/OTA procedures.
5. **Compatibility Matrix Discipline:** Update the matrix in `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md` using only `experimental`, `partial`, `supported`, or `fully validated`. Never mark a device `supported` based only on boot or PC simulation.

## Verification
```sh
# Confirm no accidental Omamobile or cheetah hardcodes in generic layers
grep -ri "omamobile\|cheetah\|gs201" crates/ apps/ shell/ system/
```
