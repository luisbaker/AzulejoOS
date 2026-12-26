# System architecture

How AzulejoOS boots, what runs on the phone, who owns each piece, and where files and sockets live. Where it is going, with more phones and old apps, is in [PLATFORM.md](PLATFORM.md).

## Boot chain

1. **Phone bootloader** (stock, unlocked) starts the boot image and recovery. There is no custom bootloader.
2. **Recovery** (`recovery/`) installs or repairs the system over USB without requiring extra partitions, and writes first-boot owner choices (username, password hash, timezone) to `/etc/omamobile/firstboot.conf`.
3. **Kernel & initramfs** mount the root filesystem and start `systemd`.
4. **Start-up picture** (`azulejo-splash.service`) draws directly on KMS before the desktop session exists, with `Nice=-10` so boot work does not make it stutter.
5. **Early one-shot services** (run as `root` after `local-fs.target`):
   - `azulejo-firstboot.service` — creates the owner account (groups `wheel,audio,video,input`), sets timezone/hostname, enables `azulejo-session@<user>.service`, and removes `firstboot.conf`.
   - `azulejo-firmware.service` — copies Wi-Fi and Bluetooth firmware from the phone's own partitions into `/usr/lib/firmware/brcm/` on first boot.
   - `azulejo-modem.service` — prepares the modem's own firmware and properties from the phone's partitions before the modem starts.
6. **Hardware & radio daemons** (run as `root`):
   - `omamobile-modem.service` — brings up the S5300 modem chip and RAM copies of NV (being replaced in Rust: [OURS.md](OURS.md)).
   - `azulejo-modemd.service` — our Rust modem daemon (`crates/modem`), talking to `/dev/umts_ipc*` and managing SIMs, registration, mobile data (`rmnet*`), texts, and calls.
   - `NetworkManager.service` + `wpa_supplicant.service` — Wi-Fi (`rmnet*` is marked unmanaged in `/usr/lib/NetworkManager/conf.d/90-azulejo-modem.conf` so `azulejo-modemd` owns mobile data exclusively).
   - `systemd-networkd` + `systemd-resolved` + `systemd-timesyncd` — USB gadget network (`usb0`, giving the host computer `172.16.42.2` without internet routing) and network time.
   - `azulejo-debug.socket` — optional root SSH on `usb0:2222`, inactive unless `/home/.azulejo/debug/authorized_keys` is non-empty ([DEBUG.md](DEBUG.md)).
7. **User session** (`azulejo-session@<user>.service` on `tty1`):
   - Waits for the real DRM display driver (`gs-decon`, not `simple-framebuffer`), then tells `azulejo-splash release` to hand over KMS.
   - Starts `labwc` (Wayland compositor) with `/usr/share/azulejo/labwc/rc.xml` and session script `/usr/lib/azulejo/desktop`.
   - Falls back to software rendering (`WLR_RENDERER=pixman`) only if the GPU compositor exits immediately.
8. **Inside the session** (`/usr/lib/azulejo/desktop`):
   - Sets display scale (`wlr-randr --scale 3`).
   - Starts `azulejo-splash window` (Wayland overlay fading out once `azulejo.start` appears).
   - Starts `azulejo-keyboard` (on-screen keyboard), or `squeekboard` when ours keeps ending ([KEYBOARD.md](KEYBOARD.md)).
   - Starts `azulejo-chrome`: the bars that the window in front doesn't draw itself. None over the start screen, the status bar over apps made with the SDK, both over other programs; and the volume while a volume key is used in an app.
   - Starts `azulejo-power run` (power button, idle timeout, display blanking, auto-sleep).
   - Starts and supervises `azulejo-shell` (start screen, live tiles, status bar, lock screen, quick settings, Settings). Shell exits lead to a restart inside the same compositor session, with longer waits after repeated quick exits.

## Privileges and boundaries

| Component | Runs as | Key permissions / rules |
| --- | --- | --- |
| `azulejo-modemd` | `root` | Owns `/dev/umts_ipc*`, `rmnet*` interfaces, `/run/azulejo-modem/` |
| `azulejo-splash` (KMS) | `root` | Direct DRM/KMS access during boot |
| Installed apps | Owner user, in namespaces of their own | `azulejo-sandbox` starts them; no capabilities, one socket to `azulejo-system` |
| `azulejo-shell`, `azulejo-power`, `azulejo-system`, built-in apps | Owner user (`uid >= 1000`) | Groups: `wheel`, `audio`, `video`, `input` |
| Polkit (`/usr/share/polkit-1/rules.d/50-azulejo.rules`) | `polkitd` | Allows local active `wheel` user to set timezone, NTP, and power actions without a password |
| Udev rules | `systemd-udevd` | Grants `video` write access to backlight (`bl_power`), `input` write access to touchscreen `inhibited`, disables touchscreen wake |

Third-party apps and the built-in Browser run under the owner account in a sandbox and use `azulejo-system` for brokered operations. Other built-in apps run directly in the owner session. [Security model](SECURITY.md)

## Key paths on the phone

| Path | Purpose |
| --- | --- |
| `/usr/bin/azulejo-*` | System binaries (`azulejo-shell`, `azulejo-modemd`, `azulejo-power`, `azulejo-splash`, `azulejo-session`, etc.) |
| `/usr/lib/azulejo/apps/<name>/` | Built-in apps (`bin/`, `azulejo.json`, `icon.svg`) |
| `/usr/share/azulejo/labwc/rc.xml` | Compositor rules (maximize apps, server decorations off, power button delegated to `azulejo-power`) |
| `/run/azulejo-modem/state.json` | Public modem state snapshot (readable by shell and apps, no private radio IDs) |
| `/run/azulejo-modem/socket` | Unix stream socket for modem requests and live state subscriptions |
| `$XDG_RUNTIME_DIR/azulejo-power` | Unix datagram socket for screen/power commands |
| `~/.config/azulejo/start.json` | User settings (accent, scale, language, `screenOff` timeout, tiles, lock picture) |
| `/home/.azulejo/debug/` | Optional USB debug keys (`authorized_keys`, `host_key`), preserved across updates |
| `/home/.azulejo/kept/` | Messages, alarms, Wi-Fi networks, Bluetooth pairings, SIM and sound choices. `azulejo-keep` shows them at their usual places before any service starts, so a new system finds them |

## What is ours vs external

See [OURS.md](OURS.md) for the exact status of every remaining external package and the step-by-step plan to replace `base/`.
