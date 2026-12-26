# Agent work status

Updated 2026-12-26. The [engineering backlog](../TASKS/BACKLOG.md) tracks feature scope and acceptance criteria. This page tracks assignments, branches and verification for the current work.

| Agent | Assignment | Branch or revision | State | Verification and remaining work |
| --- | --- | --- | --- | --- |
| Coordinator | TSK-001 · Report recorder capture failures | `fix/recorder-capture` · `810f44f` | Verified | The [system workflow](https://github.com/luisbaker/AzulejoOS/actions/runs/51959261281), including all six test groups and the bootable image, passed. Recorder unit and UI tests also passed on Windows. |
| Session | TSK-006 · Keep the compositor running when the shell restarts | `fix/session-shell-restart` · `dbe6afa` | Ready for review locally | Bash syntax and isolated restart simulation passed. The full container regression still needs Linux CI. |
| Calculator | TSK-014 · Complete Calculator localization | `feat/calculator-localization` · `1034500` | Ready for review locally | Verified the manifest and all 14 strings across nine translated catalogs. Six unit tests and the UI flow passed. |
| Tasks | TSK-015 · Use the device time zone for Today | `fix/tasks-local-date` · `c528653` | Ready for review locally | Three unit tests and the UI flow passed. Other TSK-015 items remain open. |
| Weather | TSK-015 · Remove saved custom cities | `fix/weather-custom-cities` · `90b8c35` | Ready for review locally | Five model tests and the UI flow passed. Automatic refresh remains open. |
| Design audit | Compare Start, navigation, multitasking and notifications with historical mobile design references | Read-only · `2deb737` | Complete | Reviewed six screenshots and the implementation. Priorities include a richer Start showcase, content tiles, panoramic hubs, app previews and quick replies. Hardware verification remains open. |
| Files search | Check the reported recursive search regression | Read-only verification · `e212c3d` | Fixed on main | The historical fix is already on main. The Files UI flow passed on [Linux CI](https://github.com/luisbaker/AzulejoOS/actions/runs/51959261281/job/160648531899) and on Windows. |
| All apps | Check the reported All apps regression with large text | Read-only verification · `e212c3d` | Fixed on main | The historical fix is already on main. The shell suite passed on [Linux CI](https://github.com/luisbaker/AzulejoOS/actions/runs/51959261281/job/160648531900). |
| Recorder pause | TSK-001 · Pause microphone capture and finalize WAV files | `fix/recorder-pause-wav` · `72640a1` | Ready for review locally | Nine unit tests and the UI flow passed. After the buffer alignment change, four capture tests and the ARM64 Linux compile check passed again. Microphone routing still needs device verification. |
| Start showcase | Show tile sizes, live content and personalization in the Start demo | `feat/start-showcase` · `ca727a7` | Ready for review locally | The dedicated shell test passed. The shell produced the new site screenshot, which was inspected visually. |
| Weather localization | TSK-014 · Complete the Weather translation catalogs | `feat/weather-localization` · `102c269` | Merged to main | Verified all 47 strings and placeholders across the nine translated catalogs. Five model tests and the UI flow passed. |
| Browser sandbox | TSK-002 · Launch built-in browser inside `azulejo-sandbox` | `feat/browser-sandbox` · `91a029c` | Merged to main | `azulejo-sandbox` (4/4), `azulejo --test packages` (3/3), and `azulejo-cli` (4/4) passed on Windows. Full container E2E runs on Linux CI. |
| Systemd hardening | TSK-003 · Harden all 7 root `systemd` daemons | `feat/systemd-hardening` · `49f6981` | Merged to main | Hardened all 7 `azulejo-*.service` units; `azulejo-system` tests (5/5 including `systemd_units`) passed on Windows. Full container boot verification runs on Linux CI. |
| Maps tiles & async | TSK-007 · Render OSM PNG tiles and async Nominatim/OSRM | `feat/maps-tiles-async` · `53ca6ac` | Merged to main | Decodes/composites OSM PNG tiles in Slint canvas, moves network work off UI thread, and enables Nominatim route resolution; `azulejo-maps` unit (11/11) and UI (1/1) tests passed on Windows. |

## Updating the board

1. The coordinator records each assignment before work begins, including the owned area and worktree or branch.
2. Agents report when implementation starts, verification starts, work is blocked or a result is ready. Include the commit and the tests that actually ran.
3. The coordinator updates the row after each handoff. When a slot opens, assign the next independent backlog item whose prerequisites are ready.
4. Record blocked checks and their dependencies in the same row. Mark a task complete when its acceptance criteria are met. Preserve links to the implementation and CI results.
