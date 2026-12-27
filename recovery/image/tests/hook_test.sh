#!/bin/sh
# SPDX-License-Identifier: MIT
# Runs hook.sh with pretend commands: which way it goes, and that it never
# formats or starts anything it should not. Needs bash's or busybox's sh.
set -u
here=$(cd "$(dirname "$0")/.." && pwd); t=$(mktemp -d); trap 'rm -rf "$t"' EXIT; bad=0
mkdir -p "$t/bin" "$t/run" "$t/azulejo" "$t/newroot/usr/lib/systemd" "$t/newroot/usr/lib/azulejo" "$t/newroot/etc"
sed "s#/azulejo/recovery#$t/azulejo/recovery#g; s#/run/#$t/run/#g; s#/newroot#$t/newroot#g; s#exec switch_root#$t/bin/switch_root#; s#kill -9 -1#: kill#; s#sleep 1#:#" "$here/hook.sh" > "$t/hook.sh"
printf '#!/bin/sh\necho "LOOPS"; exit $(cat %s/map)\n' "$t" | sed "s#LOOPS#$t/system $t/data#" > "$t/azulejo/recovery"
for c in e2fsck resize2fs mount umount losetup mke2fs dumpe2fs switch_root; do
  printf '#!/bin/sh\necho "%s $*" >> %s/log\n[ -f %s/%s.fails ] && exit $(cat %s/%s.fails)\nexit 0\n' $c "$t" "$t" $c "$t" $c > "$t/bin/$c"
done
chmod +x "$t"/bin/* "$t/azulejo/recovery"
try() {
  : > "$t/log"
  ( PATH="$t/bin:$PATH"; say() { echo "say $*" >> "$t/log"; }; ufs_ro_pass() { :; }
    ufs_unguarded() { cat "$t/unguarded"; }; boot_root() { echo boot_root >> "$t/log"; }
    # Functions, because busybox takes its own mount before any in PATH.
    for c in e2fsck resize2fs mount umount losetup mke2fs dumpe2fs; do eval "$c() { \"$t/bin/$c\" \"\$@\"; }"; done
    . "$t/hook.sh"; azulejo_start )
  [ -e "$t/run/omamobile-resizing" ] && { echo "FAIL $1: the disk mark was left behind"; bad=1; }
}
want() { grep -q -- "$2" "$t/log" || { echo "FAIL $1: no '$2'"; cat "$t/log"; bad=1; }; }
never() { grep -q -- "$2" "$t/log" && { echo "FAIL $1: '$2' happened"; cat "$t/log"; bad=1; }; }
reset() { rm -f "$t"/*.fails "$t/newroot/usr/lib/azulejo/init" "$t/newroot/etc/os-release"; echo 0 > "$t/map"; : > "$t/unguarded"; printf '#!/bin/sh\n' > "$t/newroot/usr/lib/systemd/systemd"; chmod +x "$t/newroot/usr/lib/systemd/systemd"; head -c 2097152 /dev/zero > "$t/data"; }

reset; try start; want start "switch_root .* /usr/lib/systemd/systemd$"; never start mke2fs
reset; echo 1 > "$t/dumpe2fs.fails"; try "first start"; want "first start" "mke2fs -q"; want "first start" switch_root
reset; echo 1 > "$t/dumpe2fs.fails"; printf photos | dd of="$t/data" bs=1 seek=5000 conv=notrunc 2>/dev/null
try "damaged data"; never "damaged data" mke2fs; never "damaged data" switch_root
reset; echo 3 > "$t/map"; try "no AzulejoOS"; want "no AzulejoOS" boot_root; never "no AzulejoOS" mount
reset; echo 1 > "$t/map"; try "no active system"; never "no active system" boot_root; never "no active system" mount
reset; echo 4 > "$t/e2fsck.fails"; try "broken system"; never "broken system" switch_root; want "broken system" losetup
reset; echo "sda9 (efs)" > "$t/unguarded"; try "unguarded radio"; never "unguarded radio" switch_root; want "unguarded radio" "umount"
reset; rm "$t/newroot/usr/lib/systemd/systemd"; try "empty system"; never "empty system" switch_root
printf '#!/bin/sh\n' > "$t/newroot/usr/lib/azulejo/init"
chmod +x "$t/newroot/usr/lib/azulejo/init"
printf 'ID=another\n' > "$t/newroot/etc/os-release"
try "wrong identity"; never "wrong identity" switch_root
printf 'ID=azulejoos\n' > "$t/newroot/etc/os-release"
try "native system"; want "native system" "switch_root .* /usr/lib/azulejo/init$"; never "native system" mke2fs
echo "sda9 (efs)" > "$t/unguarded"
try "unguarded radio with native system"; never "unguarded radio with native system" switch_root
[ $bad = 0 ] && echo "hook: all passed"
exit $bad
