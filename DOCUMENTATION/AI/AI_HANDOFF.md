# Task handoff

Send this record to the coordinator when you finish, block or transfer a task. The [agent board](AGENT_STATUS.md) holds current ownership and evidence. The [backlog](../TASKS/BACKLOG.md) holds task scope and acceptance criteria.

```text
Task and owner
Scope and owned paths
Worktree, branch and exact revision
Working tree state and what changed
Local checks run and results
CI run and results, or pending
Device, artifact revision and results, or pending
Blockers or remaining checks
Next person or action
```

Include enough detail for the next person to reproduce the result. If you did not run a check, record it as pending. Report any uncommitted changes with their paths and purpose. Keep private device identifiers and credentials out of the handoff.

The [coordination workflow](AI_WORKFLOW_AND_COORDINATION.md) covers releasing claims and integration. The [device integration plan](../DEVICE_INTEGRATION_PLAN.md) defines separate container and physical-device acceptance checks for the base image.
