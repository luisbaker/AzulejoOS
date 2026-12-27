# Native ARM64 root filesystem

This virtual target builds a Linux kernel and a minimal AzulejoOS initial filesystem from pinned sources. Its first userspace process checks the release identity and ARM64 binary, starts the modem daemon with zero hardware channels, and requests status over its Unix socket. It verifies that the response shows an unavailable modem and no SIMs, then stops the process and powers off. The archive uses no distribution root filesystem or target packages.

The virtual target uses QEMU's ARM64 `virt` machine. The Pixel 7 Pro has a separate kernel, image build and recovery flow. The [device integration plan](../../DOCUMENTATION/DEVICE_INTEGRATION_PLAN.md) tracks adding the full userspace and device-specific components.

## Build and boot

On an ARM64 Linux build host, install a C toolchain, kernel build tools, e2fsprogs, fakeroot, QEMU, Rustup, and the pinned Rust target from [the source record](sources). The [CI workflow](../../.github/workflows/native-rootfs.yml) lists the host packages and runs both commands from the repository root.

```sh
. system/native-rootfs/sources
rustup toolchain install "$rust_version" --profile minimal --target "$rust_target"
bash system/native-rootfs/build out-native
bash system/native-rootfs/test out-native
```

The test verifies artifact checksums and boots twice, once from the compressed initial filesystem and once directly from the ext4 volume. Each boot must print `AzulejoOS native ARM64 rootfs ready` after the modem daemon exits successfully and removes its socket. The test also checks that the kernel mounted the ext4 root.

`out-native` contains the virtual kernel, `rootfs.cpio.gz`, the `azulejo-virt.ext4` volume, boot logs, source record and checksums. The source record identifies the project revision, dependency lock, kernel archive and toolchains. Use these artifacts with the virtual target. The Pixel needs a recovery and an init that support its boot flow.

The result verifies the source build, virtual ARM64 boot, and the modem service's socket and shutdown behavior with no hardware attached. Radio operations and the phone session need separate tests.
