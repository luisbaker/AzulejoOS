# Making it all our own

AzulejoOS started on top of [Omamobile](https://github.com/omamobile/omamobile), which had already brought Linux to the Pixel 7 Pro. The goal is a system that stands by itself: our own services, our own build, and no other phone project needed to make, install or update it.

It happens **piece by piece**. Each piece is replaced only when ours does the job on a real phone, so the system works all the way through.

## Where each piece comes from

*Updated on 25 December 2026.* **ours**: written here. **built here**: from the copy in [`base/`](../base). **theirs**: downloaded, already built.

| Piece | In the image today | Next step |
| --- | --- | --- |
| Start screen, lock, Settings, apps, SDK | **ours** | |
| Recovery, partitions, installing, Wi-Fi in the recovery | **ours** | |
| Start-up animation | **ours**, not yet seen on a phone | Try it |
| Taking the phone's own firmware from its partitions | **ours** | |
| Modem service: SIM, network, data, texts, calls | built here, in Python | Ours is written in Rust ([`crates/modem`](../crates/modem)). It has to get on a network first |
| Starting the modem's chip | built here | Rewrite in Rust, and faster |
| eSIM | built here, with `lpac` | Carry its commands in our modem service |
| Phone's hardware support: USB, power key, Wi-Fi settings | built here | Move to `device/`, piece by piece |
| Sound, position, cameras, fingerprint | not in the image | Write ours, or bring each in and replace it later |
| Graphics driver (Mesa) | built here, with patches | Send the patches to Mesa, then use Mesa's own |
| Kernel | **theirs** | [Built here](../system/kernel/README.md) already, but not yet started on a phone |
| Boot images | **theirs** | Come with our kernel |
| Kernel source | their repository | Our own copy, with the phone's changes as separate patches on the kernel's main line |
| Windows, keyboard, network manager, system tools | Arch Linux ARM's packages | Stay for now; see below |

## The order

1. **Modem service.** Ours takes the old one's place in the image.
2. **Kernel and boot images** from our own build. After this, making an image downloads nothing from Omamobile.
3. **Starting the modem**, and the rest of the hardware support, in Rust.
4. **Kernel source** in a place of ours, with each change kept small enough to be sent to the Linux kernel.
5. **Sound, position, cameras**, as ours from the start.
6. **Names.** `omamobile` leaves the packages, folders and labels last, as the recovery and the installed phones look for some of them.
7. **The Linux base.** Today it is Arch Linux ARM's packages in one image of ours. Later, our own build of only what we use.

**What stays from others:** the Linux kernel, Mesa and other open source projects that everybody shares. Being our own doesn't mean writing a kernel. It means choosing, building and signing everything ourselves.

**What can't be ours:** the phone's bootloader and the firmware inside its chips. They belong to the maker and are signed. Each phone keeps its own copy, and we never hand them out.

## How to replace a piece

1. Write down what the old one does, and what of it we need.
2. Write ours in Rust, small, with tests that run without a phone.
3. Run it on a real phone next to what the old one did, and note the result in the phone's `README.md`.
4. Change the image to ours, and remove the old one from it **in the same commit**, so it's easy to undo.
5. When nothing uses the old one, delete it from `base/`.
6. Change the table above.

Work copied from Omamobile keeps its licence and its authors' names, also after a file moves. What we rewrite from scratch is ours.
