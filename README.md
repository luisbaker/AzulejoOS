# AzulejoOS

**A Linux phone OS built around live tiles.** The Start screen brings messages, calls and app updates into one view. The shell and built-in apps share a Rust and Slint SDK, with English and Portuguese interfaces. The first hardware target is the **Pixel 7 Pro** (`cheetah`, Tensor G2).

[Project site](https://luisbaker.github.io/AzulejoOS/) · [Roadmap](docs/ROADMAP.md) · [App SDK](docs/SDK.md) · [Hardware tests](device/cheetah/README.md) · [Guia em português](docs/SISTEMA.pt.md)

[![System image and Rust tests](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml/badge.svg?branch=main)](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml?query=branch%3Amain)
[![Recovery](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml/badge.svg?branch=main)](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml?query=branch%3Amain)
[![Kernel](https://github.com/luisbaker/AzulejoOS/actions/workflows/kernel.yml/badge.svg?branch=main)](https://github.com/luisbaker/AzulejoOS/actions/workflows/kernel.yml?query=branch%3Amain)

> [!WARNING]
> **Development builds only. Emergency calls, including 112 and 911, do not work.** Keep a working phone available. User storage is unencrypted and apps can access each other's data. Use a spare device with test data. The first installation erases the phone.

<p align="center">
  <img src="site/img/start.png" width="19%" alt="Start screen with live tiles">
  <img src="site/img/lock.png" width="19%" alt="Lock screen with time and notification counts">
  <img src="site/img/panel.png" width="19%" alt="Quick settings and notifications">
  <img src="site/img/messages.png" width="19%" alt="Conversation in Messages">
  <img src="site/img/settings.png" width="19%" alt="Settings categories">
</p>

*Start, lock screen, quick settings, Messages and Settings. UI tests render these screens with sample data.*

## What works today

**Hardware status · 26 December 2026.** Results apply to the tested Pixel 7 Pro and network. A passing desktop test cannot establish radio reliability, battery life or audio quality on a phone.

| Area | Evidence | What remains |
| --- | --- | --- |
| Boot and recovery | The [device log](device/cheetah/README.md) records display, touch, USB installation, radio backup and the first boot of our system. | Validate upgrades from older layouts and recovery after interrupted installs. |
| Shell and apps | Start and touch work on the phone. The repository includes 16 apps, tested on a computer only: [Phone](apps/phone), [Messages](apps/messages), [Contacts](apps/contacts), [Browser](apps/browser), [Camera](apps/camera), [Photos](apps/photos), [Music](apps/music), [Maps](apps/maps), [Calendar](apps/calendar), [Clock](apps/clock), [Weather](apps/weather), [Tasks](apps/tasks), [Notes](apps/notes), [Files](apps/files), [Voice Recorder](apps/recorder) and [Calculator](apps/calculator). | Verify navigation, lock and unlock, persistence and Settings on hardware. |
| Connectivity | Wi-Fi and network time work. [Modem tests](docs/MODEM.md) recorded LTE internet on a physical SIM and registration on an eSIM. | The modem now gets its 5G capability files, and data passes with 5G allowed; a 5G carrier in use hasn't been seen yet. Bluetooth and full [eSIM management](docs/ESIM.md) remain open. |
| Voice and messaging | The apps and modem service implement call and SMS operations. | Verify two-way SMS and voice on a real network. Speaker, earpiece and microphone bring-up is [pending](docs/AUDIO.md). |
| Power | [Power management](docs/POWER.md) covers the power key, display blanking, idle timeout and sleep policy. | Measure idle drain and prove wake-up on calls, messages and alarms. |
| App security and updates | Recovery checks the system image's SHA-256. The SDK signs packages, and installed apps run in a [sandbox](docs/SECURITY.md) with permissions, tried in the image on a computer. | A sandbox for the built-in apps, a review by others, encrypted storage, signed updates and automatic rollback are [planned](docs/SECURITY.md). |

### How to read a build result

The [system workflow](.github/workflows/system.yml) runs the Rust test suite and builds the ARM64 image in separate jobs. The image job boots the filesystem in a Linux container with a virtual display. It exercises PIN unlock, app launch, returning home, screen blanking and wake-up. It does not boot the phone's kernel or drive its hardware.

For example, the [26 December integration run](https://github.com/luisbaker/AzulejoOS/actions/runs/51874157353) produced an image and passed the container boot test. Two UI checks failed in the separate workspace job, [recursive search in Files](https://github.com/luisbaker/AzulejoOS/blob/2dd87b37326d961d4dd9b6d836be17e5dffb91bc/apps/ficheiros/tests/app.rs#L130) and [opening All apps](https://github.com/luisbaker/AzulejoOS/blob/2dd87b37326d961d4dd9b6d836be17e5dffb91bc/shell/tests/shell.rs#L1018). Treat that artifact as a development build. Check the full run for the commit you intend to use.

## Start developing without a phone

### Run an app

Use a Linux desktop with a graphical session, stable [Rust](https://rustup.rs/), a C toolchain and Fontconfig development files. The following example uses Ubuntu package names. The first build downloads and compiles the SDK and its dependencies.

```sh
git clone https://github.com/luisbaker/AzulejoOS.git
cd AzulejoOS
sudo apt-get install build-essential pkg-config libfontconfig-dev fonts-open-sans
cargo run --locked -p azulejo-cli -- check apps/phone
cargo run --locked -p azulejo-cli -- run apps/phone --sim
```

The simulator supplies a pretend modem. To build your own app, follow the [SDK guide](docs/SDK.md) for the manifest, Slint components, translations, tiles and `.azl` packages. The [design guide](docs/DESIGN.md) covers layout, gestures and accessibility.

### Build and test on GitHub Actions

Fork the repository and enable Actions. Open **Actions → system → Run workflow**, select your branch and inspect both the **test** and **image** jobs. For changes to the recovery or kernel, use the corresponding workflow below. The system recipe references a specific kernel run. Fork maintainers need a matching kernel artifact in their own repository and must update the run reference in `system.yml`.

| Workflow | What to inspect |
| --- | --- |
| [System](https://github.com/luisbaker/AzulejoOS/actions/workflows/system.yml) | Workspace tests, `app-screens`, `system-screens` and the `AzulejoOS-cheetah` archive containing the compressed image, checksum and package list |
| [Recovery](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml) | Standalone recovery crates, image construction and device-specific artifacts |
| [Kernel](https://github.com/luisbaker/AzulejoOS/actions/workflows/kernel.yml) | Kernel package, boot images, module checks, checksums and [comparison with the reference build](system/kernel/README.md) |
| [Shell and preview](https://github.com/luisbaker/AzulejoOS/actions/workflows/test.yml) | Shell scripts and the earlier desktop preview |

For a focused Rust test, run one of these commands from the repository root in a Linux development environment or a CI job.

```sh
cargo test --locked -p azulejo-modem
cargo test --locked -p azulejo-power
cargo test --locked -p azulejo-files --test app
cargo test --locked -p azulejo-shell --test shell
```

The full Rust suite uses `cargo test --workspace --no-fail-fast`. Recovery has separate Cargo workspaces. See [the recovery workflow](.github/workflows/recovery.yml) for its test matrix and privileged filesystem tests.

## Test on a Pixel 7 Pro

Read the [installation guide](docs/INSTALL.md), [recovery notes](recovery/README.md) and [test checklist](docs/TESTING.md) before connecting a device. Other models need a [device port](docs/PORTING.md), even if they share the same processor.

1. **Check the hardware and layout.** Confirm the codename `cheetah` and the required boot and kernel versions. Back up personal data before unlocking. Keep radio calibration backups private.
2. **Choose a matching set of files.** Start with [published releases](https://github.com/luisbaker/AzulejoOS/releases) when available. The system image, recovery and boot images serve different purposes. Mixing kernel versions can prevent startup.
3. **Verify the compressed image.** In the extracted artifact directory, run `sha256sum -c AzulejoOS-cheetah.img.zst.sha256`. Compare against a trusted source. A checksum alone cannot authenticate the publisher.
4. **Use the USB recovery.** Open [the phone's local installer](http://172.16.42.1/) on the connected computer. Check the confirmation on the phone. If an update unexpectedly proposes erasing storage, stop. Earlier two-system layouts may require repartitioning.

The [update design](docs/UPDATES.md) describes the planned rollback mechanism. For development access, review the privileges granted by [USB debugging](docs/DEBUG.md).

## Architecture

The unlocked device bootloader starts the kernel and recovery. The installed system uses an Arch Linux ARM userspace, systemd and a Wayland session with labwc. The shell and apps run as the owner. Low-level services handle the radio and device initialization.

| Component | Responsibility |
| --- | --- |
| [Recovery](recovery) and [system](system) | Prepare storage, install the image, extract device firmware locally and start the user session. |
| [Device definitions](device) and [hardware support](base) | Describe each target and carry the hardware integration still required from Omamobile. |
| [Modem](crates/modem), [power](crates/power) and [splash](crates/splash) | Manage SIM and mobile data, display and sleep policy, and the startup animation. |
| [Shell](shell) and [apps](apps) | Provide Start, live tiles, lock, notifications, Settings and the built-in apps. |
| [SDK](crates/azulejo), [build helpers](crates/build) and [CLI](crates/cli) | Share UI components, app storage, service clients, localization and packaging. |

The [architecture guide](docs/ARCHITECTURE.md) traces boot and privileges. The [platform design](docs/PLATFORM.md) plans Lumia phones, the SDK's growth and old Windows Phone apps; none of these run yet. The [service contracts](docs/SERVICES.md) and [internal API rules](docs/INTERNAL-API.md) define resource ownership and Unix socket protocols. App clients belong in the SDK. Installed apps go through a permission service; built-in apps don't yet.

AzulejoOS started with [Omamobile](https://github.com/omamobile/omamobile) hardware support. The [dependency inventory](docs/OURS.md) tracks what remains and how each replacement is verified. The [kernel sources](https://github.com/luisbaker/linux-azulejo) are maintained separately. Device firmware and calibration stay on the owner's phone.

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). Pick a small item from the [roadmap](docs/ROADMAP.md), add a reproducible test and include Portuguese translations for new user-facing text. For hardware reports, record the device codename, commit, test steps and observed result. Remove personal identifiers, credentials and network details before sharing logs.

**Security reports** belong in a private [GitHub security advisory](https://github.com/luisbaker/AzulejoOS/security/advisories/new). Follow the [security policy](SECURITY.md). Never publish firmware, calibration data or partition backups.

## License and credits

AzulejoOS code is available under the [MIT License](LICENSE). Imported components retain their own licenses. See [NOTICE](NOTICE) for Omamobile, Google Material Icons and other credits. *Azulejo* is Portuguese for a decorated tile.
