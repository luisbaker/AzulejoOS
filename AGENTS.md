# Working on AzulejoOS (Automation & Agent Guide)

Read this file first. Use the [coordination workflow](DOCUMENTATION/AI/AI_WORKFLOW_AND_COORDINATION.md) to claim work, verify a change and hand it off. Check the [agent board](DOCUMENTATION/AI/AGENT_STATUS.md) before you edit any shared path.

## 1. Reading map (read ONLY what matches your task)

| If you are working on… | Read first |
| --- | --- |
| Anything in the repo (first time) | `README.md`, `CONTRIBUTING.md`, `docs/ARCHITECTURE.md`, `DOCUMENTATION/AI/AI_CONTEXT_MAP.md` |
| Assignments, scope and handoff | [Agent board](DOCUMENTATION/AI/AGENT_STATUS.md), [engineering backlog](DOCUMENTATION/TASKS/BACKLOG.md), [handoff template](DOCUMENTATION/AI/AI_HANDOFF.md) |
| Workspace agent skills | `.agents/skills/*/SKILL.md` (`azulejo-multi-agent-workflow`, `azulejo-app-dev`, `azulejo-security-audit`, `azulejo-multi-device`, `azulejo-hardware-validation`) |
| Multi-device architecture & ADRs | `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md`, `DOCUMENTATION/DEVICE_INTEGRATION_PLAN.md`, `DOCUMENTATION/ARCHITECTURE_DECISIONS.md` |
| Picking the next feature or milestone | `docs/ROADMAP.md` (status by stage), `docs/OURS.md` (independence checklist) |
| Daemon IPC, sockets, or adding a service | `docs/SERVICES.md`, `docs/INTERNAL-API.md` |
| UI, shell, tiles, Settings, or apps | `docs/DESIGN.md`, `docs/SDK.md` |
| Modem, SIM, 4G/5G, calls, SMS, eSIM | `docs/MODEM.md`, `docs/ESIM.md` |
| Display blanking, power key, sleep, wakeups | `docs/POWER.md` |
| Speakers, earpiece, mic, call audio | `docs/AUDIO.md` |
| Encryption, sandbox, permissions, polkit | `docs/SECURITY.md` |
| OTA updates, rollback, recovery, migrations | `docs/UPDATES.md`, `recovery/README.md` |
| Testing on a real phone or debugging over USB | `docs/TESTING.md`, `docs/DEBUG.md`, `device/<codename>/README.md` |
| Porting another phone | `docs/PORTING.md` |

## 2. Hard rules (never break these)

1. **Stack:** Our own code is **Rust + Slint**. Never add new Python or Qt code.
2. **Language & translations (mandatory):** Code, comments, docs, and commits in plain English. Keep comments short. AzulejoOS MUST support and maintain translations for the **10 most spoken languages in the world**:
   - English (`en` — source strings)
   - Mandarin Chinese (`zh` — 中文)
   - Hindi (`hi` — हिन्दी)
   - Spanish (`es` — Español)
   - French (`fr` — Français)
   - Arabic (`ar` — العربية)
   - Bengali (`bn` — বাংলা)
   - Portuguese (`pt` — Português)
   - Russian (`ru` — Русский)
   - Indonesian (`id` — Bahasa Indonesia)
   Every new or changed user-facing string in `crates/azulejo/`, `shell/`, `apps/`, or `crates/cli/template/` MUST be translated in all 9 matching `lang/*.po` catalogs (`zh.po`, `hi.po`, `es.po`, `fr.po`, `ar.po`, `bn.po`, `pt.po`, `ru.po`, `id.po`), and built-in app manifests (`apps/*/azulejo.json`) MUST keep localized `names` for all 9 non-English languages. Verify with `cargo test -p azulejo --test languages`.
3. **Naming:** Document AzulejoOS in its own terms. Keep required license attribution and exact technical format names where applicable.
4. **No vendor blobs or secrets:** Never commit firmware, calibration, modem NV, factory images, SSH keys, or passwords.
5. **Privacy in logs and outputs:** Never print, log, or save Wi-Fi SSIDs, passwords, MAC addresses, phone numbers, IMEI, IMSI, ICCID, serial numbers, or board IDs.
6. **Git hygiene:**
   - Work in an isolated branch/worktree per feature so parallel tasks never collide.
   - Commit with the repository's configured git user (`luisbaker`). Do not add `Co-Authored-By` trailers or tool/assistant mentions in commits, code, or docs.
   - Publish, open a pull request, merge, or release only within the owner's authorization. Shared branches must retain their history.
   - If an authorized push from a worktree hits `fatal: '$GIT_DIR' too big`, run `git -C <main-repo> push -u origin <branch>`.
7. **One door per resource:** Never add a second side-channel into hardware or daemon state. Follow `docs/INTERNAL-API.md` and keep app-side clients inside `crates/azulejo`.
8. **Zero new Omamobile dependencies or names:** Never add new `omamobile-*` packages, services, paths (`/etc/omamobile/`, `/usr/lib/omamobile-vendor/`), or external downloads from `pkgs.omamobile.org` / `github.com/omamobile`. Every new or adapted component must be multi-device and live under AzulejoOS names (`azulejo-*`, `/etc/azulejo/`, `/run/azulejo-*`, `device/<codename>/`), keeping original open-source licence and author attribution in `NOTICE`.

## 3. Real-phone safety rules

If a test phone is attached over USB (`root@172.16.42.1:2222`):

- **Never dial** real phone numbers or emergency numbers (112, 911, etc.).
- **Never reboot, flash, or write to partitions** unless explicitly instructed (a reboot can land in recovery requiring physical input).
- **Never suspend the phone** (`systemctl suspend`, `rtcwake`, `/sys/power/state`) without explicit permission — it cuts USB and any active modem test.
- **Never stop or alter unrelated services** (do not touch `azulejo-modemd`, `NetworkManager`, Wi-Fi, or `/dev/umts_*` when working on shell/power/apps).
- Always leave the phone clean (remove temporary files in `/run`, restore any manually toggled setting).

## 4. Work and verification

Use the [claim-to-handoff workflow](DOCUMENTATION/AI/AI_WORKFLOW_AND_COORDINATION.md) for scopes, local tests and authorized integration. Separate pure logic from hardware I/O and update the contract document when a protocol, boot step or permission changes.

The current priority is an independently built AzulejoOS base from pinned source inputs. Prove ARM64 first, keep the Pixel 7 Pro as the hardware reference, and bring up ARM32 separately. Use the [engineering backlog](DOCUMENTATION/TASKS/BACKLOG.md) for task dependencies and the [device integration plan](DOCUMENTATION/DEVICE_INTEGRATION_PLAN.md) for verification stages.
