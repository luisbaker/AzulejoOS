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

The native ext4 volume builds GNU libc from its pinned source against the pinned kernel headers. Its boot test runs the dynamically linked `getconf` inside the guest and checks the reported libc version.

The [system workflow](../../.github/workflows/system.yml) also builds `AzulejoOS-native-platform-arm64-virt`, with the [common ARM64 platform](../platform) installed on the native ext4 root. This profile includes the shell, service binaries and every built-in app. It adds `libgcc_s` from the pinned Arm GNU Toolchain archive to complete the direct ELF runtime. The guest verifies that the loader resolves the shell and each app and reports the count. Running the graphical apps still requires the compositor, fonts, libraries loaded at runtime and an owner session.

For changes to the native root, dispatch the native workflow with `platform_run` set to a successful system run. It reuses the platform only when the program sources, packaging inputs and Rust toolchain match.

Set `graphics_test` in the same dispatch to exercise the shell and built-in apps with a headless Wayland compositor under an unprivileged user. The test keeps the shell and modem running, opens one app at a time and waits for a top-level surface with a committed buffer. CI reports the guest RAM in use and the app's RSS at that frame. The runner's Weston, font and input libraries are staged only for this test artifact. The device image still needs its graphical runtime and hardware profile.

CI reuses the built libc runtime when the source inputs, recipe and C toolchain match. The build still boots the resulting image on each run. Its summary reports elapsed time and maximum single-process resident memory on the runner for each phase. The ext4 boot log records guest RAM in use and modem RSS after the modem finishes restarting. The guest RAM figure uses `MemTotal - MemAvailable`.

The result verifies the source build, virtual ARM64 boot, and the modem service's socket and shutdown behavior with no hardware attached. Radio operations and the phone session need separate tests.
