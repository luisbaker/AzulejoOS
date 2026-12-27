# Adding a phone

AzulejoOS is made for many phones, one folder each in [`device/`](../device). **Only the Pixel 7 Pro runs it today**, and some parts are still written for that phone alone. This page says what a phone needs, in the order to do it, and what has to change here.

The [multi-device architecture](../DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md) defines the boundary between the shared system and each phone's integration.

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
| `device.json` | Name, device-tree compatibility, status, shell sizing and image build inputs | The image builder reads the build fields. The shell still needs to read its sizing values. |
| `audio.json` | Device-specific audio routing | Present for the reference device where it has a documented audio profile. |
| `README.md` | What was tested, when, and what is wrong | Yes |

The kernel's part (device tree, overlays, boot settings) is in `base/device/cheetah` and will move to `device/<codename>/` too.

The image build accepts the device as its fifth argument, for example `sudo bash system/build target/release packages out kernel cheetah`. It defaults to `cheetah`. The builder verifies the kernel artifact and matches its device descriptor before assembling the image. Use a separate output directory for each target. The CI package, kernel, recovery and firmware recipes still target the reference phone.

The device profile selects its architecture and hardware packages. Keep shared Linux userspace dependencies in [`system/packages`](../system/packages). The ARM64 builder rejects ARMv7 targets before preparing the image. ARMv7 still needs a compatible builder, userspace packages, Rust binaries, kernel and a physical target.

## What to verify on a new target

| Area | Record in the port notes | Pass condition |
| --- | --- | --- |
| Boot and recovery | Kernel revision, boot format, device tree, recovery layout and tested image revision. | The intended device boots recovery and the system without writing outside the supported installation layout. |
| Graphics and display | DRM/KMS and Mesa drivers, panel mode and orientation, and whether rendering is hardware-accelerated. | The compositor, touch and shell work at the target mode. Report software fallback separately from GPU acceleration. |
| Modem | Kernel transport, modem backend and supported SIM slots and capabilities. | The shared modem service reports capability and network state. Record registration, data, SMS and voice results separately. |
| Regression checks | Shared test results and physical-device observations, each with its revision and target. | CI builds and boots the image in its test environment. Physical tests establish which hardware features work. |

## What is still tied to the Pixel 7 Pro

These have to be made general. **Doing one of them is a real help, even without another phone.**

- [ ] The `system` workflow still builds the reference device's packages and downloads its kernel. The `release` workflow still targets that device. The image builder already takes a target and names the image after it.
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
