# AzulejoOS — Code Map

For the unified feature-to-symbol matrix, see [FEATURE_MAP.md](FEATURE_MAP.md). This document maps the **17 crates**, **14 systemd units**, and **7 CI workflows** to their exact repository paths.

## 1. Systemd Units (`system/files/units/`)

| Unit File | Role | Current User | Security Hardening |
|---|---|---|---|
| `azulejo-modemd.service` | Shannon S5300 modem & IMS daemon | `root` | **None** (`SEC-003`) |
| `azulejo-audiod.service` | Audio routing & volume daemon | `root` | **None** (`SEC-003`) |
| `azulejo-btd.service` | Bluetooth daemon | `root` | **None** (`SEC-003`) |
| `azulejo-sensord.service` | Sensor daemon (light, accel, proximity) | `root` | **None** (`SEC-003`) |
| `azulejo-alarmd.service` | RTC alarm scheduler daemon | `root` | **None** (`SEC-003`) |
| `azulejo-notifyd.service` | System notification daemon | `root` | **None** (`SEC-003`) |
| `azulejo-updated.service` | OTA update daemon | `root` | **None** (`SEC-003`) |
| `azulejo-debug.socket` / `azulejo-debug@.service` | USB SSH debug access (`172.16.42.1:2222`) | `root` | Active even while screen is locked (`SEC-004`) |
| `azulejo-session@.service` | Launches `labwc` + `azulejo-shell` | Owner user | Shell crash kills compositor (`FND-007`) |
| `azulejo-splash.service` | Boot splash screen | `root` | Boot-only |
| `azulejo-firmware.service` | Firmware setup | `root` | Hardcodes `brcmfmac4389c1-pcie.google,gs201-cheetah.bin` (`FND-018`) |
| `azulejo-firstboot.service` | First-boot setup | `root` | References `/etc/omamobile/*` (`FND-018`) |
| `azulejo-modem.service` | Modem early init | `root` | References `/etc/omamobile/*` (`FND-018`) |

## 2. GitHub Actions Workflows (`.github/workflows/`)

| Workflow | Purpose | Notes |
|---|---|---|
| `test.yml` | Runs `tests/test_shell.sh` and legacy `preview/preview.py --test out` (PySide6) | Runs on all pushes/PRs; still carries legacy Python/Qt preview setup |
| `system.yml` | Builds Rust workspace & system image | Primary Rust/ARM64 build pipeline |
| `kernel.yml` | Kernel build pipeline | Multi-device kernel bring-up |
| `driver.yml` | Out-of-tree driver build pipeline | Device support |
| `recovery.yml` | Builds `azulejo-recovery` (`aarch64-unknown-linux-musl`) | Recovery image pipeline |
| `release.yml` | Release packaging | Tag/manual release workflow |
| `site.yml` | Publishes `site/` to GitHub Pages (`https://luisbaker.github.io/AzulejoOS/`) | Confirmed GitHub Pages (no Cloudflare) |
