# Common ARM64 platform

The common platform contains the AzulejoOS shell, system programs, service executables and every built-in app under [`apps/`](../../apps). The build uses each app's manifest to install its executable and icon under `/usr/lib/azulejo/apps`, where the shell discovers built-in apps. A missing executable, manifest or icon fails assembly.

The [system workflow](../../.github/workflows/system.yml) builds this layer before assembling a device image. The `AzulejoOS-platform-arm64` artifact contains the compressed filesystem layer, app list, source revision, checksums and ELF dependency list. The sandbox test helper is shipped separately from the filesystem. The Pixel image consumes this same layer and adds the components from its [device profile](../../device/cheetah).

The platform layer needs a runtime filesystem with the ELF loader and libraries, fonts, compositor and service configuration. Some programs load their runtime libraries dynamically or call other programs, so the ELF dependency list covers only direct ELF dependencies. It does not replace a session test. The [native ARM64 build](../native-rootfs) currently exercises boot and modem supervision. Running the common platform there requires supplying and testing its runtime.
