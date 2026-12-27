# --- AzulejoOS (SPDX-License-Identifier: MIT) ---
# The recovery shows when volume up is held, when asked for, or when there is
# nothing to start. The system is in AzulejoOS's own partitions, inside
# userdata; a base installed straight on userdata still starts as before.
azulejo_start() {
  local status
  # The base restarts a phone that no computer answers, but never while this
  # file exists: not in the middle of work on the disk.
  : > /run/omamobile-resizing
  azulejo_try; status=$?
  rm -f /run/omamobile-resizing
  return "$status"
}
azulejo_try() {
  local system data status open pair init
  pair=$(/azulejo/recovery map); status=$?
  if [ "$status" = 3 ]; then rm -f /run/omamobile-resizing; boot_root; return 1; fi
  [ "$status" = 0 ] || { say "azulejo: no system to start"; return 1; }
  system=${pair% *} data=${pair#* }
  status=0; e2fsck -p "$system" >/dev/null 2>&1 || status=$?
  [ "$status" -le 1 ] || { say "azulejo: the system's disk needs a repair ($status)"; azulejo_unmap; return 1; }
  # The image is smaller than its partition; this grows it once.
  resize2fs "$system" >/dev/null 2>&1 || { e2fsck -f -p "$system" >/dev/null 2>&1; resize2fs "$system" >/dev/null 2>&1; }
  mkdir -p /newroot
  mount -t ext4 -o rw,relatime "$system" /newroot || { say "azulejo: cannot mount the system"; azulejo_unmap; return 1; }
  if [ -x /newroot/usr/lib/systemd/systemd ]; then
    init=/usr/lib/systemd/systemd
  elif [ -x /newroot/usr/lib/azulejo/init ] && grep -qsx 'ID=azulejoos' /newroot/etc/os-release; then
    init=/usr/lib/azulejo/init
  else
    say "azulejo: no system in there"; azulejo_unmap; return 1
  fi
  # The owner's things: made only where the installer left nothing at all.
  if ! dumpe2fs -h "$data" >/dev/null 2>&1; then
    if [ "$(head -c 1048576 "$data" | tr -d '\0' | wc -c)" != 0 ]; then
      say "azulejo: your data can't be read; nothing was changed"; azulejo_unmap; return 1
    fi
    mke2fs -q -t ext4 -L azulejo-data "$data" || { say "azulejo: cannot prepare the data"; azulejo_unmap; return 1; }
  fi
  status=0; e2fsck -p "$data" >/dev/null 2>&1 || status=$?
  [ "$status" -le 1 ] || { say "azulejo: your data needs a repair ($status)"; azulejo_unmap; return 1; }
  mkdir -p /newroot/home
  mount -t ext4 -o rw,relatime "$data" /newroot/home || { say "azulejo: cannot mount your data"; azulejo_unmap; return 1; }
  # The base's own last check: nothing outside the allowlist may be writable.
  ufs_ro_pass
  open=$(ufs_unguarded)
  if [ -n "$open" ]; then
    say "azulejo: writable outside the allowlist: $(echo "$open" | tr '\n' ' ')"
    azulejo_unmap; return 1
  fi
  say "azulejo: starting the system"
  rm -f /run/omamobile-resizing
  kill -9 -1 2>/dev/null
  sleep 1
  for m in /dev /proc /sys /run; do mkdir -p "/newroot$m" && mount --move "$m" "/newroot$m"; done
  exec switch_root /newroot "$init"
}
azulejo_unmap() {
  umount /newroot/home 2>/dev/null
  umount /newroot 2>/dev/null
  for l in "$system" "$data"; do losetup -d "$l" 2>/dev/null; done
}
azulejo_main() {
  local status
  mount -t pstore pstore /sys/fs/pstore 2>/dev/null
  # The storage shows up a moment after the kernel starts.
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    grep -qsx PARTNAME=userdata /sys/class/block/*/uevent && break
    sleep 0.5
  done
  # "always": for work on the phone, made with --add. The menu starts the system.
  [ -e /azulejo/always ] || /azulejo/recovery wanted || azulejo_start
  : > /run/azulejo-recovery
  while true; do
    /azulejo/recovery run; status=$?
    sync
    case $status in
      10) azulejo_start; say "azulejo: the system did not start" ;;
      11) reboot -f ;;
      12) /usr/local/bin/reboot-to bootloader; sleep 5; reboot -f ;;
      13) poweroff -f ;;
      *) sleep 2 ;;
    esac
  done
}
