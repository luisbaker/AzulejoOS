---
name: azulejo-app-dev
description: Build, fix, and test native Rust + Slint applications in AzulejoOS with mandatory 10-language i18n, atomic persistence, sandbox compatibility, and zero external CLI shells.
---

# AzulejoOS Native App Development Skill

Use this skill whenever creating, modifying, or fixing any app under `apps/` or UI in `shell/`.

## Pre-Flight Checklist
1. Read `AGENTS.md`, `docs/DESIGN.md`, `docs/SDK.md`, and the app's entry in `DOCUMENTATION/APPS/INDEX.md`.
2. Inspect `apps/<name>/azulejo.json`, `src/lib.rs`, `src/model.rs`, `ui/main.slint`, and `tests/app.rs`.

## Mandatory Implementation Rules
1. **Stack:** Pure **Rust + Slint** only. Never add Python or Qt.
2. **Separate Logic from I/O:** Keep pure domain logic, parsers, and state machines in `src/model.rs` (or equivalent) so unit tests run headlessly on any PC without a phone.
3. **No External CLI Shells:** Never invoke `Command::new("curl" | "df" | "pw-play" | "pw-record" | "arecord")`. Use Rust libraries, kernel syscalls (`statvfs`), or `crates/azulejo` / daemon IPC.
4. **Atomic Persistence & Error Handling:** Save state with `azulejo::paths::write_atomic`. Never silently discard save errors (`let _ = self.save()`); surface failures via `ui.global::<App>().invoke_say(...)`.
5. **Non-Blocking UI:** Never run network or slow disk I/O synchronously on the Slint UI thread; spawn a worker thread and deliver results via `upgrade_in_event_loop`.
6. **Local Timezone Awareness:** Never use UTC dates (`SystemTime::now()` divided by `86_400`) for user-facing "today" or overdue comparisons.
7. **Manifest Accuracy:** Declare every required permission in `apps/<name>/azulejo.json` (`internet`, `alarms`, `notifications`, `microphone`, `camera`, `position`, `files`, etc.).
8. **Mandatory 10-Language Coverage:** Every `tr("...")` and `@tr("...")` string MUST exist in all 9 non-English catalogs (`lang/{zh,hi,es,fr,ar,bn,pt,ru,id}.po`) with matching `{}` placeholders, and `azulejo.json` MUST list localized `names` for all 9 languages.

## Verification
```sh
cargo test -p azulejo-<app>
cargo test -p azulejo --test languages
```
Update `DOCUMENTATION/FEATURE_MAP.md`, `DOCUMENTATION/PROJECT_STATUS.md`, and `DOCUMENTATION/TASKS/BACKLOG.md` before finishing.
