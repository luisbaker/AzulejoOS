# AzulejoOS — Engineering Documentation & Audit Knowledge Base

> **Audited Commit:** `d99d782` (branch `audit-docs`; note: `origin/main` subsequently advanced 3 commits to `e27aae1` adding `9419f8f Position: apps know where the phone is, and Maps shows it`).  
> **Scope:** Complete repository-grounded audit of the AzulejoOS mobile operating system (`shell/`, 16 `apps/`, 17 `crates/`, `recovery/`, `system/`, `device/`, `site/`, `.github/workflows/`).

This `DOCUMENTATION/` directory is the **canonical shared engineering context** for human developers and automated engineering agents working on AzulejoOS. Every statement, defect, and status is grounded in inspected source code; unverified hardware behaviors are explicitly marked `UNVERIFIED`.

---

## Navigation Index

### 1. System Overview & Dashboards
- [PROJECT_STATUS.md](PROJECT_STATUS.md) — Real-time inventory, audit coverage, defect counts, task status, CI status, and production-readiness assessment.
- [SYSTEM_ARCHITECTURE.md](SYSTEM_ARCHITECTURE.md) — End-to-end architecture, Mermaid diagrams, `systemd` boot topology, IPC/broker, sandbox, and hardware boundaries.
- [ARCHITECTURE_DECISIONS.md](ARCHITECTURE_DECISIONS.md) — Strategic ADRs (`fscrypt` v2, `cgroup v2` freezer/OOM, sandboxed PWAs with Live Tiles, broker portals, multi-modem abstraction, selective SQLite, CI gates, hardware-verified DoD).
- [MULTI_DEVICE_ARCHITECTURE.md](MULTI_DEVICE_ARCHITECTURE.md) — Mandatory multi-device separation of concerns, 10 hardware abstractions, `device/<codename>/` profile contract, target-selectable build, and hardware compatibility matrix.
- [BACKEND_SERVICES.md](BACKEND_SERVICES.md) — Zero-tracking static distribution spec for OTA updates, signed package repos, and optional post-v1.0 services (UnifiedPush, delta OTA).
- [SETTINGS_SPEC.md](SETTINGS_SPEC.md) — Audit of all 28 current Settings pages and specification of missing mobile essentials (network search, APN, Hotspot, VPN, App Manager, DND, Settings search).
- [PROJECT_STRUCTURE.md](PROJECT_STRUCTURE.md) — Complete directory and workspace crate map (including legacy directories).
- [TECHNOLOGY_STACK.md](TECHNOLOGY_STACK.md) — Verified stack (Rust 2021, Slint 1.19, Wayland/`labwc`, PipeWire, Shannon S5300 SIT, `musl` recovery).
- [FEATURE_MAP.md](FEATURE_MAP.md) — Feature-by-feature inventory with implementation status and source references.
- [CODE_MAP.md](CODE_MAP.md) — Crate, daemon, application, and key symbol reference.
- [INTEGRATIONS.md](INTEGRATIONS.md) — Inter-app IPC, daemon sockets, broker permissions, missing bridges, and synchronization risks.
- [DEVELOPMENT_ROADMAP.md](DEVELOPMENT_ROADMAP.md) — 8-phase engineering roadmap with explicit dependencies.
- [GLOBAL_CHECKLIST.md](GLOBAL_CHECKLIST.md) — Master checklist toward v1.0 production readiness.

### 2. Mobile Audit & Comparative Analysis (`AUDIT/`)
- [AUDIT/MOBILE_ANDROID_IOS_COMPARISON.md](AUDIT/MOBILE_ANDROID_IOS_COMPARISON.md) — Feature-by-feature comparison against modern Android and iOS reference behaviors.
- [AUDIT/MOBILE_FEATURE_GAPS.md](AUDIT/MOBILE_FEATURE_GAPS.md) — Essential mobile capabilities missing vs. UX and optional improvements.
- [AUDIT/DEFECTS_AND_FINDINGS.md](AUDIT/DEFECTS_AND_FINDINGS.md) — Formal finding registry (`FND-001` through `FND-020`) with severity, classification, evidence, and validation criteria.
- [AUDIT/TECHNICAL_DEBT.md](AUDIT/TECHNICAL_DEBT.md) — Architectural, SDK, persistence, i18n, and CI technical debt.

### 3. Security Engineering (`SECURITY/`)
- [SECURITY/SECURITY_ARCHITECTURE.md](SECURITY/SECURITY_ARCHITECTURE.md) — Target end-to-end security blueprint (boot, `fscrypt` v2, hardware PIN, hardened daemons, full app sandbox, `SO_PEERCRED`/`SCM_RIGHTS` portals, Ed25519 OTA rollback).
- [SECURITY/SECURITY_OVERVIEW.md](SECURITY/SECURITY_OVERVIEW.md) — Security posture, OWASP MASVS alignment, and risk matrix.
- [SECURITY/SECURITY_AUDIT.md](SECURITY/SECURITY_AUDIT.md) — Detailed security findings (`SEC-001` through `SEC-010`), authentication, sandbox, daemon hardening, and privacy.
- [SECURITY/THREAT_MODEL.md](SECURITY/THREAT_MODEL.md) — Assets, trust boundaries, attackers, and concrete attack paths.
- [SECURITY/CLOUD_INFRASTRUCTURE_SECURITY.md](SECURITY/CLOUD_INFRASTRUCTURE_SECURITY.md) — CI/CD, GitHub Pages (`site/`), OTA distribution, and Cloudflare status report.
- [SECURITY/SECURITY_REMEDIATION_PLAN.md](SECURITY/SECURITY_REMEDIATION_PLAN.md) — Prioritized remediation sequence and verification gates.

### 4. Developer Documentation (`DEVELOPERS/`)
- [DEVELOPERS/README_DEVELOPERS.md](DEVELOPERS/README_DEVELOPERS.md) — Developer onboarding, environment setup, build/run, testing, APIs, coding standards, deployment, and troubleshooting.

### 5. Multi-Agent Engineering Context (`AI/`) & Workspace Skills (`.agents/skills/`)
- [AI/AI_CONTEXT_MAP.md](AI/AI_CONTEXT_MAP.md) — Master routing table across all repo `.md` docs, workspace skills, and parallel agent lanes.
- [AI/AI_CONTEXT.md](AI/AI_CONTEXT.md) — Fast-load technical context for any agent entering the repository.
- [AI/AI_PROJECT_RULES.md](AI/AI_PROJECT_RULES.md) — Non-negotiable engineering, i18n, security, git, and real-phone safety rules.
- [AI/AI_WORKFLOW_AND_COORDINATION.md](AI/AI_WORKFLOW_AND_COORDINATION.md) — Development workflow, code review gates, conflict resolution, and agent coordination protocol.
- [AI/AI_HANDOFF.md](AI/AI_HANDOFF.md) — Live handoff state, completed work, blockers, and next recommended actions.

### 6. Central Task Registry (`TASKS/`)
- [TASKS/BACKLOG.md](TASKS/BACKLOG.md) — Prioritized P0–P3 engineering task backlog (`TSK-001` through `TSK-022`) with acceptance criteria.

### 7. Application Inventory (`APPS/`)
- [APPS/INDEX.md](APPS/INDEX.md) — Complete audit summary of all 18 applications (`shell`, 16 `apps/*`, `recovery/`), linking to detailed per-app audit records.
