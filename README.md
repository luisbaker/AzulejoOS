# AzulejoOS

**A mobile operating system with live tiles, for everyday phones.** The goal is everything people expect from a phone, with a clean, tile-based interface, its own apps and its own app SDK. The first phone is the Pixel 7 Pro.

AzulejoOS is its own system, built on Linux. Hardware support comes from [Omamobile](https://github.com/omamobile/omamobile): Arch Linux ARM with a mainline kernel. *Azulejo* is Portuguese for a decorated tile.

<p>
  <img src="docs/images/start.png" width="19%" alt="Start screen with live tiles">
  <img src="docs/images/edit.png" width="19%" alt="Moving and resizing tiles, and choosing the accent colour">
  <img src="docs/images/apps.png" width="19%" alt="The alphabetical app list">
  <img src="docs/images/call.png" width="19%" alt="A call in the Phone app">
  <img src="docs/images/messages.png" width="19%" alt="A conversation in the Messages app">
</p>

*The first version, in a PC simulator with made-up data. Pictures of the new one come with the image.*

> [!WARNING]
> **Early work, not for daily use.** Emergency calls (112, 911) don't work: always carry another phone. The phone's data isn't encrypted. Wi-Fi, Bluetooth, sound and calls don't work in the AzulejoOS image yet.

## Where it stands

*Updated on 25 December 2026.*

**Works, on a real Pixel 7 Pro**

- [x] The recovery starts, with screen and touch
- [x] Its own partitions, in its own format
- [x] Installing a system over USB from the browser, with its checksum verified
- [x] Starting the installed system (tested with Omamobile's image)
- [x] Saving the radio's partitions (IMEI and calibration) on the computer

**Being worked on now**

- [ ] **AzulejoOS's own small image**, built by GitHub: only the kernel, drivers and hardware support underneath, and our interface on top. It hasn't started on a phone yet
- [ ] **Start screen, lock with PIN, all apps and settings**, in Rust and Slint
- [ ] **Phone, Messages and Notes** in Rust, in English and Portuguese. They build and pass their touch tests on a PC
- [ ] **Building the base ourselves** from [`base/`](base): hardware support, graphics driver and tools
- [ ] **One system partition** instead of two, which leaves 16 GB more for your things
- [ ] **Wi-Fi in the recovery** (WPA2, and WPA3 where the chip allows it). The chip starts and finds networks on a real Pixel 7 Pro; still to come: it downloads AzulejoOS and installs it, with no cable or computer

**Missing**

| Area | What |
| --- | --- |
| First start | Language, Wi-Fi, name and PIN on the phone itself |
| Connections | Wi-Fi, Bluetooth, mobile data, hotspot, airplane mode, NFC |
| Phone | Real calls and texts in our image; SIM PIN; eSIM; networks outside the US; **emergency calls** |
| Sound and camera | Speakers, microphone, volume keys, notification sounds, camera and gallery |
| Interface | Moving and resizing tiles, status bar with signal, quick settings, notifications, task switcher, gestures, rotation, brightness |
| Apps | Clock with alarms, calculator, calendar, contacts, browser, files, music, email, maps, an app store |
| Updates | Downloaded on the phone and installed by the recovery |
| Security | Encrypted storage, a lock that no app can cover, permissions per app, signed images, backups |
| APK apps | Through Waydroid |
| Base | Building the kernel here, with the boot files that start it |
| Phones | Any other than the Pixel 7 Pro |

The details of each one are in the [road map](docs/ROADMAP.md). How everything should look and behave: the [design rules](docs/DESIGN.md). How the modem and the mobile network work: [docs/MODEM.md](docs/MODEM.md), and [docs/ESIM.md](docs/ESIM.md) for the eSIM.

## What is here

| Folder | What it is |
| --- | --- |
| [`recovery/`](recovery) | The recovery: installs over USB, repairs, needs no partitions of its own: [recovery/README.md](recovery/README.md) |
| [`system/`](system) | The recipe of the image, the session's files, and the test that starts it without a phone |
| [`base/`](base) | What the system needs from Omamobile, with its licence: the Pixel's hardware support, kernel settings, graphics, modem, sound |
| [`shell/`](shell) | The start screen with live tiles, all apps, settings and the lock |
| [`apps/`](apps) | Phone, Messages and Notes |
| [`crates/`](crates) | The app SDK: components, live tiles, calls and texts, languages, and the `azulejo` command: [docs/SDK.md](docs/SDK.md) |
| [`device/`](device) | One folder per phone, with its corrections and what was tested: [device/README.md](device/README.md) |
| [`docs/`](docs) | The [road map](docs/ROADMAP.md) ([em português](docs/SISTEMA.pt.md)) |
| `plugin/`, `sdk/`, `preview/`, `bin/` | The first version, in QML and Python. To be removed when the Rust one covers it |

From Omamobile the image takes only the kernel, the graphics driver and the Pixel's hardware support. All but the kernel are built here, from `base/`. There is no custom bootloader: the phone's own one, unlocked, starts the recovery, and the recovery starts the system.

## Build it

GitHub builds everything: the [system](.github/workflows/system.yml) and [recovery](.github/workflows/recovery.yml) workflows keep the images as downloads of each run. `system/build` also runs on any ARM Linux computer.

## The first version on a PC

You need Python 3.11 or later, on Windows, Linux or macOS.

```sh
python -m venv .venv
.venv/bin/pip install PySide6          # Windows: .venv\Scripts\pip
.venv/bin/python preview/preview.py    # the start screen
cd sdk
../.venv/bin/python -m azulejo run ../apps/telefone    # an app, with a pretend modem
```

## Helping

Pick something from "Missing" above, or try the recovery on a Pixel 7 Pro and write down what happens in [`device/cheetah/README.md`](device/cheetah/README.md). For another phone, start with [device/README.md](device/README.md).

## Tests

```sh
cargo test --workspace                   # the start screen and the apps
python preview/preview.py --test out     # the start screen, by touch
python tests/test_sdk.py                 # packages, stores and the three apps
bash tests/test_shell.sh                 # installing and switching (Linux)
```

## Licence

MIT; the icons are Google's Material Icons, Apache-2.0 ([NOTICE](NOTICE)). AzulejoOS isn't affiliated with Microsoft, Google, Omarchy or Omamobile, and contains no Microsoft code or fonts.
