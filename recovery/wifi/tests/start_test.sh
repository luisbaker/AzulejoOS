#!/bin/sh
# SPDX-License-Identifier: MIT
# Runs start.sh on a pretend phone: the order, each exit code, and that a start
# that hung is not repeated unless asked. Needs bash's or busybox's sh.
set -u
here=$(cd "$(dirname "$0")/.." && pwd); t=$(mktemp -d); trap 'rm -rf "$t"' EXIT; bad=0
# Pretend commands as functions, because busybox takes its own before PATH's.
cat > "$t/functions" <<E2
uname() { echo 7.3-test; }
depmod() { echo x > "$t/lib/modules/7.3-test/modules.dep"; }
ip() { echo "ip \$*" >> "$t/log"; }
readlink() { cat "\$2" 2>/dev/null; }
sleep() { command sleep 0.01; }
rmmod() { echo "rmmod \$*" >> "$t/log"; grep -v "^\$1 " "$t/proc/modules" > "$t/left"; cat "$t/left" > "$t/proc/modules"; }
modprobe() {
  echo "modprobe \$1" >> "$t/log"
  [ ! -e "$t/hangs.\$1" ] || command sleep 60
  [ ! -e "$t/fails.\$1" ] || { echo "no such device" >&2; return 1; }
  echo "\$(echo "\$1" | tr - _) 1 0 - Live 0x0" >> "$t/proc/modules"
  [ "\$1" != brcmfmac-wcc ] || [ -e "$t/silent" ] || { mkdir -p "$t/sys/class/net/wlan0/device"; echo /drivers/brcmfmac > "$t/sys/class/net/wlan0/device/driver"; }
}
E2
{ cat "$t/functions"; sed "s#/azulejo/wifi#$t/wifi#; s#=/run/#=$t/run/#; s#/sys/#$t/sys/#g; s#/proc/#$t/proc/#g; s#=/lib/#=$t/lib/#; s#/dev/kmsg#$t/kmsg#" "$here/start.sh"; } > "$t/start.sh"
reset() {
  rm -rf "$t/sys" "$t/proc" "$t/lib" "$t/run" "$t/wifi" "$t"/hangs.* "$t"/fails.* "$t/silent"
  mkdir -p "$t/sys/bus/platform/devices/14520000.pcie" "$t/sys/class/net/usb0" "$t/proc/device-tree/reserved-memory/wifi-dma-pool" \
    "$t/proc/device-tree/chosen/config" "$t/lib/firmware/brcm" "$t/wifi/modules"
  printf '3C:28:6D:01:02:03\0' > "$t/proc/device-tree/chosen/config/wlan_mac1"
  for f in bin txt clm_blob; do echo x > "$t/lib/firmware/brcm/brcmfmac4389c1-pcie.google,gs201-cheetah.$f"; done
  : > "$t/proc/modules"; echo 7.3-test > "$t/wifi/modules/release"
  for m in phy-gs201-pcie pcie-gs201 brcmfmac brcmfmac-wcc; do echo x > "$t/wifi/modules/$m.ko"; echo $m; done > "$t/wifi/modules/load"
}
try() { # name, code, output, arguments
  name=$1 code=$2 output=$3; shift 3; : > "$t/log"
  got=$(sh "$t/start.sh" "$@" 2> "$t/err"); status=$?
  [ "$status" = "$code" ] && [ "$got" = "$output" ] || { echo "FAIL $name: $status '$got', not $code '$output'"; cat "$t/err" "$t/log"; bad=1; }
}
want() { grep -q -- "$1" "$t/log" || { echo "FAIL $name: no '$1'"; cat "$t/log"; bad=1; }; }
never() { grep -q -- "$1" "$t/log" && { echo "FAIL $name: '$1' happened"; cat "$t/log"; bad=1; }; }
order() { [ "$(sed -n 's/^modprobe //p' "$t/log" | tr '\n' ' ')" = "$1" ] || { echo "FAIL $name: order"; cat "$t/log"; bad=1; }; }
tree=$t/proc/device-tree

reset; try start 0 wlan0 start; order "phy-gs201-pcie pcie-gs201 brcmfmac brcmfmac-wcc "
want "ip link set dev wlan0 address 3c:28:6d:01:02:03"
try "already on" 0 wlan0; never modprobe
reset; try "wrong use" 2 "" stop; never modprobe
reset; rmdir "$t/sys/bus/platform/devices/14520000.pcie"; try "no controller" 3 ""; never modprobe
reset; rmdir "$tree/reserved-memory/wifi-dma-pool"; try "no pool" 4 ""; never modprobe
reset; printf 'disabled\0' > "$tree/reserved-memory/wifi-dma-pool/status"; try "pool off" 4 ""; never modprobe
reset; printf 'okay\0' > "$tree/reserved-memory/wifi-dma-pool/status"; try "pool on" 0 wlan0
reset; rm "$t"/lib/firmware/brcm/*.txt; try "no firmware" 5 ""; never modprobe
reset; echo 7.4 > "$t/wifi/modules/release"; try "another kernel" 6 ""; never modprobe
reset; rm "$t/wifi/modules/brcmfmac.ko"; try "a driver missing" 6 ""; never modprobe
reset; : > "$t/fails.pcie-gs201"; try "a driver fails" 7 ""; never "modprobe brcmfmac"
grep -q "no such device" "$t/err" || { echo "FAIL a driver fails: no reason"; bad=1; }
rm "$t/fails.pcie-gs201"; try "again after a failure" 0 wlan0; order "pcie-gs201 brcmfmac brcmfmac-wcc "
reset; : > "$t/silent"; try "no interface" 8 ""
rm "$t/silent"; try "again without one" 0 wlan0; want "rmmod brcmfmac_wcc"; order "brcmfmac brcmfmac-wcc "
reset; : > "$t/hangs.pcie-gs201"; try "a driver hangs" 9 ""
rm "$t/hangs.pcie-gs201"; try "not by itself" 10 ""; never modprobe
try "when asked" 0 wlan0 start --again; try "then as usual" 0 wlan0
reset; printf '02:00:00:00:00:01\0' > "$tree/chosen/config/wlan_mac1"; try "made-up address" 0 wlan0; never address
reset; printf '01:00:5e:00:00:01\0' > "$tree/chosen/config/wlan_mac1"; try "group address" 0 wlan0; never address
reset; rm "$tree/chosen/config/wlan_mac1"; try "no address" 0 wlan0; never address
[ $bad = 0 ] && echo "wifi start: all passed"
exit $bad
