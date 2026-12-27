# Coordinated development

The project owner or the person coordinating a session assigns work and decides when to integrate it. The [backlog](../TASKS/BACKLOG.md) defines tasks and acceptance criteria. The [agent board](AGENT_STATUS.md) records current ownership, blockers and verification. [AGENTS.md](../../AGENTS.md) defines repository rules.

## 1. Claim a bounded task

Agree on one outcome, the files or directories owned, the acceptance checks, and any dependencies. Record the claim on the board through the coordinator. In a local session, report the claim to the coordinator before editing so it can be tracked alongside other local work.

Check active claims, including local worktrees and shared files such as `Cargo.lock`, workflows and service interfaces. If two tasks need the same path, assign one owner and sequence the changes or agree on the interface first. A blocked task keeps its claim until the coordinator releases it.

## 2. Use an isolated worktree

Fetch the current base and branch from `origin/main`, or from an explicitly agreed dependency revision. Use a separate worktree for each task.

```sh
git fetch origin
git worktree add ../azulejo-task -b feat/task-name origin/main
```

Inspect the existing code and fixtures before editing. Keep the patch inside the agreed scope. If it needs a shared path, tell the coordinator before expanding the claim.

## 3. Verify the patch

- **Local** — Run the affected tests and `git diff --check`. For documentation, check edited links and the source or test result behind status claims.
- **CI** — The coordinator checks the exact candidate revision when CI is authorized. Container boot, workspace tests and release artifact creation are separate results.
- **Device** — Record the device codename, artifact revision, test and observed result when a physical check is authorized. Follow the [hardware test guide](../../docs/TESTING.md). Use the approval rules in [AGENTS.md](../../AGENTS.md) before writes, flashing or interrupting an active hardware test.

Record which checks passed, failed or remain pending. A simulator or container result applies to that environment. Consult the [device integration plan](../DEVICE_INTEGRATION_PLAN.md) for separate platform and hardware acceptance criteria.

## 4. Hand off and release the claim

Use the [handoff template](AI_HANDOFF.md). Send the coordinator the branch and exact revision, changed area, tests and remaining work. If the task stops before implementation is complete, also report the working tree state so the next owner can resume safely.

The coordinator updates the board and releases the claim after the handoff. Start another task or delegate work when the owner authorizes it. An open slot alone does not grant authorization.

## 5. Integrate with approval

The authorized integrator checks the current `main`, reconciles overlapping changes, reruns affected checks and integrates only the verified scope. Update the backlog when acceptance criteria change or are met. Preserve any outstanding hardware verification in the board.

Keep commits local unless publication is authorized. Opening pull requests, pushing branches, merging, deleting shared references and publishing releases are distinct operations. Verify that a branch's work is in the intended destination before any authorized branch cleanup.
