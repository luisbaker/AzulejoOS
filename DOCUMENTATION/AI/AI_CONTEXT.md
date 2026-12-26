# AI Context — Fast Onboarding for Engineering Agents

> **Read First:** `AGENTS.md` → `DOCUMENTATION/PROJECT_STATUS.md` → `DOCUMENTATION/AI/AI_HANDOFF.md` → `DOCUMENTATION/TASKS/BACKLOG.md`.

## What AzulejoOS Is
AzulejoOS (`luisbaker/AzulejoOS`) is an independent, privacy-first **Linux mobile operating system** written in **Rust + Slint** running on Wayland (`labwc`) and `systemd`, currently targeting Pixel 7 Pro (`cheetah`) while architecting for multi-device portability.

## Verified Inventory (`d99d782`, with `origin/main` at `e27aae1`)
- **1 Shell:** `shell/` (`azulejo-shell`)
- **16 Built-in Apps:** `apps/{browser,calculator,calendar,camera,clock,contacts,files,maps,messages,music,notes,phone,photos,recorder,tasks,weather}`
- **1 Recovery OS:** `recovery/` (`app, image, net, vendor, wifi`)
- **17 Workspace Crates:** `crates/{alarms,audio,azulejo,bluetooth,build,chrome,cli,keyboard,modem,notifications,power,sandbox,sensors,splash,system,updater,web}`
- **14 Systemd Units:** `system/files/units/`

## Top 5 Known Critical Issues
1. **No call voice audio (`FND-001`):** `crates/modem/src/service.rs:282,367` returns `Err("Calls have no sound yet")`.
2. **No disk encryption (`SEC-001`):** `data` partition is plaintext `ext4`.
3. **Browser & built-in apps unsandboxed (`SEC-002`):** `crates/sandbox` only wraps third-party apps.
4. **7 root `systemd` daemons unhardened (`SEC-003`):** Zero `Protect*`/`CapabilityBoundingSet`/`NoNewPrivileges` directives.
5. **`apps/recorder` pause privacy bug (`SEC-005`):** `pause_recording()` does not pause `pw-record`/`arecord`.

## Important Upstream Note
Between our audited baseline (`d99d782`) and current `origin/main` (`e27aae1`), 3 commits landed on `main` (`9419f8f` Position/Maps, `37bd956` modem simulator, `e27aae1` web engine library path). Always rebase or inspect `origin/main` before modifying `apps/maps`, `crates/modem`, or `crates/web`.
