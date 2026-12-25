# Installing on a Pixel 7 Pro

> The way to install is now the [recovery](../recovery/README.md). What follows is for the first version, on top of Omamobile.

**Nobody has done this yet.** The steps come from Omamobile's guide and this repository's code. Report what happens in an issue.

## Before you start

- **Everything on the phone is erased.** To go back, install the phone's original system again with Google's own web tool.
- **Emergency calls (112, 911) don't work.** Carry another phone.
- **The phone's storage isn't encrypted.** Someone who finds it can read it.
- The bootloader must be unlockable: *Settings > System > Developer options > OEM unlocking*. Phones sold by carriers often aren't.
- Turn off the SIM's PIN lock on another phone first: there is no way to type it.
- You need a computer running Linux and about 35 GB free. Omamobile's installer doesn't run on Windows.

## 1. Install Omamobile

Follow [Omamobile's own guide](https://github.com/omamobile/omamobile/blob/main/docs/INSTALL.md) for your release, to the end, including its backup of the radio partitions. Check that Wi-Fi, touch and sound work before going on.

## 2. Install AzulejoOS

In a terminal on the phone, over Wi-Fi:

```sh
sudo pacman -S --needed git base-devel
git clone https://github.com/luisbaker/AzulejoOS
cd AzulejoOS
makepkg -si
azulejo-shell enable
```

`azulejo-shell status` shows whether it is on, and which phone it recognised.

## Going back

```sh
azulejo-shell disable         # Omamobile's home screen again
sudo pacman -R azulejo        # and the package
```

If the screen stays black, connect over USB from the computer (`tools/phone-ssh` in Omamobile's bundle) and run `azulejo-shell disable` as the phone's user. To return to the phone's original system, see Omamobile's guide.
