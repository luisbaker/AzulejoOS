#!/bin/bash
# SPDX-License-Identifier: MIT
# azulejo-shell and install, in a temporary home.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
ok() { echo "ok   $1"; }
./install "$t/root"
[[ -f $t/root/usr/lib/azulejo/sdk/qml/Azulejo/qmldir && -f $t/root/usr/share/applications/azulejo.telefone.desktop ]]; ok "install stages the files"
grep -q "^Icon=/usr/lib/azulejo/apps/telefone/icon.svg" "$t/root/usr/share/applications/azulejo.telefone.desktop"; ok "desktop entry"
mkdir -p "$t/stock" "$t/cfg/omarchy/plugins"; echo stock >"$t/stock/mark"
export AZULEJO_TEST=1 AZULEJO_SHARE=$t/root/usr/share/azulejo AZULEJO_STOCK=$t/stock AZULEJO_COMPATIBLE=$t/compatible XDG_CONFIG_HOME=$t/cfg
printf 'google,gs201-cheetah\0google,gs201\0' >"$t/compatible"
d=$t/cfg/omarchy/plugins/omamobile.home
ln -s "$t/stock" "$d"
bin/azulejo-shell enable | grep -q cheetah; ok "enable finds the phone"
grep -q '"cheetah"' "$d/device.json"; [[ -f $d/Home.qml && ! -L $d ]]; ok "plugin in place"
bin/azulejo-shell enable >/dev/null; [[ $(ls -A "$t/cfg/omarchy/plugins") == omamobile.home ]]; ok "enable again leaves nothing behind"
bin/azulejo-shell disable >/dev/null; [[ -f $t/stock/mark && ! -e $d/Home.qml ]]; ok "disable, stock untouched"
rm -rf "$d"; mkdir "$d"; echo mine >"$d/mine"
if bin/azulejo-shell enable 2>/dev/null; then echo "FAIL took over the user's own copy"; exit 1; fi
[[ -f $d/mine ]]; ok "the user's own copy is left alone"
printf 'other,phone\0' >"$t/compatible"; bin/azulejo-shell status | grep -q unknown; ok "unknown phone"
