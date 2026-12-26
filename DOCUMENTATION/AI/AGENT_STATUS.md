# Agent Work Status & Lane Traffic Board

Updated 2026-12-26. The [engineering backlog](../TASKS/BACKLOG.md) tracks Milestones (`M1`–`M4`), scope, and acceptance criteria. This board is the single live traffic controller so parallel agents never collide on the same files.

## Active & Recently Merged Lanes

| Lane | Owned Paths | Agent | Assignment | Branch / Revision | State | Verification & Notes |
| --- | --- | --- | --- | --- | --- | --- |
| **Modem** | `crates/modem/` | Modem 5G SA Engineer | `TSK-035` · 5G SA & carrier whitelist / CA combos | `feat/modem-5g-sa` · `08699e8` | **Merged to main** | `azulejo-modem` (65/65) + ARM64 release build + live Pixel 7 Pro test (`4601 MANIFEST_UPDATED`, `070a`/`0748`/`0754` ok, 5G NSA + IPv6 3/3 ping 18.4 ms, 4,362 wildcard combos). |
| **Browser** | `crates/web/`, `apps/browser/` | Browser Performance Engineer | `TSK-033` · CPU/RAM/frame copy & sandbox compat | `perf/browser-web-engine` · `e767c35` | **Merged to main** | `azulejo-web` (4/4), `azulejo-browser` unit (13/13) & UI (1/1) passed; pauses WPE when hidden/occluded, disables nested `bwrap` under `AZULEJO_SANDBOX=1`, fast `to_rgba`. |
| **Shell / Power** | `shell/`, `crates/power/` | Brightness & Dimming Engineer | `TSK-026` · Smooth brightness slider & perceptual dimming | `fix/brightness-smooth-dimming` · `628d3c2` | **Merged to main** | `azulejo-power` (15/15) & `azulejo-shell --lib` (16/16) passed; decoupled `azulejo-light` thread, gamma 2.2 curve, `Slide` drag-lock/gesture isolation, ~288 ms smooth fade in `azulejo-power`. |
| **Daemons / Clock** | `crates/{updater,alarms,audio}/`, `apps/clock/` | Idle Wakeups Engineer | `TSK-031` · Eliminate 80+ Hz idle wakeup storm | `perf/idle-wakeups` · `b3122ae` | **Merged to main** | Cut idle wakeups 76 Hz → 0 Hz (`updated` 40→0, `alarmd` 12→0, `audiod` 4→0 via `inotify`, `clock` 20→0); `updater` (6/6), `alarms` (13/13), `audio` (14/14), `clock` (7+1/8) + ARM64 Linux check (0 warnings) passed. |
| **Sandbox** | `crates/sandbox/`, `crates/system/`, `crates/azulejo/`, `crates/cli/` | Browser sandbox | `TSK-002` · Launch built-in browser inside `azulejo-sandbox` | `feat/browser-sandbox` · `91a029c` | **Merged to main** | `azulejo-sandbox` (4/4), `azulejo --test packages` (3/3), `azulejo-cli` (4/4) passed locally; Linux CI running. |
| **Systemd** | `system/files/units/`, `crates/system/tests/` | Systemd hardening | `TSK-003` · Harden all 7 root `systemd` daemons | `feat/systemd-hardening` · `49f6981` + `092cbea` | **Merged to main** | All 7 daemons hardened; `systemd_units` integration test passed on `main` (1/1). |
| **Maps** | `apps/maps/` | Maps tiles & async | `TSK-007` · OSM PNG tiles & async Nominatim/OSRM | `feat/maps-tiles-async` · `53ca6ac` | **Merged to main** | `azulejo-maps` unit (11/11) and UI (1/1) tests passed with 0 warnings. |
| **Recorder** | `apps/recorder/` | Coordinator / Recorder pause | `TSK-001` · Capture error reporting & native pause/WAV | `integration/agent-work` · `0876890`..`cbad7c8` | **Merged to main** | Unit, UI, and ARM64 compile checks passed; real mic routing pending device check. |
| **Session** | `system/files/bin/azulejo-desktop` | Session | `TSK-006` · Keep compositor running on shell restart | `integration/agent-work` · `ea03889` | **Merged to main** | Syntax and isolated restart simulation passed; full container regression on Linux CI. |
| **i18n / Apps** | `apps/{calculator,tasks,weather}/`, `site/` | Calculator / Tasks / Weather / Start | `TSK-014` (Calc/Weather i18n), `TSK-015` (Tasks date, Weather delete), Start showcase | `integration/agent-work` · `18c60e0`..`f204e8f` | **Merged to main** | All targeted unit and UI tests passed. |

## Coordination & Merge Rules

1. **One Lane per Agent:** Never assign two agents to overlapping paths (`Owned Paths` column above).
2. **Worktree Isolation:** Always branch from latest `origin/main` in a dedicated worktree (`git worktree add ../azulejo-<id> -b <type>/<name> origin/main`).
3. **Mandatory Multi-Device Gate:** Before merging into `main`, verify the diff introduces **zero** device-specific hardcodes (board names, fixed sysfs paths, vendor package names, or single-modem assumptions). Device-specific details belong in `device/<codename>/` or behind a trait.
4. **Handoff Hygiene:** Record commit hash, exact tests run, and any remaining hardware/CI checks in the table above when merging.
