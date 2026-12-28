# Screen off, power button, and sleep

How AzulejoOS blanks the display, handles the power button, and puts the phone to sleep without breaking calls, audio, or debugging.

## Display and touch

Turning the screen off is **real hardware blanking**, never a black window:

1. Inhibit touchscreen input and ask the shell to lock as soon as the display starts dimming.
2. Fade the backlight to zero and blank the panel through `/sys/class/backlight/*/bl_power`.
3. Give the shell a short period to present the lock screen before switching the compositor output off over `zwlr_output_power_v1`.

On wake, the output turns on, the panel unblanks, and the backlight fades to its previous level. Touch input then resumes. The idle timer starts again. Less Motion uses a shorter fade in both directions.

### Idle timeout

`azulejo-power` uses the Wayland `ext_idle_notifier_v1` protocol with the timeout read from `screenOff` in `~/.config/azulejo/start.json` (default 60 seconds, clamped to 5–3600 s). Changing the value in Settings sends `settings` to `azulejo-power` to reset the timer immediately.

## Power button

- `systemd-logind` ignores short and long power key presses (`HandlePowerKey=ignore`, `HandlePowerKeyLongPress=ignore`). Long-press hardware reset stays in the PMIC.
- `labwc` binds `XF86PowerOff` to `None` so it does not compete with `azulejo-power`.
- `azulejo-power` reads `KEY_POWER` directly from `/dev/input/event*` (non-blocking).
- A short press wakes a dark display immediately or locks and dims a lit display on release. Holding the button for 650 ms with the display lit opens the shell's power menu. Releasing after the menu opens does not turn off the screen.
- After waking from sleep due to the power button (verified via `/sys/power/pm_wakeup_irq` and `/proc/interrupts`), a 1.5-second echo window prevents a late press event from immediately turning the screen back off.
- Restart and turn off require confirmation. When the phone is locked, choosing either option opens the PIN screen before confirmation. After confirmation, the existing splash closes the AzulejoOS mark before the shell requests the action through systemd.

## System sleep (`s2idle` vs `deep`)

On the Pixel 7 Pro (`gs201`), the kernel advertises `[s2idle] deep` in `/sys/power/mem_sleep`, but `deep` (PSCI `SYSTEM_SUSPEND`) does not have a Linux `SYS_SLEEP` sequence yet and does not wake. Systemd is therefore configured with `MemorySleepMode=s2idle` (`10-omamobile.conf`).

### Wake sources

- **Enabled:** `gpio-keys` (power button), RTC alarm (for clock alarms and tests), and the modem (`cp2ap_wakeup` for incoming calls and texts).
- **Disabled:** touchscreen SPI wake (`power/wakeup = disabled` via udev rule) so pocket touches do not wake the phone.

### What keeps a dark phone awake

Before entering sleep (and enforced again as `ExecStartPre=/usr/bin/azulejo-power may-sleep` on `systemd-suspend.service`), sleep is refused whenever:

1. **The screen is on** (`bl_power == 0`).
2. **A call is active or ringing** (from `/run/azulejo-modem/state.json`). An incoming ring also lights the screen once. So does an alarm (from `/run/azulejo-alarms/state.json`), for ten minutes at most.
3. **Sound is playing or recording** (`RUNNING` in `/proc/asound/card*/pcm*/sub*/status`).
4. **A package install or system inhibitor is active** (such as `systemd-inhibit` block locks or active package updates).
5. **The USB cable is connected to a computer** (`/sys/class/udc/*/state == configured`), so debugging sessions are never dropped. Plain wall chargers do not configure the USB gadget and do not block sleep. (For explicit cable tests, touching `/run/azulejo-sleep-anyway` overrides the USB rule until removed or rebooted.)
6. **A kernel wakeup source is currently busy** (e.g. an active modem PCIe link transaction).

When sleep is refused, `azulejo-power` backs off exponentially (10 s → 20 s → 40 s → 60 s cap) instead of hammering `systemctl suspend`.

### Hardware sleep hooks

- **Wi-Fi (`omamobile-sleep`):** unloads `brcmfmac_wcc`, `brcmfmac`, and `pcie_gs201` before suspend and reloads via `omamobile-wifi.service` on resume unless `/etc/omamobile/wifi-keep-across-sleep` is enabled and verified on the running kernel.
- **Modem (`omamobile-modem-sleep-policy`):** on Pixel 7 Pro with a kernel that includes the early PCIe link sleep guard (`gs201_pcie_cp_pm_notify`), the modem's sleep inhibitor is skipped so the phone may enter `s2idle` while registered and wake on calls/texts.

## Safe suspend test (manual, over USB)

Because suspending drops USB, always arm an RTC wake alarm before testing sleep:

```sh
# On the phone as root (allow sleep over USB temporarily, wake in 20 s):
touch /run/azulejo-sleep-anyway
cat /sys/power/suspend_stats/success /sys/power/suspend_stats/fail
rtcwake -m no -s 20
systemctl suspend
# Wait ~25 s for USB to return, then check:
rm -f /run/azulejo-sleep-anyway
cat /sys/power/suspend_stats/success /sys/power/suspend_stats/fail /sys/power/pm_wakeup_irq
journalctl -b -u systemd-suspend -n 30 --no-pager
```

A healthy cycle increments `suspend_stats/success` by 1, leaves `fail` unchanged, logs the RTC wake IRQ, and brings Wi-Fi and mobile data back cleanly.
