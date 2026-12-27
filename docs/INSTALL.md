# Installing on a Pixel 7 Pro

**For the Pixel 7 Pro (`cheetah`) only.** Another model needs [its own port](PORTING.md) first.

> [!WARNING]
> Everything on the phone is erased. Emergency calls (112, 911) don't work, and your files aren't encrypted. Read [TESTING.md](TESTING.md) first.

## What you need

- A Pixel 7 Pro with *Settings > System > Developer options > OEM unlocking* available. Phones sold by carriers often don't have it.
- A computer with a browser, a USB cable, and Google's [platform tools](https://developer.android.com/tools/releases/platform-tools) for `fastboot`.
- About 2 GB free.
- The SIM's PIN lock turned off, on another phone: there's no way to type it yet.

## 1. Unlock

This erases the phone. With it in fastboot mode (hold **volume down** and **power**):

```sh
fastboot flashing unlock
```

Choose *Unlock* on the phone.

## 2. Get the files

| File | From |
| --- | --- |
| `azulejo-recovery-cheetah.img` | The last good run of the [recovery workflow](https://github.com/luisbaker/AzulejoOS/actions/workflows/recovery.yml), under *Artifacts*. GitHub asks you to sign in |
| `AzulejoOS-cheetah.img.zst` and its `.sha256` | The [latest release](https://github.com/luisbaker/AzulejoOS/releases) |
| `boot.img`, `vendor_boot.img`, `vendor_kernel_boot.img`, `dtbo.img` | [Omamobile's release 2026.11.24](https://github.com/omamobile/omamobile/releases) for `cheetah`. Only until [our own kernel](OURS.md) takes their place |

They have to be of these versions: the system only starts with the kernel it was made for.

## 3. Write the recovery

In fastboot mode. This uses the phone's second side and leaves the first as it was:

```sh
fastboot flash boot_b boot.img
fastboot flash vendor_boot_b vendor_boot.img
fastboot flash vendor_kernel_boot_b vendor_kernel_boot.img
fastboot flash dtbo_b dtbo.img
fastboot flash init_boot_b azulejo-recovery-cheetah.img
fastboot --set-active=b
fastboot reboot
```

**Never write** `bootloader`, `radio`, `vbmeta`, `persist`, `efs`, `modem` or `devinfo`.

If the phone goes back to fastboot instead of starting, write down what it says and open an issue. `fastboot --set-active=a` starts the original system again; it asks for a factory reset.

## 4. Install the system

1. The recovery opens. Leave the cable in.
2. Open `http://172.16.42.1` on the computer.
3. **Save the radio's partitions.** Use the **USB diagnostics code** under **More** on the phone. They hold the phone's IMEI and calibration, and can't be made again. Keep them private.
4. On the phone, choose **install over USB**. In the browser, choose `AzulejoOS-cheetah.img.zst`, paste its SHA-256 and start the install within three minutes. Read the phone's warning before confirming.
5. After the write, choose **set up AzulejoOS** on the phone to create the account, then **start AzulejoOS**.

The first start takes longer: the phone takes the firmware for Wi-Fi and the modem from its own partitions.

## Updating

Hold **volume up** while the phone starts, and repeat steps 4 and 5. Use the same user name to keep using your existing home folder.

## Going back

Install the phone's original system with Google's [web tool](https://flash.android.com). It erases everything again.
