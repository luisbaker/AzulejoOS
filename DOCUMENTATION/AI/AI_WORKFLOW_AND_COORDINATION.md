# AI Development Workflow & Multi-Agent Coordination

## 1. Mandatory 7-Phase Task Workflow
1. **Understand:** Read `AGENTS.md`, `DOCUMENTATION/AI/AI_CONTEXT.md`, `AI_HANDOFF.md`, `PROJECT_STATUS.md`, `TASKS/BACKLOG.md`, and the target app/crate source code.
2. **Plan:** Define scope, affected files, IPC/security/mobile impact, and acceptance criteria. Check for branch collisions with other active agents.
3. **Implement:** Keep edits minimal, testable, and compliant with `AI_PROJECT_RULES.md`. Separate pure logic from hardware I/O.
4. **Test:** Run targeted `cargo test -p <crate>` locally and verify GitHub Actions CI after push. Never report unexecuted tests as passed.
5. **Review:** Verify correctness, security boundaries, i18n coverage, error handling, and zero unintended side effects.
6. **Document:** Update `PROJECT_STATUS.md`, `TASKS/BACKLOG.md`, `FEATURE_MAP.md`, `SECURITY_AUDIT.md` (if security-related), and `AI_HANDOFF.md`.
7. **Complete:** Mark task `COMPLETED` only when code, tests, review, and docs are all verified.

## 2. Multi-Agent Coordination Rules
- **Branch Isolation:** Each agent works on a dedicated feature branch/worktree (never directly on `main` when another agent is active).
- **Conflict Resolution:** Never silently overwrite or delete another agent's work. Fetch `origin/main`, inspect diffs, preserve valid changes, re-run tests, and document the merge in `AI_HANDOFF.md`.
- **Approval Gates:** Always request owner approval before irreversible operations, partition/database migrations, production/hardware flashing, breaking IPC changes, or changes outside authorized scope.
