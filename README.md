# AzulejoOS

**A mobile operating system with live tiles, for everyday phones.** The goal is everything people expect from an Android phone, with a clean, tile-based interface, its own apps and its own app SDK. The first phone is the Pixel 7 Pro.

AzulejoOS is built on Linux, as Android is, but it isn't Android. Hardware support comes from [Omamobile](https://github.com/omamobile/omamobile): Arch Linux ARM with a mainline kernel. *Azulejo* is Portuguese for a decorated tile.

<p>
  <img src="docs/images/start.png" width="19%" alt="Start screen with live tiles">
  <img src="docs/images/edit.png" width="19%" alt="Moving and resizing tiles, and choosing the accent colour">
  <img src="docs/images/apps.png" width="19%" alt="The alphabetical app list">
  <img src="docs/images/call.png" width="19%" alt="A call in the Phone app">
  <img src="docs/images/messages.png" width="19%" alt="A conversation in the Messages app">
</p>

*Taken in the PC simulator, with made-up data.*

> [!WARNING]
> **Early work, not for daily use.** Emergency calls (112, 911) don't work: always carry another phone. The phone's data isn't encrypted. Wi-Fi, Bluetooth, sound and calls don't work in the AzulejoOS image yet.

## Where it stands

| Part | State |
| --- | --- |
| Recovery with two systems (A/B) in its own partitions | Works on a real Pixel 7 Pro: screen, touch, USB, installing and starting a system (tested with Omamobile's image) |
| AzulejoOS image | Being built on GitHub; not started on a phone yet |
| Start screen, lock and settings in Rust and Slint | First version |
| Phone, Messages and Notes in Rust and Slint | Being finished; English and Portuguese |
| Setup on the phone, Wi-Fi, sound, updates | Not started |

## What is here

| Folder | What it is |
| --- | --- |
| [`recovery/`](recovery) | The recovery: installs over USB, keeps two systems, needs no Android partitions of its own: [recovery/README.md](recovery/README.md) |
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

## What needs doing

The full list is in [docs/ROADMAP.md](docs/ROADMAP.md). First:

1. **Start the AzulejoOS image on a real Pixel 7 Pro.**
2. **Setup on the phone**: language, Wi-Fi, name and PIN, with no computer.
3. **Wi-Fi, Bluetooth and sound** with no extra steps for the owner. They need Google's firmware, which can't be handed out here.
4. **Calls, texts and data**, and SIM cards outside the US: only proven on one US network, by Omamobile.
5. **Emergency calls.** They depend on the modem work in Omamobile.
6. **Updates on the phone**, into the other system, with a way back.
7. **Clock with alarms, calculator, calendar, music and email** apps, and more languages.

## Tests

```sh
cargo test --workspace                   # the start screen and the apps
python preview/preview.py --test out     # the start screen, by touch
python tests/test_sdk.py                 # packages, stores and the three apps
bash tests/test_shell.sh                 # installing and switching (Linux)
```

## Licence

MIT; the icons are Google's Material Icons, Apache-2.0 ([NOTICE](NOTICE)). AzulejoOS isn't affiliated with Microsoft, Google, Omarchy or Omamobile, and contains no Microsoft code or fonts.
