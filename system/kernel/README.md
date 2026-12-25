# The kernel, built here

**Nothing from here has started on a phone yet.** The image still uses Omamobile's built kernel.

`.github/workflows/kernel.yml` runs by hand, and when something it builds from changes. It gives one artifact, `kernel`: the package `linux-omamobile`, `images/` (boot, init_boot, vendor_boot, vendor_kernel_boot, dtbo), `device.conf`, the settings, `differences.md` and `SHA256SUMS`.

| File | What it does |
| --- | --- |
| `source` | The pinned source, compiler and originals |
| `toolchain` | Fetches the compiler and Android's image tools, each checked by SHA-256 |
| `build` | Kernel, modules, device trees and boot images |
| `package` | The package, with base's PKGBUILD and its tests |
| `check` | Fails unless `boot.img` holds the package's kernel to the byte, and every module is for its release |
| `compare`, `compare.py` | What differs from the originals. It only tells |

## How it is built

- **Source:** [omamobile/linux-omamobile](https://github.com/omamobile/linux-omamobile), tag `kernel-2026.11.24`, commit `00860bdedea4`. There are no patches to add: they are commits there.
- **Settings:** arm64's `defconfig`, then `base/kernel/configs/omamobile.config`, then the release name, as `omamobile kernel --release` does.
- **Compiler:** Omamobile's releases use Android's clang r596125 for x86. This uses the same version, made for ARM computers: another build of it, made with fewer speed-ups, so it is slower and the bytes of the kernel differ. `omamobile kernel --release` refuses ARM computers, so `build` has its steps instead.
- **Boot images:** by `base/bin/omamobile`, unchanged. `boot` and `init_boot` are signed with Android's public test key, as Omamobile's are: an unlocked phone wants a signature there but takes any. It protects nothing.
- **Name:** the release is Omamobile's, as the package's rules need. `uname -v` and `/proc/version` tell them apart: ours says `azulejoos@github`.

## Compared with

Omamobile's release 2026.11.24: its settings (read from inside the kernel), 1828 modules, 10 device trees, the start-up memory and the five images. `differences.md` has the result. Expected: other bytes in the kernel and modules, and no `splash.bgra.gz`, which is Omarchy's logo. Alpine's programs in the start-up memory come from the day's list, checked only by size; `boot-memory.sha256` says which they were.

## Using it in the image

Take the number of a good `kernel` run, put its images on the phone together with the system, and change:

1. `system.yml`, job `image`: add `permissions: {contents: read, actions: read}`, this step after the packages are unpacked, and `kernel` as the last argument of `system/build`:

   ```yaml
   - name: The kernel built here
     env:
       GH_TOKEN: ${{ github.token }}
     run: |
       gh run download RUN_NUMBER -R "$GITHUB_REPOSITORY" -n kernel
       tar -xf kernel.tar && cp kernel/linux-omamobile-*.pkg.tar.zst packages/
   ```

2. `system/build`: `kernel=$(realpath "$4")` before its `cd`; in place of the lines from `base=` to `sha256sum -c --ignore-missing`, `(cd "$kernel" && sha256sum -c --quiet SHA256SUMS)`; and `"$kernel/images/boot.img"` in the two lines that read `images/boot.img`.
3. `system/build-inside`: add `linux-omamobile` to the list of packages that must be our own builds.

Artifacts are deleted after 90 days, so keep the chosen one in a GitHub release. The image's check compares only the release name, which is the same in both kernels: it can't tell if the phone still has Omamobile's `boot.img`.
