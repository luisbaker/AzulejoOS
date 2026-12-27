# Engineering orientation

AzulejoOS is a Linux phone system with a Rust and Slint shell, a Wayland session and systemd services. The current hardware reference is the Pixel 7 Pro. The build is transitioning to an AzulejoOS-controlled root filesystem from pinned sources. ARM64 is the first target. ARM32 has a separate build and verification path to bring up.

| What you need | Where to start |
| --- | --- |
| Repository rules and ownership | [AGENTS.md](../../AGENTS.md) and [the agent board](AGENT_STATUS.md) |
| A claim, code review or handoff | [Coordinated development](AI_WORKFLOW_AND_COORDINATION.md) |
| Scope and acceptance criteria | [Engineering backlog](../TASKS/BACKLOG.md) |
| Device profile, build and subsystem gates | [Device integration plan](../DEVICE_INTEGRATION_PLAN.md) |
| Physical-device results | [Pixel 7 Pro device log](../../device/cheetah/README.md) |
| A guide for a specific area | [Context map](AI_CONTEXT_MAP.md) |

Use the current source, exact CI run and corresponding device report when verifying a claim from an earlier audit. Each supplies a different kind of evidence.
