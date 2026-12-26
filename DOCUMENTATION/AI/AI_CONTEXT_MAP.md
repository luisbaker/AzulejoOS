# AI Context Map — Complete Repository Documentation & Skills Router

> **Purpose:** One unified routing map across **all** Markdown documentation (`AGENTS.md`, `docs/`, `DOCUMENTATION/`, `DOCUMENTACAO/`, `device/`, `recovery/`) and **all** workspace skills (`.agents/skills/`), so multiple engineering agents never duplicate work or read stale assumptions.

---

## 1. Workspace Agent Skills (`.agents/skills/`)

Load the skill matching your task **before** editing code:

| Skill | Path | When to Load |
|---|---|---|
| **Multi-Agent Workflow** | `.agents/skills/azulejo-multi-agent-workflow/SKILL.md` | **Every task** (start/end protocol, worktree isolation, backlog claiming, conflict safety, git hygiene) |
| **Native App Dev** | `.agents/skills/azulejo-app-dev/SKILL.md` | Creating or fixing `apps/*` or `shell/` (Rust+Slint, 10 languages, atomic JSON, non-blocking UI, zero external CLIs) |
| **Security & Hardening** | `.agents/skills/azulejo-security-audit/SKILL.md` | `crates/sandbox/`, `crates/system/`, `system/files/units/`, `crates/updater/`, `recovery/`, privacy-sensitive apps |
| **Multi-Device** | `.agents/skills/azulejo-multi-device/SKILL.md` | `device/`, `system/`, `recovery/`, hardware daemons (`modem`, `audio`, `power`, `sensors`), removing Pixel 7 Pro/Omamobile hardcodes |
| **Hardware Validation** | `.agents/skills/azulejo-hardware-validation/SKILL.md` | Testing on physical phone over USB (`172.16.42.1:2222`) and recording PC-Tested vs. Hardware-Verified evidence |

---

## 2. Canonical Document Ownership (No Duplication)

| Question / Task | Read First (Canonical Source) | Supporting / Deep-Dive Docs |
|---|---|---|
| **First time in repo / hard rules** | `AGENTS.md`, `DOCUMENTATION/AI/AI_PROJECT_RULES.md` | `README.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` |
| **Current live status & next task** | `DOCUMENTATION/PROJECT_STATUS.md`, `DOCUMENTATION/TASKS/BACKLOG.md`, `DOCUMENTATION/AI/AI_HANDOFF.md` | `docs/ROADMAP.md`, `DOCUMENTATION/DEVELOPMENT_ROADMAP.md`, `DOCUMENTATION/GLOBAL_CHECKLIST.md` |
| **System architecture & ADRs** | `DOCUMENTATION/SYSTEM_ARCHITECTURE.md`, `DOCUMENTATION/ARCHITECTURE_DECISIONS.md` | `docs/ARCHITECTURE.md`, `DOCUMENTATION/PROJECT_STRUCTURE.md`, `DOCUMENTATION/TECHNOLOGY_STACK.md` |
| **Multi-device & porting** | `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md`, `docs/PORTING.md`, `docs/OURS.md` | `device/README.md`, `device/cheetah/README.md` |
| **Feature & code symbol lookup** | `DOCUMENTATION/FEATURE_MAP.md`, `DOCUMENTATION/CODE_MAP.md`, `DOCUMENTATION/INTEGRATIONS.md` | `docs/SERVICES.md`, `docs/INTERNAL-API.md`, `docs/PLATFORM.md` |
| **Per-app audit & defects** | `DOCUMENTATION/APPS/INDEX.md`, `DOCUMENTATION/AUDIT/DEFECTS_AND_FINDINGS.md` | `DOCUMENTACAO/APPS/APP_01_SHELL.md` .. `APP_18_RECOVERY.md`, `docs/APPS.md`, `docs/APPS-GAPS.md` |
| **Mobile comparison & gaps** | `DOCUMENTATION/AUDIT/MOBILE_ANDROID_IOS_COMPARISON.md`, `DOCUMENTATION/AUDIT/MOBILE_FEATURE_GAPS.md` | `DOCUMENTATION/AUDIT/TECHNICAL_DEBT.md`, `docs/SYSTEM-GAPS.md`, `docs/SYSTEMS-AUDIT.md` |
| **Security & threat model** | `DOCUMENTATION/SECURITY/SECURITY_OVERVIEW.md`, `SECURITY_AUDIT.md`, `THREAT_MODEL.md`, `SECURITY_REMEDIATION_PLAN.md` | `SECURITY.md`, `docs/SECURITY.md`, `DOCUMENTATION/SECURITY/CLOUD_INFRASTRUCTURE_SECURITY.md` |
| **UI, SDK, Keyboard, Apps** | `docs/DESIGN.md`, `docs/SDK.md`, `docs/KEYBOARD.md` | `docs/SDK-API-PLAN.md`, `DOCUMENTATION/DEVELOPERS/README_DEVELOPERS.md` |
| **Hardware daemons & protocols** | `docs/MODEM.md`, `docs/ESIM.md`, `docs/AUDIO.md`, `docs/POWER.md` | `docs/TESTING.md`, `docs/DEBUG.md` |
| **Recovery, install & OTA** | `recovery/README.md`, `docs/UPDATES.md`, `docs/INSTALL.md` | `DOCUMENTACAO/APPS/APP_18_RECOVERY.md` |
| **Portuguese documentation** | `DOCUMENTACAO/README_GERAL.md`, `docs/SISTEMA.pt.md` | `DOCUMENTACAO/ARQUITETURA_SISTEMA.md`, `DOCUMENTACAO/PLANO_DESENVOLVIMENTO.md` |

---

## 3. Parallel Multi-Agent Lane Assignment

To avoid merge conflicts when multiple agents work simultaneously, assign agents to non-overlapping lanes:

| Lane | Owned Paths | Example Backlog Tasks |
|---|---|---|
| **Lane A — Apps & i18n** | `apps/<single-app>/` | `TSK-001` (`recorder`), `TSK-007` (`maps`), `TSK-008` (`music`), `TSK-014` (10 languages), `TSK-015` |
| **Lane B — Security & Sandbox** | `crates/sandbox/`, `system/files/units/`, `crates/system/` | `TSK-002` (browser sandbox), `TSK-003` (systemd hardening), `TSK-012`, `TSK-013` |
| **Lane C — Modem, Audio & Power** | `crates/modem/`, `crates/audio/`, `crates/power/` | `TSK-004` (VoLTE voice), `TSK-009` (emergency calls), `s2idle` |
| **Lane D — Recovery, OTA & Multi-Device** | `recovery/`, `crates/updater/`, `device/` | `TSK-005` (`fscrypt` v2), `TSK-016`, `TSK-018`, `TSK-020`, `TSK-022` |
| **Lane E — Shell & Session** | `shell/`, `system/files/units/azulejo-session@.service` | `TSK-006` (decouple `labwc`), `TSK-017` (privacy dots), modularize `shell/src/lib.rs` |
| **Lane F — Docs, QA & Coordination** | `DOCUMENTATION/`, `.agents/skills/`, `.github/workflows/` | Keep `PROJECT_STATUS.md`, `BACKLOG.md`, `AI_HANDOFF.md`, and CI gates synchronized |
