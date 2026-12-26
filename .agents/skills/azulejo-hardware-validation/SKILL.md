---
name: azulejo-hardware-validation
description: Safely validate AzulejoOS changes on physical hardware (Pixel 7 Pro over USB 172.16.42.1:2222) while enforcing real-phone safety rules and PC-Tested vs Hardware-Verified separation.
---

# AzulejoOS Hardware Validation Skill

Use this skill whenever testing or verifying hardware-facing features (modem, VoLTE audio, Wi-Fi, BT, camera, GNSS, `s2idle` suspend, `recovery/` GPT layout, OTA rollback) on an attached physical phone.

## Absolute Safety Rules (Never Violate)
1. **Never dial** real phone numbers or emergency numbers (`112`, `911`, etc.).
2. **Never reboot, flash, or write to partitions** without explicit owner instruction.
3. **Never suspend** (`systemctl suspend`, `rtcwake`, `/sys/power/state`) without explicit permission — it cuts USB and active modem tests.
4. **Never stop or alter unrelated services** (`azulejo-modemd`, `NetworkManager`, Wi-Fi, `/dev/umts_*`) when testing unrelated components.
5. **Leave the device clean:** Remove temporary files in `/run` and restore manually toggled settings.
6. **Zero PII in outputs:** Strip or omit phone numbers, SSIDs, MACs, IMEI, IMSI, ICCID, and serial numbers before saving logs or reporting results.

## Evidence & Reporting Standard (`ADR-008`)
- Distinguish clearly between:
  - **PC / CI Verified:** `cargo test` unit/UI tests and static checks.
  - **Hardware Verified:** Exact command, device codename (`cheetah`), OS commit, and observed result on physical hardware.
- Update the Hardware Compatibility Matrix in `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md` and `DOCUMENTATION/PROJECT_STATUS.md` with observed evidence only.
