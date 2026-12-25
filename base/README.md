# The base

The parts of [Omamobile](https://github.com/omamobile/omamobile) that AzulejoOS depends on, copied unchanged from its commit `00d777dbfc6aa93843a3b3c7e1d2f5daf0fc2898`, so this repository holds what the system needs. Omamobile's interface and apps aren't here.

| Folder | What it is | Licence |
| --- | --- | --- |
| `packages/omamobile-device-cheetah` | The Pixel 7 Pro's hardware support: Wi-Fi, USB, power key, storage guard, marking a good start | MIT, Apache-2.0 |
| `packages/linux-omamobile`, `kernel/` | The kernel's packaging and settings | GPL-2.0-only, MIT |
| `packages/mesa` | The graphics driver's packaging and patches | MIT and others, in its PKGBUILD |
| `packages/omamobile-modem`, `omamobile-modem-sit` | The modem: starting it, 4G, calls and messages over 4G (VoLTE), mobile data | MIT |
| `packages/lpac` | Packaging of the tool that manages eSIM profiles; the tool itself is AGPL-3.0 | 0BSD |
| `fingerprint/shim`, `tools/sit-sim` | What Android's modem programs expect around them, and a pretend modem for tests | MIT |
| `packages/omamobile-gnss`, `omamobile-audio` | Position and sound; for the next images | MIT |
| `packages/omamobile-keyring` | The keys that sign Omamobile's packages | MIT |
| `packages/wlrctl` | Packaging of the tool that switches windows | MIT |
| `initramfs/`, `device/cheetah` | The start-up memory's script, and the phone's notes and device tree overlays | MIT |

`LICENSE` is Omamobile's: Copyright (c) 2026 Derek Ross and Omamobile contributors. Keep it, and the notices in the files.

**Not here:** the kernel's own source, about 270 MB, is at [omamobile/linux-omamobile](https://github.com/omamobile/linux-omamobile). Google's firmware can't be handed out.

GitHub builds the Pixel's hardware support, the modem's, the graphics driver, `lpac`, `wlrctl` and the keyring from this folder (`system/package`). The kernel still comes built and signed by Omamobile; it's next, together with the boot files that start it.
