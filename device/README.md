# Phones

One folder per phone, by codename. Each has a `device.json`, with the corrections AzulejoOS applies on that phone, and may have a `README.md` with what was tested and what is still wrong.

| Phone | Folder | AzulejoOS |
| --- | --- | --- |
| Pixel 7 Pro | [cheetah](cheetah) | starts: screen and touch |
| Pixel 7 | [panther](panther) | untested |
| Pixel 7a | [lynx](lynx) | untested |
| Pixel Fold | [felix](felix) | untested |
| Pixel 6, 6 Pro | [oriole](oriole), [raven](raven) | untested |
| Pixel 8a, 8 Pro | [akita](akita), [husky](husky) | untested |
| Pixel 9a | [tegu](tegu) | untested |

**The image is only for the Pixel 7 Pro today.** Don't install it on another one. The other folders only say how the tiles fit; those phones need [the steps in PORTING.md](../docs/PORTING.md) first.

## What goes where

- **Architecture and services:** The [device integration contract](../DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md) covers hardware profiles and drivers. [Service ownership and boot](../docs/SERVICES.md#service-ownership-and-boot) shows how the system uses them.
- **Here:** what is particular to one phone, its corrections, and what was tested on it.
- **In the system:** everything that phones have in common. A driver is chosen by what the phone has, never by its name.
- **Still in `base/`:** the Pixel 7 Pro's device tree and hardware support. They [move here](../docs/OURS.md) piece by piece.

## `device.json`

| Key | What it is |
| --- | --- |
| `codename`, `name` | The phone |
| `compatible` | A line of the phone's `/proc/device-tree/compatible`; this is how it is recognised |
| `status` | `untested`, `boots` or `works`. Only claim what you ran on your own phone |
| `shell.columns` | Small tiles across the screen, 4 to 12 (default 6) |
| `shell.sideMargin`, `shell.topMargin` | Space around the tiles, in logical pixels (default 10) |
| `build.devicePackage` | Device package installed into the image. It must match `PACKAGE` in the kernel artifact. |
| `build.audioProfile` | Audio profile filename in this device folder. |
| `build.architecture` | Userspace package architecture. The builder currently supports `aarch64`. It can read an `armv7h` profile and reports that the build is unavailable. |
| `build.hardwarePackages` | Packages specific to the hardware, added to the shared list in `system/packages`. |

An image build selects the descriptor by codename and checks both `codename` and `compatible` against the kernel artifact. A device folder without the `build` fields can still document a planned port.

## Adding a phone

Follow [PORTING.md](../docs/PORTING.md). For the folder: copy `cheetah/`, change the codename, name and `compatible` (`tr '\0' '\n' < /proc/device-tree/compatible`), clear the results in its `README.md`, and fill them in as you test. Never include an IMEI, serial number, phone number or backup.
