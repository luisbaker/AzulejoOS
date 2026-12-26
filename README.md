# AzulejoOS

**[The project's page](https://luisbaker.github.io/AzulejoOS/)**

**A mobile operating system with live tiles, for everyday phones.** The goal is everything people expect from a phone, with a clean, tile-based interface, its own apps and its own app SDK. The first phone is the Pixel 7 Pro.

AzulejoOS is its own system, built on Linux and made for **many phones**. It began on top of [Omamobile](https://github.com/omamobile/omamobile), and [piece by piece](docs/OURS.md) every part taken from there is being replaced with our own. *Azulejo* is Portuguese for a decorated tile.

<p>
  <img src="site/img/start.png" width="19%" alt="Start screen with live tiles">
  <img src="site/img/lock.png" width="19%" alt="The lock, with the time and how much is new">
  <img src="site/img/panel.png" width="19%" alt="Quick settings and notifications">
  <img src="site/img/messages.png" width="19%" alt="A conversation in the Messages app">
  <img src="site/img/settings.png" width="19%" alt="Settings">
</p>

*The current version, drawn by its tests with example data.*

> [!WARNING]
> **Early work, not for daily use.** Emergency calls (112, 911) don't work: always carry another phone. The phone's data isn't encrypted. Sound, Bluetooth, texts and calls don't work on the phone yet; mobile internet does. Apps aren't kept apart from each other or from your data.

## Where it stands

*Updated on 26 December 2026.*

**Works, on a real Pixel 7 Pro**

- [x] The recovery, with screen, touch and Wi-Fi, in its own partitions and format
- [x] Installing a system over USB from the browser, with its checksum verified
- [x] AzulejoOS's own small image starts, with the new look: Start, tiles, status bar and touch
- [x] Our own start-up animation draws on the phone's screen
- [x] Wi-Fi in the system, with the time set from the internet
- [x] Taking the Wi-Fi and modem firmware from the phone's own partitions
- [x] A SIM gets on 4G and the internet, through our own modem service
- [x] Saving the radio's partitions (IMEI and calibration) on the computer

**Written and tested on a computer, next on the phone**

- [ ] Lock, quick settings, notifications and every page of Settings
- [ ] Phone and Messages with a real network
- [ ] Our modem service: texts and calls over 4G, then 5G
- [ ] The kernel and its boot images, built by GitHub
- [ ] Installing over Wi-Fi, with no cable or computer

## Progress toward v1.0 (first stable daily-use release)

**Overall estimate: ~45% toward v1.0** *(honest assessment on 26 December 2026 — usable for bring-up and mobile data on a Pixel 7 Pro, not yet safe or complete for daily use).*

| Area | Progress | Done | Still missing for v1.0 |
| --- | --- | --- | --- |
| **Boot, recovery & image build** | ~85% | Recovery, USB install + checksums, start animation, firmware extraction, own kernel repo & CI | Verified boot on phone with our own kernel, OTA A/B updates with automatic rollback |
| **Independence from Omamobile** | ~70% | Shell, apps, SDK, recovery, splash, firmware extraction, `azulejo-modemd`, `azulejo-power`, `linux-azulejo` | Switch default image to our kernel, rewrite `omamobile-device-cheetah` & modem chip boot in Rust, delete `base/` |
| **Modem & connectivity** | ~65% | Wi-Fi, SIM PIN, 4G & 5G NSA mobile data via `azulejo-modemd` | Voice calls with audio, verified SMS end-to-end, **emergency calls (112/911 + location)**, Bluetooth, eSIM UI |
| **Shell, UI & built-in apps** | ~55% | Start screen, live tiles, lock screen, Settings, Notes, Files, Photos, Phone/Messages UI | Clock with waking alarms, contacts, calendar, browser, better keyboard, app switcher, People hub |
| **Hardware & power** | ~35% | Display, touch, power button, blanking & `s2idle` policy (`azulejo-power`) | **Speakers/mic/earpiece audio**, proximity & rotation sensors, camera, GPS/GNSS, vibration, fingerprint |
| **Security, sandbox & SDK** | ~20% | Rust + Slint SDK, theme, tiles, English/Portuguese, unit & image tests | **Encrypted storage (PIN + security chip)**, **per-app sandbox & permissions broker (`azulejo-system`)**, signed packages, read-only rootfs |

**Non-negotiable blockers before v1.0:**
1. Working **audio** (speakers, earpiece, microphone, ringing, volume keys) and **voice calls + SMS**.
2. Verified **emergency calls** (112/911) and proximity screen-off during calls.
3. Reliable **sleep & battery life** (`s2idle`, wake on calls/texts/alarms).
4. **Encrypted user storage**, **app sandboxing + permissions**, and **no USB debug in release builds**.
5. **Signed OTA updates** with automatic rollback.

## The complete system

This is what AzulejoOS has to become: everything a phone does today, and what made Windows Phone special. A little of it exists; most is still to do.

| Stage | What is missing |
| --- | --- |
| **1. A phone you can carry** | A SIM on a network, sound and ringing, calls and texts on the phone, **emergency calls**, volume keys and vibration, SIM PIN, alarms, a battery that lasts the day, encrypted storage, setup on the first start |
| **2. Every day** | Files, Photos and the camera, browser, clock, calculator, calendar, contacts, email, music, weather; copy and paste, switching between apps, Bluetooth, choosing the network by hand, eSIM management, updates, an app store with permissions |
| **3. The Windows Phone soul** | People in one place, a picture on the lock and behind the tiles, tile folders, quiet hours, typing by sliding, a clock while the screen is off, kid's corner, the phone on a monitor |
| **4. The rest of a modern phone** | 5G, VoNR and Wi-Fi calling, fingerprint, maps, hotspot, VPN, NFC, backups, screen reader, APK apps |
| **Services inside** | One system service between apps and the phone, permissions, app life and background work, alarms, push messages, accounts and passwords, shared contacts, calendar, photos and files, sharing between apps |
| **For developers** | An SDK interface for each of those, a sandbox for each app, signed packages, a simulator of the whole phone, logs and speed tools, a full reference, a store |
| **Security** | Encrypted storage, verified start, a system that can't be written to, security updates with a date, a review from outside |
| **Upkeep** | Updates over the air that go back by themselves, moving data between versions, crash reports by choice, battery and heat, tests on real phones |
| **The law** | Emergency calls with position, public warnings, accessibility, licences, privacy |
| **Underneath** | Our own kernel in the image, [everything else that isn't ours yet](docs/OURS.md), and [more phones](docs/PORTING.md) |

Each feature, one by one, with its state: the [road map](docs/ROADMAP.md). How everything should look and behave: the [design rules](docs/DESIGN.md). How the system is put together: [architecture](docs/ARCHITECTURE.md), [services & IPC](docs/SERVICES.md), [internal API rules](docs/INTERNAL-API.md), [power & sleep](docs/POWER.md), [audio](docs/AUDIO.md), [security](docs/SECURITY.md), [updates](docs/UPDATES.md), [modem](docs/MODEM.md), and [eSIM](docs/ESIM.md).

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
| Only a computer | [Contributing](CONTRIBUTING.md), any line of [the road map](docs/ROADMAP.md), or [a piece to make our own](docs/OURS.md) |

## Tests

```sh
cargo test --workspace                   # the start screen and the apps
python preview/preview.py --test out     # the start screen, by touch
python tests/test_sdk.py                 # packages, stores and the three apps
bash tests/test_shell.sh                 # installing and switching (Linux)
```

## Licence

MIT; the icons are Google's Material Icons, Apache-2.0 ([NOTICE](NOTICE)). AzulejoOS isn't affiliated with Microsoft, Google, Omarchy or Omamobile, and contains no Microsoft code or fonts.
