# Agent work status

Updated 2026-12-26. The [engineering backlog](../TASKS/BACKLOG.md) tracks feature scope and acceptance criteria. This page tracks assignments, branches and verification for the current work.

| Agent | Assignment | Branch or revision | State | Verification and remaining work |
| --- | --- | --- | --- | --- |
| Coordinator | TSK-001 · Report recorder capture failures | `fix/recorder-capture` · `810f44f` | Ready for review | The unit tests and the recorder UI flow passed on [Linux CI](https://github.com/luisbaker/AzulejoOS/actions/runs/51959261281/job/160648531927) and on Windows. The pause agent is handling the rest of TSK-001. |
| Session | TSK-006 · Keep the compositor running when the shell restarts | `fix/session-shell-restart` · `dbe6afa` | Ready for review locally | Bash syntax and isolated restart simulation passed. The full container regression still needs Linux CI. |
| Calculator | TSK-014 · Complete Calculator localization | `feat/calculator-localization` · `1034500` | Ready for review locally | Verified the manifest and all 14 strings across nine translated catalogs. Six unit tests and the UI flow passed. |
| Tasks | TSK-015 · Use the device time zone for Today | `fix/tasks-local-date` · `c528653` | Ready for review locally | Three unit tests and the UI flow passed. Other TSK-015 items remain open. |
| Weather | TSK-015 · Remove saved custom cities | `fix/weather-custom-cities` · `90b8c35` | Ready for review locally | Five model tests and the UI flow passed. Automatic refresh and complete Weather localization remain open. |
| Design audit | Compare Start, navigation, multitasking and notifications with historical mobile design references | Read-only · `2deb737` | Complete | Reviewed six screenshots and the implementation. Priorities include a richer Start showcase, content tiles, panoramic hubs, app previews and quick replies. Hardware verification remains open. |
| Files search | Check the reported recursive search regression | Read-only verification · `e212c3d` | Fixed on main | The historical fix is already on main. The Files UI flow passed on [Linux CI](https://github.com/luisbaker/AzulejoOS/actions/runs/51959261281/job/160648531899) and on Windows. |
| All apps | Check the reported All apps regression with large text | Read-only verification · `e212c3d` | Fixed on main | The historical fix is already on main. The shell suite passed on [Linux CI](https://github.com/luisbaker/AzulejoOS/actions/runs/51959261281/job/160648531900). |
| Recorder pause | TSK-001 · Pause microphone capture and finalize WAV files | `fix/recorder-pause-wav` | In progress | The agent is building a native capture path. Real microphone routing still needs Linux or device verification. |
| Start showcase | Show tile sizes, live content and personalization in the Start demo | `feat/start-showcase` | In progress | The agent is improving the demo fixture and checking how to regenerate the screenshot. |
| Weather localization | TSK-014 · Complete the Weather translation catalogs | `feat/weather-localization` | Assigned | Continues from the custom-city removal change. Verify all app strings and placeholders in the nine translated catalogs. |

## Updating the board

1. The coordinator records each assignment before work begins, including the owned area and worktree or branch.
2. Agents report when implementation starts, verification starts, work is blocked or a result is ready. Include the commit and the tests that actually ran.
3. The coordinator updates the row after each handoff. When a slot opens, assign the next independent backlog item whose prerequisites are ready.
4. Record blocked checks and their dependencies in the same row. Mark a task complete when its acceptance criteria are met. Preserve links to the implementation and CI results.
