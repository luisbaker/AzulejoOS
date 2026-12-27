# AzulejoOS recovery

A recovery for phones with an unlocked bootloader, written in Rust and Slint. It starts from the phone's boot memory, so it works with no system installed or a broken one.

> [!WARNING]
> **Early days.** It first started on a real Pixel 7 Pro on 2026-12-25: screen, touch, the USB page, the write protection and installing work. The one-system layout below is newer than that and has only been tested on a PC. The first install erases everything on the phone.

## What it does

- **Installs AzulejoOS over USB**, from any computer with a browser. Choose **install over USB** on the phone and open `http://172.16.42.1` within three minutes. Choose the image and enter its SHA-256. Confirm the write on the phone. Once the image is written and verified, set up the owner on the phone before starting the system.
- **One system and your things**, in AzulejoOS's own partitions. A new version replaces the system and your files stay. If an install stops halfway, the phone opens the recovery until you install again.
- **Repairs** the file systems, and shows the **logs** of this start and of the one before, if it crashed.
- **Saves the radio's partitions** (IMEI and calibration) on the computer. They are only ever read.
- **USB diagnostics:** logs and radio backups use the code shown under **More → USB diagnostics code**. It is also available in `/run/azulejo-code` to the root shell on the cable.
- **Debugging:** a root shell on the USB serial port, and SSH when the base's image has your key.

It works with touch, or with the volume keys to move and Power to choose.

To open it, hold **volume up** while the phone starts. It also opens by itself when there is nothing to start.

## Where things are

| Place | What is there |
| --- | --- |
| `boot`, `vendor_boot`, `vendor_kernel_boot`, `dtbo` | The kernel and drivers, from Omamobile |
| `init_boot` | This recovery |
| `userdata` | AzulejoOS's own space: a plain GPT with `system` and `data` |

Only two things aren't our own, because Google's bootloader asks for them: the names of the boot partitions, and the format of the boot images. The phone's own partition table is never written: it also lists the radio's calibration, which can't be made again.

The phone's own boot partitions come in pairs (`boot_a`, `boot_b`), because Google's bootloader looks for those names. Both hold the same files.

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

To take it out, write the release's own `init_boot.img` to `init_boot_b`. To go back to the phone's original system, run `fastboot --set-active=a`; if its data was erased, it asks for a factory reset.

## Known limits

- The bootloader must place `init_boot`'s files after the vendor ones. That is documented, and it does on the Pixel 7 Pro.
- The kernel is outside the system, so a system made for another kernel version also needs that version's boot images.
- A phone laid out by an earlier recovery, with systems A and B, is laid out again at the next install, which erases it.
- A kernel update from Omamobile writes `init_boot_b` again, which removes the recovery. Write it again afterwards.
- Wi-Fi, Bluetooth and sound need Google's firmware, which the recovery doesn't install yet. Omamobile's `tools/phone-provision` does, from a Linux computer.
- Only phones Omamobile supports, with an `init_boot` partition: Pixel 7 and later. Other phones need a kernel port first.
- Your files aren't encrypted.
