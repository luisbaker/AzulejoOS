# AI Context Map — Complete Repository Documentation & Skills Router

Use this map to find the guides for a task. Start with [AGENTS.md](../../AGENTS.md) and the [coordination workflow](AI_WORKFLOW_AND_COORDINATION.md).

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
| **Assignments and acceptance criteria** | [Agent board](AGENT_STATUS.md) and [engineering backlog](../TASKS/BACKLOG.md) | [Handoff guide](AI_HANDOFF.md) and [roadmap](../../docs/ROADMAP.md) |
| **System architecture & ADRs** | `DOCUMENTATION/SYSTEM_ARCHITECTURE.md`, `DOCUMENTATION/ARCHITECTURE_DECISIONS.md` | `docs/ARCHITECTURE.md`, `DOCUMENTATION/PROJECT_STRUCTURE.md`, `DOCUMENTATION/TECHNOLOGY_STACK.md` |
| **Base, device integration and porting** | [Device integration plan](../DEVICE_INTEGRATION_PLAN.md), `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md`, `docs/PORTING.md`, `docs/OURS.md` | `device/README.md`, `device/cheetah/README.md` |
| **Feature & code symbol lookup** | `DOCUMENTATION/FEATURE_MAP.md`, `DOCUMENTATION/CODE_MAP.md`, `DOCUMENTATION/INTEGRATIONS.md` | `docs/SERVICES.md`, `docs/INTERNAL-API.md`, `docs/PLATFORM.md` |
| **Per-app audit & defects** | `DOCUMENTATION/APPS/INDEX.md`, `DOCUMENTATION/AUDIT/DEFECTS_AND_FINDINGS.md` | `docs/APPS.md`, `docs/APPS-GAPS.md` |
| **Feature gaps** | `DOCUMENTATION/AUDIT/MOBILE_FEATURE_GAPS.md` | `DOCUMENTATION/AUDIT/TECHNICAL_DEBT.md`, `docs/SYSTEM-GAPS.md`, `docs/SYSTEMS-AUDIT.md` |
| **Security & threat model** | `DOCUMENTATION/SECURITY/SECURITY_ARCHITECTURE.md`, `SECURITY_OVERVIEW.md`, `SECURITY_AUDIT.md`, `THREAT_MODEL.md`, `SECURITY_REMEDIATION_PLAN.md` | `SECURITY.md`, `docs/SECURITY.md`, `DOCUMENTATION/SECURITY/CLOUD_INFRASTRUCTURE_SECURITY.md` |
| **UI, SDK, Keyboard, Apps** | `docs/DESIGN.md`, `docs/SDK.md`, `docs/KEYBOARD.md` | `docs/SDK-API-PLAN.md`, `DOCUMENTATION/DEVELOPERS/README_DEVELOPERS.md` |
| **Hardware daemons & protocols** | `docs/MODEM.md`, `docs/ESIM.md`, `docs/AUDIO.md`, `docs/POWER.md` | `docs/TESTING.md`, `docs/DEBUG.md` |
| **Recovery, install & OTA** | `recovery/README.md`, `docs/UPDATES.md`, `docs/INSTALL.md`, `DOCUMENTATION/BACKEND_SERVICES.md` | `DOCUMENTATION/APPS/INDEX.md` |
| **Settings** | `DOCUMENTATION/SETTINGS_SPEC.md` | `shell/ui/settings.slint` |

---

## 3. Shared paths

Use the [agent board](AGENT_STATUS.md) to check active ownership. Check actual files such as systemd units, workflows and lockfiles when two areas share an interface.
