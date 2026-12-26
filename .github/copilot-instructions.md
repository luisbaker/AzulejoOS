# AzulejoOS — Repository Instructions

Read `AGENTS.md` and `DOCUMENTATION/AI/AI_CONTEXT_MAP.md` before modifying any file or running commands.

## Mandatory Quick Rules
1. **Identity & Stack:** AzulejoOS is an independent **Linux + Rust + Slint + Wayland (`labwc`) + systemd** mobile OS — NOT Android/AOSP. Never add Python, Qt, Kotlin, or Android frameworks.
2. **Multi-Device:** Never hardcode Pixel 7 Pro (`cheetah`/`gs201`) or `/etc/omamobile/*` assumptions into generic OS components (`DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md`).
3. **10-Language i18n:** Every user-facing string must be translated across all 9 non-English `.po` catalogs (`zh, hi, es, fr, ar, bn, pt, ru, id`) and `apps/*/azulejo.json` `names`.
4. **Shared Context & Skills:** Consult `DOCUMENTATION/PROJECT_STATUS.md`, `DOCUMENTATION/TASKS/BACKLOG.md`, `DOCUMENTATION/AI/AI_HANDOFF.md`, and the matching workspace skill under `.agents/skills/*/SKILL.md`.
5. **Safety & Hygiene:** Work on isolated branches/worktrees; commit as `luisbaker` with zero co-author trailers or tool names; never log PII/secrets; follow real-phone safety rules in `AGENTS.md`.
