#!/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
src=$(cd -- "$(dirname -- "$0")/.." && pwd)
resolve=$src/system/image-profile
[[ $(bash "$resolve" cheetah "$src/base/device/cheetah") == $'aarch64\tomamobile-device-cheetah\taudio.json\tlinux-omamobile omamobile-modem lpac omamobile-audio' ]]

fixture=$(mktemp -d)
cleanup() {
  rm -f -- "$fixture/system/"{image-profile,build} "$fixture/device/sample/"{device.json,audio.json} \
    "$fixture/kernel/"{device.conf,SHA256SUMS,images/boot.img}
  rmdir -- "$fixture/system" "$fixture/device/sample" "$fixture/device" "$fixture/kernel/images" "$fixture/kernel" "$fixture"
}
trap cleanup EXIT
mkdir -p "$fixture/system" "$fixture/device/sample" "$fixture/kernel/images"
cp "$resolve" "$src/system/build" "$fixture/system/"
resolve=$fixture/system/image-profile
kernel=$fixture/kernel
cat > "$fixture/device/sample/device.json" <<'EOF'
{
  "codename": "sample",
  "compatible": "example,sample",
  "build": {
    "architecture": "armv7h",
    "devicePackage": "azulejo-device-sample",
    "audioProfile": "audio.json",
    "hardwarePackages": []
  }
}
EOF
printf '{}\n' > "$fixture/device/sample/audio.json"
printf 'CODENAME=sample\nCOMPATIBLE="example,sample"\nPACKAGE=azulejo-device-sample\n' > "$kernel/device.conf"
[[ $(bash "$resolve" sample "$kernel") == $'armv7h\tazulejo-device-sample\taudio.json\t' ]]

reject() {
  local error
  if error=$(bash "$resolve" "$1" "$kernel" 2>&1); then
    echo "accepted an invalid image profile" >&2
    exit 1
  fi
  [[ $error == *"$2"* ]] || { echo "$error" >&2; exit 1; }
}
reject missing "no profile"
reject ../sample "invalid device codename"
printf 'CODENAME=sample\nCODENAME=\nCOMPATIBLE=example,sample\nPACKAGE=azulejo-device-sample\n' > "$kernel/device.conf"
reject sample "CODENAME does not match"
printf 'CODENAME=sample\nCOMPATIBLE=example,other\nPACKAGE=azulejo-device-sample\n' > "$kernel/device.conf"
reject sample "COMPATIBLE does not match"
printf 'CODENAME=other\nCOMPATIBLE=example,sample\nPACKAGE=azulejo-device-sample\n' > "$kernel/device.conf"
reject sample "CODENAME does not match"
printf 'CODENAME=sample\nCOMPATIBLE=example,sample\nPACKAGE=azulejo-device-other\n' > "$kernel/device.conf"
reject sample "PACKAGE does not match"
: > "$kernel/images/boot.img"
(cd "$kernel" && sha256sum device.conf images/boot.img > SHA256SUMS)
if error=$(bash "$fixture/system/build" "$fixture" "$fixture" "$fixture/out" "$kernel" sample 2>&1); then
  echo "started an image build with an incompatible kernel" >&2
  exit 1
fi
[[ $error == *"PACKAGE does not match"* && ! -e $fixture/out ]] || { echo "$error" >&2; exit 1; }
printf 'CODENAME=sample\nCOMPATIBLE=example,sample\nPACKAGE=azulejo-device-sample\n' > "$kernel/device.conf"
(cd "$kernel" && sha256sum device.conf images/boot.img > SHA256SUMS)
if error=$(bash "$fixture/system/build" "$fixture" "$fixture" "$fixture/out" "$kernel" sample 2>&1); then
  echo "started an ARMv7 image build with the ARM64 builder" >&2
  exit 1
fi
[[ $error == *"does not support armv7h yet"* && ! -e $fixture/out ]] || { echo "$error" >&2; exit 1; }
rm -- "$fixture/device/sample/audio.json"
reject sample "audio file is missing"
printf '{"codename":"sample","compatible":"example,sample"}\n' > "$fixture/device/sample/device.json"
reject sample "invalid or incomplete image profile"
