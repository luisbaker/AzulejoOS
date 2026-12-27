# Contributing to AzulejoOS

AzulejoOS is built in small, working steps. Every change should leave the system testable without a phone and safe on a real one.

## Stack and code rules

- **Our own code is Rust and Slint.** Do not add new Python or Qt code. (The old `plugin/`, `sdk/`, and `preview/` folders are kept only until the Rust shell and apps replace them completely.)
- **Plain English** in code, comments, commit messages, and documentation. Keep comments short and explain *why*, not what the syntax already says.
- **Translations for the 10 most spoken languages (mandatory):** AzulejoOS maintains full translations for English (`en`, source strings), Mandarin Chinese (`zh`, 中文), Hindi (`hi`, हिन्दी), Spanish (`es`, Español), French (`fr`, Français), Arabic (`ar`, العربية), Bengali (`bn`, বাংলা), Portuguese (`pt`, Português), Russian (`ru`, Русский), and Indonesian (`id`, Bahasa Indonesia). Whenever you add or change visible strings in `shell/`, `crates/azulejo/`, `apps/`, or `crates/cli/template/`, you MUST update all 9 non-English `lang/*.po` files (`zh.po`, `hi.po`, `es.po`, `fr.po`, `ar.po`, `bn.po`, `pt.po`, `ru.po`, `id.po`), keep localized app `names` in `apps/*/azulejo.json` complete for all 9 codes, and verify with `cargo test -p azulejo --test languages`.
- **Naming:** document AzulejoOS in its own terms. Keep required license attribution and exact technical format names where applicable.
- **Never commit vendor or firmware files** (radio calibration, modem NV, Wi-Fi/Bluetooth blobs, speaker tunings, or factory images). Devices extract their own firmware locally from their own partitions.
- **No new Omamobile dependencies or names:** keep all new services, units, configs, and paths multi-device and under AzulejoOS names (`azulejo-*`, `/etc/azulejo/`, `device/<codename>/`). When adapting open-source code or configs, preserve original licences and credits in `NOTICE`.

## Repository layout

| Path | Owns |
| --- | --- |
| `crates/azulejo/` | Shared app SDK (UI components, live tiles, theme, languages, system clients) |
| `crates/modem/` | `azulejo-modemd` — SIM, mobile network, data, texts, and calls |
| `crates/power/` | `azulejo-power` — power button, display blanking, timeout, and sleep |
| `crates/splash/` | `azulejo-splash` — start-up animation (KMS and Wayland overlay) |
| `shell/` | `azulejo-shell` — start screen, live tiles, lock screen, quick settings, Settings |
| `apps/` | Built-in apps (`phone`, `messages`, `notes`, and more) |
| `recovery/` | Standalone recovery image and installer |
| `system/` | Root filesystem recipe, systemd units, polkit/udev rules, nspawn boot test |
| `device/` | Per-phone descriptors (`device.json`) and test reports |
| `base/` | Remaining upstream hardware support being replaced piece by piece ([docs/OURS.md](docs/OURS.md)) |
| `docs/` | Architecture, service contracts, design rules, roadmap, and guides |

## Working with branches

Use the [coordination workflow](DOCUMENTATION/AI/AI_WORKFLOW_AND_COORDINATION.md) for claiming files, working in isolation, verification and handoff. The [agent board](DOCUMENTATION/AI/AGENT_STATUS.md) records ownership when work runs in parallel. Keep changes to shared crates such as `crates/azulejo/` and `shell/` small enough to review and verify independently.

## Building and testing

Small crate checks run quickly on any computer:

```sh
cargo test -p azulejo-modem
cargo test -p azulejo-power
cargo test -p azulejo-shell
```

Full workspace tests, ARM64 builds, and the bootable image test (`system/test` under `systemd-nspawn`) run in GitHub Actions (`.github/workflows/test.yml` and `.github/workflows/system.yml`). Check that workflows pass on your branch before asking for review.

## Real-phone safety and privacy

If you test on a Pixel 7 Pro over USB ([docs/DEBUG.md](docs/DEBUG.md)):

- **Never dial emergency numbers** (112, 911, etc.) or real third-party numbers during tests.
- **Never publish private identifiers** in issues, PRs, logs, or screenshots: strip Wi-Fi names (SSIDs), passwords, MAC addresses, phone numbers, IMEI, IMSI, ICCID, serial numbers, and board IDs.
- **Never upload backups of radio or calibration partitions.**
- Do not reboot, flash, or suspend a phone unattended if another test is running on it.

## Pull requests

1. Explain *what* changed and *why*.
2. List what was verified locally, in GitHub Actions, and (if applicable) on a real phone.
3. Add unit tests for pure logic and protocol parsers; use stand-in sockets or temporary directories for service integration tests.
4. Update the relevant file in `docs/` when a service contract, boot step, or hardware status changes.
