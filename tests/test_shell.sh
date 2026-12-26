#!/bin/bash
# SPDX-License-Identifier: MIT
# What `install` stages, in a temporary folder. Builds the programs first,
# unless AZULEJO_BIN names a folder that has them.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
ok() { echo "ok   $1"; }
apps=(apps/*/); apps=("${apps[@]#apps/}"); apps=("${apps[@]%/}")
if [[ -z ${AZULEJO_BIN:-} ]]; then
  cargo build --bins -p azulejo-cli "${apps[@]/#/-pazulejo-}"
  export AZULEJO_BIN=${CARGO_TARGET_DIR:-target}/debug
fi
./install "$t/root"
for a in "${apps[@]}"; do
  d=$t/root/usr/lib/azulejo/apps/$a
  [[ -x $d/bin/azulejo-$a && -f $d/azulejo.json && -f $d/icon.svg ]]
  e=$t/root/usr/share/applications/azulejo.$a.desktop
  grep -qxF "Icon=/usr/lib/azulejo/apps/$a/icon.svg" "$e"
  grep -qxF "Exec=\"/usr/lib/azulejo/apps/$a/bin/azulejo-$a\"" "$e"
  grep -qxF "StartupWMClass=azulejo.$a" "$e"
done
ok "the apps and their desktop entries"
e=$t/root/usr/share/applications/azulejo.telefone.desktop
grep -qxF "Name=Phone" "$e"; grep -qxF "Name[pt]=Telefone" "$e"; ok "names in two languages"
list() { env -u LC_MESSAGES LC_ALL="$1" AZULEJO_SYSTEM_APPS="$t/root/usr/lib/azulejo/apps" XDG_DATA_HOME="$t/data" "$t/root/usr/bin/azulejo" list; }
[[ $(list C | wc -l) == "${#apps[@]}" ]]; ok "the azulejo command finds them"
list C | grep -q "Notes"; list pt_PT.UTF-8 | grep -q "Notas"; ok "and names them in the phone's language"
if ./install relative 2>/dev/null; then echo "FAIL installed to a relative folder"; exit 1; fi
ok "only absolute folders"
