# Making it all our own

AzulejoOS started on top of [Omamobile](https://github.com/omamobile/omamobile), which had already brought Linux to the Pixel 7 Pro. The goal is a system that stands completely by itself: our own services, our own build, our own kernel workflow, and **zero runtime or build dependency on Omamobile**.

It happens **piece by piece**. Each piece is replaced only when ours does the job on a real phone, so the system works all the way through.

## What stays external (by design)

Being independent does not mean rewriting the Linux ecosystem. These stay upstream open-source projects that we choose, build, and sign ourselves:

- **Linux kernel** (mainline + minimal, upstreamable per-device patch series)
- **Mesa** (pushing any device patches upstream)
- **Standard Linux base:** `systemd`, `labwc`, `NetworkManager`, `PipeWire`, `WirePlumber`, `BlueZ`, `wpa_supplicant`, `lpac`, `libxkbcommon`, fonts.
- **Unavoidable device blobs:** the phone's signed bootloader and chip firmware (modem, Wi-Fi, Bluetooth, DSP). They stay on the owner's phone and are never shipped in this repository.

## Complete inventory of what still comes from Omamobile

*Updated on 26 December 2026.* **ours**: written here. **built here**: built from our copy in [`base/`](../base). **theirs**: downloaded pre-built.

| Piece | Today | Exact dependency to remove | Replacement in AzulejoOS |
| --- | --- | --- | --- |
| Start screen, lock, Settings, apps, SDK | **ours** | None | `shell/`, `apps/`, `crates/azulejo/` |
| Recovery & USB installer | **ours** | None | `recovery/` |
| Start-up animation | **ours** | None | `crates/splash/` |
| Firmware extraction (Wi-Fi/BT/modem) | **ours** | None | `system/files/bin/azulejo-firmware`, `azulejo-modem` |
| Modem daemon (SIM, 4G/5G, data, SMS, calls) | **ours** | Already replaced `omamobile-modem-sit` | `crates/modem/` (`azulejo-modemd`) |
| Power button, screen blanking, sleep | **ours** (branch `sleep`) | Replaces `swayidle` + `azulejo-screen` | `crates/power/` (`azulejo-power`) |
| **1. Kernel & boot images** | built here | The image consumes the kernel artifact from our workflow. Its package recipe and boot packer still come from `base/`. | Move the recipe and packer into `system/kernel/`. Verify the replacement against the current kernel and real-device boot. [Kernel workflow](../system/kernel/README.md) |
| **2. Modem chip startup (`omamobile-modem`)** | built here (`base/packages/omamobile-modem`) | `omamobile-modem.service`, `omamobile-modem-inhibit.service`, `omamobile-modem-sleep-policy`, shell scripts launching `rfsd`/`cbd` | Rewrite chip bring-up and RAM NV copy in Rust (`crates/modem-boot` or inside `crates/modem`), move sleep policy into `azulejo-power` |
| **3. Device support (`omamobile-device-cheetah`)** | built here (`base/packages/omamobile-device-cheetah`) | USB gadget/rescue, Wi-Fi reload & sleep hook, udev rules (`display`, `gpu`, `touch`), `logind`/`sleep` drop-ins, `firstboot.conf` path (`/etc/omamobile/firstboot.conf`) | Move small declarative rules into `device/cheetah/` and `system/files/`; rewrite USB rescue and Wi-Fi power/sleep hook in Rust; rename `/etc/omamobile/` → `/etc/azulejo/` |
| **4. Keyring (`omamobile-keyring`)** | built here (`base/packages/omamobile-keyring`) | Package signing trust for `base/` builds | Replace with our own `azulejo-keyring` (or drop once no Omamobile pacman repo is referenced) |
| **5. Audio (`omamobile-audio`)** | built here and installed from the device profile | Speaker protection, UCM2, WirePlumber rules | Bring into AzulejoOS directly as `device/cheetah/audio/` + Rust helper (`crates/audio`), see [AUDIO.md](AUDIO.md) |
| **6. GNSS / Fingerprint (`omamobile-gnss`, `base/fingerprint`)** | The image recipe installs GNSS integration and the vendor shim from `base/`. Fingerprint support remains separate. | Bionic shim + GNSS/fingerprint daemons | Keep a minimal shim only where vendor firmware needs it. Replace the service integration in stages. |
| **7. Mesa patches (`base/packages/mesa`)** | built here | Custom PKGBUILD in `base/` | Move recipe to `system/packages/mesa/` and upstream patches to Mesa until Arch Linux ARM's Mesa works unmodified |
| **8. Build helper (`base/bin/omamobile`, `base/initramfs`)** | built here | Boot image packing in `system/kernel/build` | Replace with a small standalone script or Rust tool in `system/kernel/` using standard `mkbootimg`/`avbtool` |
| **9. Legacy QML/Python prototype** | in repo (`plugin/`, `sdk/`, `preview/`, `bin/`) | Old non-Rust prototype | Delete once Rust tests and apps cover every remaining check |

## Step-by-step removal order

1. ~~**Modem service (`omamobile-modem-sit`)**~~ — Done (`azulejo-modemd`).
2. **Use our kernel artifact** — The image workflow now consumes an artifact from the project's kernel workflow. Keep the kernel recipe, boot packer and external comparison inputs visible as separate migration items.
3. **Absorb `omamobile-device-cheetah` into `device/cheetah/` and `system/files/`** — Move udev/systemd/modprobe configs out of `base/`, rewrite `omamobile-sleep` and `omamobile-usb-rescue` cleanly under AzulejoOS names, and switch `/etc/omamobile/firstboot.conf` → `/etc/azulejo/firstboot.conf` (updating `recovery/` and `azulejo-firstboot` together).
4. **Replace `omamobile-modem` bring-up in Rust** — Move S5300 chip boot (`rfsd`/`cbd` supervision, NV checks, early sleep guard check) into our Rust modem stack; delete `base/packages/omamobile-modem`.
5. **Bring up Audio, GNSS, and Camera as ours from the start** — Use `device/cheetah/` configs and Rust services; never ship `omamobile-audio` or `omamobile-gnss` packages in the image.
6. **Own the kernel patch queue and boot-image packer** — Host our kernel tree (or clean patch stack on mainline) and drop `base/bin/omamobile` and `base/omamobile.conf`.
7. **Remove `base/` completely** — Once nothing in `system/` or `.github/workflows/` reads `base/`, delete `base/` and drop all remaining `omamobile-*` package/path names (keeping full licence and author attribution in `NOTICE`).

The shared userspace package list lives in [`system/packages`](../system/packages). The [Pixel 7 Pro profile](../device/cheetah/device.json) lists the remaining kernel, modem and audio packages used for that hardware. The image build removes the legacy pacman repository added by the device package. The current bootstrap is Arch Linux ARM for ARM64.

## Rules when replacing a piece

1. Document what the old piece actually does on the phone before touching it.
2. Write the replacement in Rust (or minimal systemd/udev config), with unit tests that run without a phone.
3. Verify it on a real Pixel 7 Pro next to the old behaviour, and record the test in `device/cheetah/README.md`.
4. Switch the image to ours and remove the old piece **in the same commit**, so rollback is a single `git revert`.
5. Update the inventory table above and keep original licences and author credits in `NOTICE` for any derived code or config.
