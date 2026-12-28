# Native ARM64 root filesystem

This virtual target builds a Linux kernel and a minimal AzulejoOS userspace from pinned sources. The initial filesystem contains a boot test. The ext4 volume contains the resident init at `/usr/lib/azulejo/init`. It prepares the kernel filesystems, supervises the modem daemon, and reaps exited children. It waits at least one second between modem launches to limit repeated failures. Both filesystems are assembled without distribution target packages.

The virtual target uses QEMU's ARM64 `virt` machine. The Pixel 7 Pro has a separate kernel, image build and recovery flow. The [device integration plan](../../DOCUMENTATION/DEVICE_INTEGRATION_PLAN.md) tracks adding the full userspace and device-specific components.

## Build and boot

On an ARM64 Linux build host, install the kernel and glibc build tools, e2fsprogs, fakeroot, QEMU, Rustup, and the pinned Rust target from [the source record](sources). The [CI workflow](../../.github/workflows/native-rootfs.yml) lists the host packages and runs both commands from the repository root.

```sh
. system/native-rootfs/sources
rustup toolchain install "$rust_version" --profile minimal --target "$rust_target"
bash system/native-rootfs/build out-native
bash system/native-rootfs/test out-native
```

The test verifies artifact checksums and boots twice. The initial filesystem checks the release identity, binary architecture and the modem daemon's status and orderly shutdown. The kernel then boots directly from ext4 and runs the resident init in verification mode. This mode checks the modem status with zero hardware channels, kills the daemon, verifies that init restarts it despite the stale socket, requests status again and checks that shutdown removes the socket. The guest powers off after each check.

`out-native` contains the virtual kernel, `rootfs.cpio.gz`, the `azulejo-virt.ext4` volume, boot logs, source record and checksums. The source record identifies the project revision, dependency lock, kernel archive and toolchains. Use these artifacts with the virtual target.

The [recovery boot script](../../recovery/image/hook.sh) can hand off to the native init from an installed AzulejoOS root. The [hook test](../../recovery/image/tests/hook_test.sh) covers the existing boot path, the native path and the disk safety checks. A device-specific image and a physical boot check are still required for the Pixel.

The [common ARM64 platform](../platform) contains the shell, service executables and built-in apps. The native ext4 volume builds GNU libc from its pinned source against the pinned kernel headers. Its boot test runs the dynamically linked `getconf` inside the guest and checks the reported libc version. The common platform still needs its other runtime libraries, a compositor and the owner session before it can run here.

CI reuses the built libc runtime when the source inputs, recipe and C toolchain match. The build still boots the resulting image on each run. Its summary reports elapsed time and maximum single-process resident memory on the runner for each phase. The ext4 boot log records guest RAM in use and modem RSS after the modem finishes restarting. The guest RAM figure uses `MemTotal - MemAvailable`.

The result verifies the source build, virtual ARM64 boot, and the modem service's socket and shutdown behavior with no hardware attached. Radio operations and the phone session need separate tests.
