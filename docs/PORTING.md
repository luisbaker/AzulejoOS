# Adding a phone

AzulejoOS is made for many phones, one folder each in [`device/`](../device). **Only the Pixel 7 Pro runs it today**, and some parts are still written for that phone alone. This page says what a phone needs, in the order to do it, and what has to change here.

## Can it work?

| Needed | Why |
| --- | --- |
| A bootloader that can be unlocked | Otherwise nothing of ours starts |
| The maker's kernel source, or support in Linux itself | Without it, screen, touch and radio take years |
| A way back: the original system's files | Every port goes wrong at some point |
| 64-bit ARM | The image is built for it |

Lumia phones have [their own plan](PLATFORM.md#lumia-phones). The easiest of them is 32-bit, so it needs an image of its own.

Good first candidates are close to the Pixel 7 Pro. The **Pixel 7** has the same chip and the same modem, and the **Pixel 7a** and **Pixel Fold** the same chip. Next come the other Google Tensor phones (Pixel 6, 8 and 9). A phone with a Qualcomm chip needs another kernel, modem driver and graphics settings.

## The steps

Do them in this order: each one can be tested by itself.

1. **Know the phone.** In its original system or recovery, write down the codename, chip, screen, partitions and `/proc/device-tree/compatible`. Save the radio's partitions on a computer, and never share them.
2. **Kernel and screen.** Get text or a picture on the screen, from memory if the phone allows it (`fastboot boot`).
3. **Recovery.** Screen, buttons, touch and USB. From here on every mistake can be repaired.
4. **Storage and installing.** Our partitions go inside `userdata` only.
5. **The system starts:** start screen, touch, graphics chip.
6. **Wi-Fi**, with the firmware taken from the phone itself.
7. **Sound, battery, sleep.**
8. **Modem:** SIM, network, data, texts, calls. See [MODEM.md](MODEM.md).
9. **Cameras, fingerprint, position.**

## What a phone's folder has

| File | For | Used today |
| --- | --- | --- |
| `device.json` | Name, how it's recognised, how the tiles fit | By the first version of the start screen only |
| `README.md` | What was tested, when, and what is wrong | Yes |

The kernel's part (device tree, overlays, boot settings) is in `base/device/cheetah` and will move to `device/<codename>/` too.

## What is still tied to the Pixel 7 Pro

These have to be made general. **Doing one of them is a real help, even without another phone.**

- [ ] The image is always `AzulejoOS-cheetah`: `system/build`, `system/build-inside`, `system/packages`, the `system` and `release` workflows. They should take the phone's name
- [ ] The kernel workflow builds one set of settings and one device tree
- [ ] The recovery downloads one image by name (`recovery/net/src/release.rs`), and looks for one Wi-Fi firmware (`recovery/wifi/start.sh`)
- [ ] Taking the firmware from the phone knows one partition layout (`recovery/vendor`)
- [ ] The screen's scale is always 3 (`system/files/bin/azulejo-desktop`)
- [ ] The new start screen doesn't read `device.json` yet
- [ ] The graphics firmware is one file, for the Mali of Tensor G2

Already general: the apps, the SDK, the start screen's layout, and the modem service, which has [one driver per kind of modem](MODEM.md#adding-a-modem).

## One kernel, many phones

The aim is **one kernel for each family of chips**, and one device tree for each phone, never one kernel per phone:

- Changes go in the driver they belong to, and are recognised by the device tree, never by the phone's name.
- Settings are shared: the general ones, then the chip family's, then only what a phone can't do without.
- Every change is a small patch with its reason, ready to be sent to the Linux kernel. What Linux accepts, we no longer have to carry.

## Rules

- **Never write** the bootloader, radio, calibration or identity partitions, nor the phone's own partition table. A mistake there can't be repaired.
- The maker's firmware never goes into this repository or an image. The phone takes it from itself.
- Only claim what you ran on your own phone, with the date.
- Never publish an IMEI, serial number, MAC address or backup.
