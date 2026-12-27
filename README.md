# AzulejoOS

**A Linux phone OS built around live tiles.** The Start screen brings messages, calls and app updates into one view. The shell and built-in apps share a Rust and Slint SDK. The first hardware target is the **Pixel 7 Pro** (`cheetah`, Tensor G2).

[Project site](https://luisbaker.github.io/AzulejoOS/) · [Engineering backlog](DOCUMENTATION/TASKS/BACKLOG.md) · [Hardware tests](device/cheetah/README.md) · [App SDK](docs/SDK.md) · [Guia em português](docs/SISTEMA.pt.md)

[![System image and Rust tests](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml/badge.svg?branch=main)](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml?query=branch%3Amain)
[![Recovery](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml/badge.svg?branch=main)](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml?query=branch%3Amain)
[![Kernel](https://github.com/luisbaker/AzulejoOS/actions/workflows/kernel.yml/badge.svg?branch=main)](https://github.com/luisbaker/AzulejoOS/actions/workflows/kernel.yml?query=branch%3Amain)

> [!WARNING]
> **Development builds only. Emergency calls, including 112 and 911, do not work.** Keep a working phone available. User storage is unencrypted, and most built-in apps still run with access to the owner's data. Use a spare device with test data. The first installation erases the phone.

<p align="center">
  <img src="site/img/start-showcase.png" width="19%" alt="Personalized Start screen with live tiles">
  <img src="site/img/lock.png" width="19%" alt="Lock screen with time and notification counts">
  <img src="site/img/panel.png" width="19%" alt="Quick settings and notifications">
  <img src="site/img/messages.png" width="19%" alt="Conversation in Messages">
  <img src="site/img/settings.png" width="19%" alt="Settings categories">
</p>

*The shell and app tests render these screens with sample data.*

## Current priority

Build an AzulejoOS-controlled root filesystem from pinned sources. The first target is a bootable **ARM64** base with a reproducible package and artifact record. **ARM32** follows as a separate build and boot target. The resulting build will own the system bootstrap and device integration.

The Pixel 7 Pro image is the working reference during this transition. It currently uses a distribution bootstrap and inherited device packages. The image builder checks the selected device profile against its kernel artifact. The [dependency inventory](docs/OURS.md) tracks replacements, and the [device integration contract](DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md) defines what belongs in the shared base and each device profile.

The [native ARM64 virtual target](system/native-rootfs/README.md) builds and tests a minimal root filesystem from pinned sources. It provides the first boot check for the independent userspace.

## What we have verified

| Evidence | What it covers |
| --- | --- |
| [Pixel 7 Pro device log](device/cheetah/README.md) | Physical boot, display, touch and recovery over USB on the tested device and image. Read the log for limitations and revisions. |
| [Modem tests](docs/MODEM.md) | Mobile data on a physical SIM and registration on an eSIM in specific tests. Two-way voice with audio and full eSIM management remain open. |
| [System CI](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml?query=branch%3Amain) | Workspace tests and an ARM64 filesystem boot in a Linux container with a virtual display. The separate jobs exercise app flows and image startup. For phone-specific kernel, radio, audio and sleep behavior, use the device reports. |
| [Security status](docs/SECURITY.md) | The built-in Browser and installed apps use the sandbox. Storage encryption, broader built-in sandboxing, signed system updates and automatic rollback remain open. |

Use the [roadmap](docs/ROADMAP.md) for user-facing work and the [engineering backlog](DOCUMENTATION/TASKS/BACKLOG.md) for acceptance criteria.

## Develop without a phone

Use a Linux desktop with a graphical session, stable [Rust](https://rustup.rs/), a C toolchain and Fontconfig development files. The first build fetches and compiles the dependencies. For Ubuntu, run the following commands.

```sh
git clone https://github.com/luisbaker/AzulejoOS.git
cd AzulejoOS
sudo apt-get install build-essential pkg-config libfontconfig-dev fonts-open-sans
cargo run --locked -p azulejo-cli -- check apps/phone
cargo run --locked -p azulejo-cli -- run apps/phone --sim
```

The simulator supplies a pretend modem. The [SDK guide](docs/SDK.md) covers manifests, translations, tiles and `.azl` packages. The [design guide](docs/DESIGN.md) covers layout, gestures and accessibility.

Run the focused checks for the area you change.

```sh
cargo test --locked -p azulejo-modem
cargo test --locked -p azulejo-power
cargo test --locked -p azulejo-files --test app
cargo test --locked -p azulejo-shell --test shell
```

On GitHub Actions, check both the **test** and **image** jobs in [System](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml). The image artifact named `AzulejoOS-cheetah` includes the compressed image, its checksum and the package list. [Recovery](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml) and [Kernel](https://github.com/luisbaker/AzulejoOS/actions/workflows/kernel.yml) have separate workflows. Forks must supply the matching kernel artifact referenced by the system recipe.

## Test on a Pixel 7 Pro

Use the [installation guide](docs/INSTALL.md), [recovery notes](recovery/README.md) and [test checklist](docs/TESTING.md). Other models need a [device port](docs/PORTING.md), even when they share the same processor.

1. Confirm the codename `cheetah` and the required boot and kernel versions. Back up personal data before unlocking and keep any radio calibration backups private.
2. Select a matching set of system, recovery and boot artifacts. Start with [published releases](https://github.com/luisbaker/AzulejoOS/releases) when available.
3. In the extracted artifact directory, run `sha256sum -c AzulejoOS-cheetah.img.zst.sha256`. Compare with the checksum from the trusted build or release. The checksum verifies file integrity.
4. Open the [USB recovery installer](http://172.16.42.1/) and read the confirmation on the phone. Stop if the proposed erase is unexpected. Earlier storage layouts may require repartitioning.

For development access, review the privileges in the [USB debugging guide](docs/DEBUG.md).

## Repository map

| Area | Owns |
| --- | --- |
| [`system/`](system), [`device/`](device), [`base/`](base) | Image build, device profiles, and inherited hardware support tracked for replacement. |
| [`recovery/`](recovery) | Installer, recovery tools and device-local firmware extraction. |
| [`shell/`](shell), [`apps/`](apps) | Start, lock, Settings, notifications and built-in apps. |
| [`crates/`](crates) | System services, shared SDK, build helpers and developer CLI. |
| [`docs/`](docs), [`DOCUMENTATION/`](DOCUMENTATION) | Architecture, service contracts, engineering backlog and device integration plans. |

Read the [boot and privilege overview](docs/ARCHITECTURE.md), [service contracts](docs/SERVICES.md) and [internal API rules](docs/INTERNAL-API.md) when changing a system boundary. The [kernel sources](https://github.com/luisbaker/linux-azulejo) are maintained separately.

## Contribute

Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). For coordinated or assisted work, start with [AGENTS.md](AGENTS.md) and follow the [claim-to-handoff workflow](DOCUMENTATION/AI/AI_WORKFLOW_AND_COORDINATION.md). The [agent board](DOCUMENTATION/AI/AGENT_STATUS.md) tracks who owns each active area. Include tests and update all supported translations when you change visible strings.

Report device results with the codename, artifact revision, steps and observation. Keep identifiers, credentials, firmware, calibration data and partition backups private. Use a [private GitHub security advisory](https://github.com/luisbaker/AzulejoOS/security/advisories/new) for security reports and follow the [security policy](SECURITY.md).

## License and credits

AzulejoOS code is available under the [MIT License](LICENSE). Imported components retain their own licenses and attribution in [NOTICE](NOTICE).
