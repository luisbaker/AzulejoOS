#!/bin/bash
# SPDX-License-Identifier: MIT
# Joins simulated Wi-Fi networks (WPA2, WPA3, both) with the example program.
#   cargo build --example connect && sudo tests/hwsim.sh target/debug/examples/connect
# Ends with 0 if all passed, 1 if something failed, 77 if this computer has no
# simulated Wi-Fi (skipped).
set -euo pipefail
skip() { echo "SKIPPED: $*"; exit 77; }
fail() { echo "FAILED: $*"; for f in "$work"/*.log; do echo "--- $f"; tail -n 60 "$f"; done; exit 1; }

[ "$(id -u)" = 0 ] || { echo "run it as root"; exit 1; }
program=$(realpath "${1:?the connect program}")
for t in hostapd wpa_supplicant dnsmasq iw ip modprobe; do command -v "$t" > /dev/null || { echo "$t is missing"; exit 1; }; done
[ ! -d /sys/module/mac80211_hwsim ] || { echo "mac80211_hwsim is already in use"; exit 1; }
modprobe mac80211_hwsim radios=4 2> /dev/null || skip "no mac80211_hwsim module"

work=$(mktemp -d) ap=azulejo-ap phone=azulejo-phone pids=()
clean() {
  trap - EXIT
  [ ${#pids[@]} = 0 ] || kill "${pids[@]}" 2> /dev/null || true
  wait || true
  ip netns del $phone 2> /dev/null || true
  ip netns del $ap 2> /dev/null || true
  sleep 1
  modprobe -r mac80211_hwsim || true
  rm -rf "$work"
}
trap clean EXIT

# The networks and the phone each get their own network namespace: this
# computer's own connection isn't touched, and nothing takes a short cut.
ip netns add $ap; ip netns add $phone
ip -n $ap link set lo up; ip -n $phone link set lo up
if command -v udevadm > /dev/null; then udevadm settle; fi # it may rename them
radios=()
for p in /sys/class/ieee80211/*; do
  if [ "$(basename "$(readlink -f "$p/device/driver")")" = mac80211_hwsim ]; then radios+=("$(basename "$p")"); fi
done
[ ${#radios[@]} = 4 ] || fail "found ${#radios[@]} simulated radios"
names=()
for i in 0 1 2 3; do
  r=${radios[$i]}; names+=("$(ls "/sys/class/ieee80211/$r/device/net" | head -n 1)")
  ip link set "${names[$i]}" down
  if [ "$i" = 0 ]; then iw phy "$r" set netns name $phone; else iw phy "$r" set netns name $ap; fi
done
sta=${names[0]}

network() { # number, name, settings
  local i=$1 dev=${names[$1]}
  { printf 'interface=%s\ndriver=nl80211\nssid=%s\nhw_mode=g\nchannel=%s\nwpa=2\nrsn_pairwise=CCMP\n' "$dev" "$2" "$((i * 5 - 4))"; printf '%s\n' "${@:3}"; } > "$work/ap$i.conf"
  ip netns exec $ap hostapd "$work/ap$i.conf" > "$work/hostapd$i.log" 2>&1 & pids+=($!)
  for _ in $(seq 50); do grep -q AP-ENABLED "$work/hostapd$i.log" && break; sleep 0.2; done
  grep -q AP-ENABLED "$work/hostapd$i.log" || fail "hostapd didn't start network $2"
  ip -n $ap addr add "10.77.$i.1/24" dev "$dev"
  ip netns exec $ap dnsmasq --keep-in-foreground --conf-file=/dev/null --user=root --no-resolv --no-hosts --no-ping --bind-interfaces --except-interface=lo \
    --interface="$dev" --dhcp-range="10.77.$i.10,10.77.$i.50,255.255.255.0,2m" --dhcp-leasefile="$work/leases$i" --dhcp-authoritative --log-dhcp \
    --log-facility=- --pid-file= --address=/azulejo.test/10.77.9.9 > "$work/dnsmasq$i.log" 2>&1 & pids+=($!)
}
network 1 "Azulejo two" 'wpa_key_mgmt=WPA-PSK' 'wpa_passphrase=pass "word" 2'
network 2 "Azulejo three" 'wpa_key_mgmt=SAE' 'ieee80211w=2' 'sae_pwe=2' 'sae_password=password three'
network 3 "Azulejo both" 'wpa_key_mgmt=WPA-PSK SAE' 'ieee80211w=1' 'sae_require_mfp=1' 'wpa_passphrase=password both'
sleep 1
for i in 1 2 3; do kill -0 "${pids[$((i * 2 - 1))]}" 2> /dev/null || fail "dnsmasq $i didn't start"; done

try() { # expected end, password, name, more
  local want=$1 got=0
  echo "== $3 (should end with $want)"
  AZULEJO_PASSWORD=$2 timeout 170 ip netns exec $phone "$program" "$sta" "${@:3}" > "$work/try.log" 2>&1 || got=$?
  cat "$work/try.log"
  [ "$got" = "$want" ] || fail "$3 ended with $got, not $want"
  ! grep -qF -- "$2" "$work/try.log" || fail "the password was shown"
  [ -z "$(ip -n $phone -4 addr show dev "$sta")" ] || fail "the address was left behind"
  [ -z "$(ls /run/azulejo-wpa-*.conf 2> /dev/null)" ] || fail "the settings were left behind"
}
says() { grep -qE -- "$1" "$work/try.log" || fail "didn't say: $1"; }

try 0 'pass "word" 2' "Azulejo two" --resolve azulejo.test --hold 75
says 'Wpa2 Azulejo two$'; says 'Wpa3 Azulejo three$'; says 'Mixed Azulejo both$'
says 'address: 10\.77\.1\.[0-9]+.*router: Some\(10\.77\.1\.1\)'; says 'resolved \[10\.77\.9\.9\]'
[ "$(grep -c DHCPACK "$work/dnsmasq1.log")" -ge 2 ] || fail "the address wasn't renewed"
try 0 'password three' "Azulejo three" --resolve azulejo.test
says 'address: 10\.77\.2\.'
try 0 'password both' "Azulejo both"
says 'address: 10\.77\.3\.'
try 3 'not the password' "Azulejo two"
try 3 'not the password' "Azulejo three"
try 3 'not the password' "Azulejo both"
try 4 'password' "Not there"
echo "PASSED"
