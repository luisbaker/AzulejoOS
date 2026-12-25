# AzulejoOS recovery

A recovery for phones with an unlocked bootloader, written in Rust and Slint. It starts from the phone's boot memory, so it works with no system installed or a broken one.

> [!WARNING]
> **Early days.** It first started on a real Pixel 7 Pro on 2026-12-25: screen, touch, the USB page and the write protection work. Installing has only been tested on a PC so far. The first install erases everything on the phone.

## What it does

- **Installs AzulejoOS over USB**, from any computer with a browser. Connect the cable, open `http://172.16.42.1` and type the code on the phone's screen. The image's SHA-256 is checked, and nothing is erased before you say yes on the phone.
- **Two systems, A and B**, in AzulejoOS's own partitions. A new version goes to the side that isn't in use, and your files stay. You can switch back from the menu.
- **Repairs** the file systems, and shows the **logs** of this start and of the one before, if it crashed.
- **Saves the radio's partitions** (IMEI and calibration) on the computer. They are only ever read.
- **Broken glass:** the code is also in `/run/azulejo-code`, for the root shell on the cable.
- **Debugging:** a root shell on the USB serial port, and SSH when the base's image has your key.

It works with touch, or with the volume keys to move and Power to choose.

To open it, hold **volume up** while the phone starts. It also opens by itself when there is nothing to start.

## Where things are

| Place | What is there |
| --- | --- |
| Slot A | Android, untouched, as the way back |
| Slot B: `boot`, `vendor_boot`, `vendor_kernel_boot`, `dtbo` | The kernel and drivers, from Omamobile |
| Slot B: `init_boot` | This recovery |
| `userdata` | AzulejoOS's own space: a plain GPT with `system_a`, `system_b` and `data` |

Only two things come from Android's world, because Google's bootloader asks for them: the names of the boot partitions, and the format of the boot images. The phone's own partition table is never written: it also lists the radio's calibration, which can't be made again.

Using both of the phone's slots, without Android, will come once slot B has been proven on real phones.

## Making the image

You need Rust, and the images of an [Omamobile release](https://github.com/omamobile/omamobile/releases) for your phone.

```sh
cd recovery/app
rustup target add aarch64-unknown-linux-musl
cargo build --release --target aarch64-unknown-linux-musl
cd ../image
cargo run --release -- make --ramdisk-from vendor_kernel_boot.img --device-conf device.conf \
  --recovery ../app/target/aarch64-unknown-linux-musl/release/azulejo-recovery --out azulejo-recovery.img
```

## Trying it

Copy what you want to keep off the phone first. With the phone in fastboot mode and Omamobile's slot B images already written:

```sh
fastboot flash init_boot_b azulejo-recovery.img
fastboot --set-active=b
fastboot reboot
```

To take it out, write the release's own `init_boot.img` to `init_boot_b`. To go back to Android, run `fastboot --set-active=a`; if its data was erased, Android asks for a factory reset.

## Known limits

- The bootloader must place `init_boot`'s files after the vendor ones. Android's documentation says so, and it does on the Pixel 7 Pro.
- Systems A and B share one kernel, in the phone's slot B. Going back to a system made for another kernel version can leave it without drivers, until that version's boot images are written too.
- A kernel update from Omamobile writes `init_boot_b` again, which removes the recovery. Write it again afterwards.
- Wi-Fi, Bluetooth and sound need Google's firmware, which the recovery doesn't install yet. Omamobile's `tools/phone-provision` does, from a Linux computer.
- Only phones Omamobile supports, with an `init_boot` partition: Pixel 7 and later. Other Android phones need a kernel port first.
- Your files aren't encrypted.
