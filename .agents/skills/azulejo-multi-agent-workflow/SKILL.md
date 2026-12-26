---
name: azulejo-multi-agent-workflow
description: Coordinate multiple engineering agents safely on AzulejoOS using isolated branches/worktrees, shared DOCUMENTATION/ context, task backlog claiming, conflict resolution, and strict git hygiene.
---

# AzulejoOS Multi-Agent Coordination & Workflow Skill

Use this skill at the start and end of every engineering task in AzulejoOS.

## 1. Start-of-Task Protocol (Mandatory)
1. Read `AGENTS.md` and `DOCUMENTATION/AI/AI_CONTEXT_MAP.md`.
2. Read `DOCUMENTATION/AI/AI_HANDOFF.md`, `DOCUMENTATION/PROJECT_STATUS.md`, and `DOCUMENTATION/TASKS/BACKLOG.md`.
3. Fetch upstream state (`git fetch origin`) and check active branches so you never overlap another agent's files.
4. Pick an unclaimed task from `DOCUMENTATION/TASKS/BACKLOG.md` (strictly respecting P0 → P1 → P2 → P3 and dependencies).
5. Create an isolated branch/worktree from latest `origin/main`:
   `git worktree add ../azulejo-<task-id> -b feat/<short-name> origin/main`

## 2. Execution & Conflict Safety
- Never commit directly to `main` when other agents are active.
- Never silently overwrite or delete another agent's commits. If a conflict occurs, inspect both diffs, preserve valid work, re-run affected tests, and record the resolution in `AI_HANDOFF.md`.
- Always ask the owner before irreversible operations, partition/schema migrations, hardware flashing, or breaking IPC changes.

## 3. Git & Documentation Hygiene
- Commit under the repository's configured user (`luisbaker`).
- **NEVER** add co-author trailers or assistant/tool names anywhere in commits, code, or docs.
- On Windows worktrees with long paths, if `git push` fails with `fatal: '$GIT_DIR' too big`, push from the main repo path: `git -C <main-repo> push -u origin <branch>`.
- Before finishing, update `DOCUMENTATION/TASKS/BACKLOG.md`, `DOCUMENTATION/PROJECT_STATUS.md`, and `DOCUMENTATION/AI/AI_HANDOFF.md`.
