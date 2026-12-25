#!/bin/sh
# SPDX-License-Identifier: MIT
# Turns the phone's Wi-Fi on, from the recovery's boot memory.
#   start.sh [start] [--again]
# Prints the interface's name alone on stdout; messages go to stderr.
# Exit codes:
#   0 on                          6 the drivers are not this kernel's, or missing
#   2 wrong use                   7 a driver did not load
#   3 no PCIe controller          8 no interface in time
#   4 no memory pool for Wi-Fi    9 a driver never came back
#   5 no firmware                10 an earlier start never finished: --again tries
# Nothing here runs by itself. A start that hangs the phone loses /run with the
# restart, and the next one is only ever the owner's choice. In one session,
# the mark in /run asks for that choice again.
# No country is set: the base sets none either, and the chip follows its own
# firmware's rules. Nothing is written outside /run, /proc and /sys.
here=/azulejo/wifi
modules=$here/modules
run=/run/azulejo-wifi
firmware=/lib/firmware/brcm/brcmfmac4389c1-pcie.google,gs201-cheetah

say() { echo "wifi: $*" >&2; echo "azulejo-wifi: $*" 2>/dev/null > /dev/kmsg; }
loaded() { grep -q "^$(echo "$1" | tr - _) .* Live " /proc/modules; }

again=
case "$*" in ""|start) ;; --again|"start --again") again=1 ;; *) echo "usage: start.sh [start] [--again]" >&2; exit 2 ;; esac

# Runs a command that may never come back: 124 after $1 seconds. It must not
# hold the caller's pipes, or the caller would wait for it too.
limited() {
  local tries=$(($1 * 5)); shift
  rm -f "$run/status"
  ( "$@"; echo $? > "$run/status" ) < /dev/null > /dev/null 2> "$run/error" &
  while [ ! -s "$run/status" ]; do
    [ "$tries" -gt 0 ] || return 124
    tries=$((tries - 1)); sleep 0.2
  done
  return "$(cat "$run/status")"
}
interface() {
  local dev
  for dev in /sys/class/net/*; do
    case $(readlink -f "$dev/device/driver" 2>/dev/null) in */brcmfmac) echo "${dev##*/}"; return 0 ;; esac
  done
  return 1
}
# The real address, which the bootloader puts in the device tree; without it the
# chip makes up one. Only an ordinary one, as Google's driver checks.
address() {
  local mac from=/proc/device-tree/chosen/config/wlan_mac1
  [ -s "$from" ] || { say "no address from the bootloader"; return; }
  mac=$(tr -d '\0' < "$from" | tr A-F a-f)
  echo "$mac" | grep -qxE '[0-9a-f][048c](:[0-9a-f]{2}){5}' && [ "$mac" != 00:00:00:00:00:00 ] ||
    { say "the bootloader's address is not usable"; return; }
  { ip link set dev "$1" down && ip link set dev "$1" address "$mac"; } 2>/dev/null || say "could not set the phone's address"
}
finish() { # code, message
  [ "$1" = 9 ] || rm -f "$run/started"
  [ -z "$2" ] || say "$2"
  exit "$1"
}

mkdir -p "$run"
if [ -e "$run/started" ] && [ -z "$again" ]; then say "the last start never finished"; exit 10; fi
if name=$(interface); then rm -f "$run/started"; echo "$name"; exit 0; fi

[ -e /sys/bus/platform/devices/14520000.pcie ] || finish 3 "this device tree has no PCIe controller for Wi-Fi"
pool=/proc/device-tree/reserved-memory/wifi-dma-pool
[ -d "$pool" ] || finish 4 "this device tree has no memory pool for Wi-Fi"
# Without the pool the chip could write anywhere in memory.
if [ -e "$pool/status" ]; then
  case $(tr -d '\0' < "$pool/status") in okay|ok) ;; *) finish 4 "the memory pool for Wi-Fi is off" ;; esac
fi
for f in bin txt clm_blob; do [ -s "$firmware.$f" ] || finish 5 "no ${firmware##*/}.$f in /lib/firmware/brcm"; done
[ -s "$modules/load" ] && [ "$(cat "$modules/release")" = "$(uname -r)" ] || finish 6 "the drivers are not for this kernel"
while read -r m; do [ -s "$modules/$m.ko" ] || finish 6 "$m is missing"; done < "$modules/load"
# Where the kernel's own requests look too: brcmfmac asks for its vendor part.
system=/lib/modules/$(uname -r)
mkdir -p "$system" && cp "$modules"/*.ko "$system/" || finish 6 "no room for the drivers"
depmod 2>/dev/null   # it misses modules.builtin, which changes nothing here
[ -s "$system/modules.dep" ] || finish 6 "no list of the drivers"

: > "$run/started"
# Loaded before, but no interface: the chip's driver has to look again.
for m in brcmfmac-wcc brcmfmac; do
  loaded "$m" || continue
  limited 20 rmmod "$(echo "$m" | tr - _)"
  [ $? != 124 ] || finish 9 "$m never came back"
done
while read -r m; do
  loaded "$m" && continue
  limited 30 modprobe "$m"; status=$?
  [ "$status" != 124 ] || finish 9 "$m never came back"
  loaded "$m" || finish 7 "$m did not load ($status): $(cat "$run/error")"
done < "$modules/load"

tries=60
until name=$(interface); do
  [ "$tries" -gt 0 ] || finish 8 "no interface after 30 seconds: see dmesg"
  tries=$((tries - 1)); sleep 0.5
done
address "$name"
say "on: $name"
echo "$name"
finish 0
