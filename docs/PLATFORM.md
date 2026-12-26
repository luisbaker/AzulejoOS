# One system, many phones, old apps

How AzulejoOS is meant to grow: onto Nokia and Microsoft Lumia phones, with one SDK for every developer, and with a place for the apps written for Windows Phone. **This is a design.** What exists today is marked, and nothing here has run on a Lumia yet. How the phone works now is in [ARCHITECTURE.md](ARCHITECTURE.md).

## The layers

```mermaid
flowchart TB
  A["Built-in apps"] --> SDK
  B["Developers' apps (.azl)"] --> SDK
  C["Windows Phone apps (.xap)"] --> R["Old-app runtime (optional package)"]
  R --> SDK["App SDK: crates/azulejo"]
  SDK --> K["System broker: who asks, and may they?"]
  K --> S["Services: modem, power, alarms, notifications, sound, Bluetooth, sensors, updates"]
  S --> D["Drivers: one per kind of chip"]
  D --> L["Linux: one kernel per chip family, one device tree per phone"]
  L --> P["Pixel 7 Pro"]
  L --> M["Lumia"]
```

Four rules keep this from becoming one system per phone:

1. **Apps know the SDK only.** Never a driver, a socket's path or a phone's name.
2. **Services know kinds of hardware, not phones.** The modem service already has [one driver per kind of modem](MODEM.md#adding-a-modem); the others follow it.
3. **A phone is a folder**, `device/<codename>/`, and a device tree. See [PORTING.md](PORTING.md).
4. **Old apps are guests.** They go through the same SDK, broker and sandbox as any other app, and get nothing more.

| Layer | Today |
| --- | --- |
| SDK, built-in apps, `azulejo` command | Written |
| Services | Written; not all are linked to the apps yet |
| Broker, sandbox, permissions | Written for installed apps, not yet on the phone ([SECURITY.md](SECURITY.md)) |
| Several phones | One phone runs; what is still tied to it is [listed](PORTING.md#what-is-still-tied-to-the-pixel-7-pro) |
| Old apps | A tool reads a package's description. No old app runs |

## Lumia phones

### Which ones

Linux itself already describes seven Lumia models. That isn't the same as working: a description says which parts are there, and these leave several out. Read in Linux's sources on 26 December 2026:

| | Lumia 630, 640, 640 XL, 735, 830 | Lumia 950, 950 XL |
| --- | --- | --- |
| Chip | Snapdragon 400 (MSM8226, MSM8926) | Snapdragon 808, 810 (MSM8992, MSM8994) |
| Processor | 32-bit | 64-bit, as our image |
| Storage, buttons, touch | Described | Described |
| Screen | A picture left on by the bootloader; the chip's real driver is there, not yet used for these phones | No display driver for the chip |
| Graphics chip, modem, Wi-Fi | Described for the chip, not yet switched on for these phones | Missing for the chip |

**Start with the Lumia 640.** Linux is much further with its chip, though our image must first be built for 32-bit too. The 950 would take our image as it is, but screen, graphics, modem and Wi-Fi would each have to be written first. The Lumia 520, 920, 925, 930 and 1020 aren't in Linux yet and come after.

### Starting it

A Lumia doesn't start boot images as the Pixel does. Its bootloader has to be opened first, with [Windows Phone Internals](https://github.com/ReneLergner/WPinternals), which supports *select* models. Then a small second bootloader starts Linux.

```mermaid
flowchart LR
  A["Phone's own bootloader, opened by its owner"] --> B["Second bootloader"] --> C["Our recovery"] --> D["AzulejoOS"]
```

We don't write or ship an unlocking tool. Opening a bootloader can leave a phone that never starts again: the original system's files and a full copy of the phone come first, and calibration, identity and radio partitions are never written, as on every phone.

### What it asks of us

| Work | Why |
| --- | --- |
| An image for 32-bit ARM (`armv7`) | The processor of the Snapdragon 400 phones. Rust and Slint build for it; the base packages and the image's scripts don't yet |
| A light profile: no blur, fewer live tiles at once, one app kept open | These phones have 512 MB or 1 GB of memory |
| Tiles, bars and scale from `device.json` | Screens from 480×800 up, and buttons below the screen on some |
| A modem driver for Qualcomm (QMI) | The Pixel's modem speaks another language. The common part of the service stays |
| Sound, camera, sensors and Bluetooth drivers per chip family | The same services on top |

A camera like the Lumia 1020's needs its maker's own processing, which isn't public. Expect plain pictures, not the same ones.

### Steps

1. The Pixel's name out of the build, and an image that takes the phone's name.
2. The same image for 32-bit, started in an emulator by the image test.
3. Lumia 640: text on the screen, then the recovery with touch and USB.
4. The start screen, first without the graphics chip, then with it.
5. Wi-Fi, sound, battery, then the modem: SIM, data, texts, calls.
6. The other phones of the same chip, each tested by somebody who has one.

## The SDK, for everybody

One SDK, for us and for others: a built-in app has no private door. Today an app is Rust and Slint, with tiles, storage, languages, phone and packages ([SDK.md](SDK.md)). It grows in this order:

```mermaid
flowchart LR
  A["App"] --> B["SDK in the app's language"] --> C["Versioned messages over one socket"] --> D["Broker checks app and permission"] --> E["Service"]
```

| Step | What developers get |
| --- | --- |
| 1. Services in the SDK | Alarms, notifications, sound, position, pickers for photos, files and people, sharing between apps |
| 2. Permissions and signing | A list in `azulejo.json`, a question to the owner the first time, packages signed with the developer's key |
| 3. A promise | An `sdk` number in the manifest. An app made for it keeps working on every later system; what goes away is announced one version before |
| 4. On a real phone | `azulejo run --device`: install by cable, see the messages, restart on change |
| 5. Other languages | The messages are the stable part, not Rust. A small C library over them opens the door to C#, C++ and others |
| 6. A store | Signed list, reviewed permissions, several stores possible |

## Apps written for Windows Phone

"Old apps" are really four kinds, and they differ enormously in effort:

| Kind | Made with | How | When |
| --- | --- | --- | --- |
| Games, Windows Phone 7 and 8 | XNA, .NET | [FNA](https://fna-xna.github.io/) is an open XNA. [WPR](https://github.com/8212369/WPR) already runs such games on a computer, so it is known to be possible | First |
| Apps, Windows Phone 7 and 8 | Silverlight, .NET | The open .NET runs the program; we write the phone's own libraries (pages, lists, tiles, storage) over our SDK. Large: app by app, never "all" | Second |
| Apps with the source at hand | C# or C++ | Built again for AzulejoOS, with the C# door of the SDK | With step 5 above |
| Native or Windows Phone 8.1 and 10 apps | C++, WinRT | Needs Windows' own system libraries and 32-bit code | Research only |

### How one would run

```mermaid
flowchart TB
  X["game.xap, opened by the owner"] --> I["Reader: kind, version, abilities asked for"]
  I -->|"locked by the store, or native"| N["Says clearly why it can't run"]
  I -->|"readable .NET"| G["Installed as an app, with its own sandbox"]
  G --> V[".NET + our version of the phone's libraries"]
  V --> SDK["App SDK, broker, services"]
```

The runtime is **a package of its own, not part of the image**: who has no old apps doesn't carry it. It is the one place where .NET is accepted, because the old programs are .NET; the system stays in Rust.

What an old app asks for becomes something of ours:

| Windows Phone | AzulejoOS |
| --- | --- |
| Start tiles (`ShellTile`) | `Tile` |
| Toasts, reminders, alarms | Notification and alarm services |
| Isolated storage | The app's own folder |
| `PhoneApplicationPage`, `Pivot`, `Panorama`, app bar | Our pages, pivot and app bar, drawn in the same look |
| Call and text tasks | The phone app opens, filled in; the owner presses call or send |
| Photo and contact choosers | The system's pickers: one photo, not all of them |
| Background agents | Background jobs, with our limits |
| `ID_CAP_NETWORKING`, `ID_CAP_CONTACTS`… | Permissions of ours. An unknown one is refused, not guessed |
| Push messages, Xbox Live, the store, in-app purchase | Their servers were Microsoft's: nothing to connect to. The app gets a plain "not available" |

### Limits we keep

- **We don't remove copy protection.** Packages from the store are encrypted since August 2012. Only readable packages run: your own, a developer's, or one offered by whoever holds the rights.
- No old app, Microsoft library, font or sound goes into this repository.
- An old app is never trusted more for being old: same sandbox, no contacts, texts or calls without the owner's yes, and never an emergency call.
- An app that needs a server that is gone stays broken. We can't repair that.

### Steps

1. The reader says which of the four kinds a package is, and whether it is locked. It reads the description today ([tools/legacy](../tools/legacy)).
2. One free XNA game, made by us, runs on a computer in the simulator.
3. The same on the phone, in the sandbox, with touch, sound and tile.
4. One small Silverlight page of ours; then lists, pivot, storage, app bar.
5. Apps offered by their developers, one by one, with a public list of what works.

## In which order

1. The Pixel 7 Pro as an everyday phone, with services linked and apps isolated. Everything else stands on this.
2. The SDK's promise (steps 1 to 3), since both old apps and other phones need it to hold still.
3. An image that isn't tied to one phone, then the Lumia 640.
4. Old games, then old apps.

Steps 3 and 4 don't wait for each other, and need no Pixel: they are good places to help.

## Not sure yet

- Whether a Lumia 640 has room for the whole system in its memory. Nothing was measured.
- Whether the second bootloader exists ready-made for each model, and what the opened bootloader allows on each.
- How many old apps are still readable, and whose rights they are.
- Whether .NET is fast enough on 32-bit phones of 2015.

Sources: [Lumia 640 and others in Linux](https://github.com/torvalds/linux/blob/master/arch/arm/boot/dts/qcom/qcom-msm8226-microsoft-common.dtsi), [Lumia 950 in Linux](https://github.com/torvalds/linux/blob/master/arch/arm64/boot/dts/qcom/msm8994-msft-lumia-octagon.dtsi), [Windows Phone Internals](https://github.com/ReneLergner/WPinternals), [WPR](https://github.com/8212369/WPR), [the XAP format](https://en.wikipedia.org/wiki/XAP_(file_format)).
