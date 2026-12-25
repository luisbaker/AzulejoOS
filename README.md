# AzulejoOS

**[The project's page](https://luisbaker.github.io/AzulejoOS/)**

**A mobile operating system with live tiles, for everyday phones.** The goal is everything people expect from a phone, with a clean, tile-based interface, its own apps and its own app SDK. The first phone is the Pixel 7 Pro.

AzulejoOS is its own system, built on Linux and made for **many phones**. It began on top of [Omamobile](https://github.com/omamobile/omamobile), and [piece by piece](docs/OURS.md) every part taken from there is being replaced with our own. *Azulejo* is Portuguese for a decorated tile.

<p>
  <img src="docs/images/start.png" width="19%" alt="Start screen with live tiles">
  <img src="docs/images/edit.png" width="19%" alt="Moving and resizing tiles, and choosing the accent colour">
  <img src="docs/images/apps.png" width="19%" alt="The alphabetical app list">
  <img src="docs/images/call.png" width="19%" alt="A call in the Phone app">
  <img src="docs/images/messages.png" width="19%" alt="A conversation in the Messages app">
</p>

*The first version, in a PC simulator with made-up data. Pictures of the new one come with the image.*

> [!WARNING]
> **Early work, not for daily use.** Emergency calls (112, 911) don't work: always carry another phone. The phone's data isn't encrypted. Bluetooth, sound, mobile network and calls don't work in the AzulejoOS image yet.

## Where it stands

*Updated on 25 December 2026.*

**Works, on a real Pixel 7 Pro**

- [x] The recovery, with screen and touch, in its own partitions and format
- [x] Wi-Fi in the recovery
- [x] Installing a system over USB from the browser, with its checksum verified
- [x] AzulejoOS's own small image starts: start screen and touch
- [x] Taking the Wi-Fi and modem firmware from the phone's own partitions
- [x] The modem starts, and our own service reads the eSIM. **It doesn't get on a network yet**
- [x] Saving the radio's partitions (IMEI and calibration) on the computer

**Written and tested on a computer, next on the phone**

- [ ] The new look: status bar, lock, quick settings, notifications and a full Settings
- [ ] Our own start-up animation
- [ ] Our own modem service: internet, texts and calls over 4G
- [ ] The kernel and its boot images, built by GitHub
- [ ] Installing over Wi-Fi, with no cable or computer

**Missing**

| Area | What |
| --- | --- |
| First start | Language, Wi-Fi, name and PIN on the phone itself |
| Connections | Bluetooth, mobile data on a real network, hotspot, NFC |
| Phone | Real calls and texts in our image; SIM PIN; eSIM; networks outside the US; **emergency calls** |
| Sound and camera | Speakers, microphone, volume keys, notification sounds, camera and gallery |
| Interface | Task switcher, gestures, rotation, a picture on Start and the lock |
| Apps | Clock with alarms, calculator, calendar, contacts, browser, files, music, email, maps, an app store |
| Updates | Downloaded on the phone and installed by the recovery |
| Security | Encrypted storage, a lock that no app can cover, permissions per app, signed images, backups |
| APK apps | Through Waydroid |
| Base | Starting with our own kernel, and [everything else that isn't ours yet](docs/OURS.md) |
| Phones | Any other than the Pixel 7 Pro: [how to add one](docs/PORTING.md) |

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

From Omamobile the image takes only the kernel, the graphics driver and the Pixel's hardware support. All but the kernel are built here, from `base/`. What is next to be replaced: [docs/OURS.md](docs/OURS.md). There is no custom bootloader: the phone's own one, unlocked, starts the recovery, and the recovery starts the system.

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

| You have | Start here |
| --- | --- |
| A Pixel 7 Pro | [Install it](docs/INSTALL.md), then [test it and say what happened](docs/TESTING.md) |
| Another phone | [Adding a phone](docs/PORTING.md) |
| Only a computer | "Missing" above, or [a piece to make our own](docs/OURS.md) |

## Tests

```sh
cargo test --workspace                   # the start screen and the apps
python preview/preview.py --test out     # the start screen, by touch
python tests/test_sdk.py                 # packages, stores and the three apps
bash tests/test_shell.sh                 # installing and switching (Linux)
```

## Licence

MIT; the icons are Google's Material Icons, Apache-2.0 ([NOTICE](NOTICE)). AzulejoOS isn't affiliated with Microsoft, Google, Omarchy or Omamobile, and contains no Microsoft code or fonts.
