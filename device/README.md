# Phones

One folder per phone, by codename. Each has a `device.json`, with the corrections AzulejoOS applies on that phone, and may have a `README.md` with what was tested and what is still wrong.

| Phone | Folder | AzulejoOS |
| --- | --- | --- |
| Pixel 7 Pro | [cheetah](cheetah) | untested, the first target |
| Pixel 7 | [panther](panther) | untested |
| Pixel 7a | [lynx](lynx) | untested |
| Pixel Fold | [felix](felix) | untested |
| Pixel 6, 6 Pro | [oriole](oriole), [raven](raven) | untested |
| Pixel 8a, 8 Pro | [akita](akita), [husky](husky) | untested |
| Pixel 9a | [tegu](tegu) | untested |

Apart from the Pixel 7 Pro these are ports in progress in Omamobile: see [its device list](https://github.com/omamobile/omamobile/blob/main/docs/DEVICES.md) before installing on one.

## What goes where

- **Here:** corrections to the interface, such as a screen with a notch, rounded corners or another width.
- **In Omamobile:** the kernel, drivers, modem, sound and cameras. Fix those there, so every interface gains from it, and link the pull request in the phone's `README.md`.

## `device.json`

| Key | What it is |
| --- | --- |
| `codename`, `name` | The phone |
| `compatible` | A line of the phone's `/proc/device-tree/compatible`; this is how it is recognised |
| `status` | `untested`, `boots` or `works`. Only claim what you ran on your own phone |
| `shell.columns` | Small tiles across the screen, 4 to 12 (default 6) |
| `shell.sideMargin`, `shell.topMargin` | Space around the tiles, in logical pixels (default 10) |

## Adding a phone

1. Get Omamobile running on it.
2. Copy `cheetah/`, and change the codename, name and `compatible` (`tr '\0' '\n' < /proc/device-tree/compatible`).
3. Reinstall, run `azulejo-shell enable`, and check that `azulejo-shell status` names your phone.
4. Fill in its `README.md` and open a pull request. Never include an IMEI, serial number, phone number or backup.
