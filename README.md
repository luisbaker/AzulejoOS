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
> **Early work. There is no AzulejoOS image to flash yet: today it installs on top of Omamobile. It has only run in the PC simulator, never on a phone.** Emergency calls (112, 911) don't work on the Omamobile base: always carry another phone. The phone's data isn't encrypted.

## What is here

| Folder | What it is |
| --- | --- |
| [`plugin/`](plugin) | The start screen and the app list. Takes the place of Omamobile's home screen |
| [`apps/`](apps) | Phone, Messages and Notes, made with the SDK (in Portuguese for now) |
| [`sdk/`](sdk) | The components, live tiles, calls and texts for apps, and the `azulejo` command: [docs/SDK.md](docs/SDK.md) |
| [`device/`](device) | One folder per phone, with its corrections and what was tested: [device/README.md](device/README.md) |
| [`preview/`](preview) | The interface on a PC |
| [`docs/`](docs) | [Installing](docs/INSTALL.md), the [road map](docs/ROADMAP.md) ([em português](docs/SISTEMA.pt.md)) |

The kernel, the drivers, the modem service, the status bar, quick settings and the lock screen are Omamobile's. There is no custom bootloader: the phone's own one, unlocked, starts the system.

## Try it on a PC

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

1. **Run it on a real Pixel 7 Pro** and write down what happens in [`device/cheetah/README.md`](device/cheetah/README.md).
2. **Test SIM cards on networks outside the US.** Calls, texts and data have only been proven on one US network, by Omamobile.
3. **Emergency calls.** They depend on the modem work in Omamobile.
4. **An AzulejoOS image**, so it installs in one step, under its own name.
5. **A status bar, action centre and lock screen** that match the tiles.
6. **Clock with alarms, calculator, calendar, music and email** apps.
7. **English and other languages** in the three apps.

## Tests

```sh
python preview/preview.py --test out     # the start screen, by touch
python tests/test_sdk.py                 # packages, stores and the three apps
bash tests/test_shell.sh                 # installing and switching (Linux)
```

## Licence

MIT; the icons are Google's Material Icons, Apache-2.0 ([NOTICE](NOTICE)). AzulejoOS isn't affiliated with Microsoft, Google, Omarchy or Omamobile, and contains no Microsoft code or fonts.
