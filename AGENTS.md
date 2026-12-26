# Working on AzulejoOS (Automation & Agent Guide)

Read this file first before editing any code or running any command. It tells you **which docs to read for your task**, **what rules are non-negotiable**, **how to pick the next work automatically**, and **how to verify safely**.

## 1. Reading map (read ONLY what matches your task)

| If you are working on… | Read first |
| --- | --- |
| Anything in the repo (first time) | `README.md`, `CONTRIBUTING.md`, `docs/ARCHITECTURE.md`, `DOCUMENTATION/AI/AI_CONTEXT_MAP.md` |
| Multi-agent status, backlog & handoff | `DOCUMENTATION/AI/AGENT_STATUS.md`, `DOCUMENTATION/PROJECT_STATUS.md`, `DOCUMENTATION/TASKS/BACKLOG.md`, `DOCUMENTATION/AI/AI_HANDOFF.md` |
| Workspace agent skills | `.agents/skills/*/SKILL.md` (`azulejo-multi-agent-workflow`, `azulejo-app-dev`, `azulejo-security-audit`, `azulejo-multi-device`, `azulejo-hardware-validation`) |
| Multi-device architecture & ADRs | `DOCUMENTATION/MULTI_DEVICE_ARCHITECTURE.md`, `DOCUMENTATION/ARCHITECTURE_DECISIONS.md` |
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
3. **Naming:** Never name other mobile operating systems in code or docs except for licence credits or exact technical format names (APK, AOSP, Waydroid).
4. **No vendor blobs or secrets:** Never commit firmware, calibration, modem NV, factory images, SSH keys, or passwords.
5. **Privacy in logs and outputs:** Never print, log, or save Wi-Fi SSIDs, passwords, MAC addresses, phone numbers, IMEI, IMSI, ICCID, serial numbers, or board IDs.
6. **Git hygiene:**
   - Work in an isolated branch/worktree per feature so parallel tasks never collide.
   - Commit with the repository's configured git user (`luisbaker`). Do not add `Co-Authored-By` trailers or tool/assistant mentions in commits, code, or docs.
   - Never force-push shared branches, never create releases/PRs unless explicitly asked.
   - On Windows worktrees with long paths, if `git push` fails with `fatal: '$GIT_DIR' too big`, push from the main repo folder: `git -C <main-repo> push -u origin <branch>`.
7. **One door per resource:** Never add a second side-channel into hardware or daemon state. Follow `docs/INTERNAL-API.md` and keep app-side clients inside `crates/azulejo`.
8. **Zero new Omamobile dependencies or names:** Never add new `omamobile-*` packages, services, paths (`/etc/omamobile/`, `/usr/lib/omamobile-vendor/`), or external downloads from `pkgs.omamobile.org` / `github.com/omamobile`. Every new or adapted component must be multi-device and live under AzulejoOS names (`azulejo-*`, `/etc/azulejo/`, `/run/azulejo-*`, `device/<codename>/`), keeping original open-source licence and author attribution in `NOTICE`.

## 3. Real-phone safety rules

If a test phone is attached over USB (`root@172.16.42.1:2222`):

- **Never dial** real phone numbers or emergency numbers (112, 911, etc.).
- **Never reboot, flash, or write to partitions** unless explicitly instructed (a reboot can land in recovery requiring physical input).
- **Never suspend the phone** (`systemctl suspend`, `rtcwake`, `/sys/power/state`) without explicit permission — it cuts USB and any active modem test.
- **Never stop or alter unrelated services** (do not touch `azulejo-modemd`, `NetworkManager`, Wi-Fi, or `/dev/umts_*` when working on shell/power/apps).
- Always leave the phone clean (remove temporary files in `/run`, restore any manually toggled setting).

## 4. Automated work cycle

Follow this loop for every task:

1. **Check state first:** read the relevant `docs/*.md` from Section 1 and inspect existing code/tests before writing anything.
2. **Keep edits minimal and testable:** separate pure logic (state machines, parsers, policies) from Linux/hardware I/O so unit tests run on any machine without a phone.
3. **Test fast locally:** run targeted crate checks (`cargo test -p azulejo-modem`, `cargo test -p azulejo-power`, `cargo test -p azulejo-shell`). Leave full workspace/ARM64/image builds to GitHub Actions.
4. **Push branch and verify CI:** push your feature branch and check `.github/workflows/test.yml` and `.github/workflows/system.yml` with `gh run list`. Fix any failure before reporting done.
5. **Update docs:** if you changed a protocol, boot step, permission, or feature status, update `docs/SERVICES.md`, `docs/ROADMAP.md`, `docs/OURS.md`, or `README.md` in the same branch.

## 5. Current priority queue toward v1.0 (in order)

Pick the highest unfinished item that does not overlap an active branch:

1. **Emergency calls & voice audio** (`docs/AUDIO.md`, `docs/MODEM.md`): bring PipeWire/AoC/CS35L41 safely into the image, wire call audio & proximity blanking, verify VoLTE calls and SMS end-to-end.
2. **Screen off & sleep proven on hardware** (`docs/POWER.md`, branch `sleep`): verify `azulejo-power` and `s2idle` RTC-wake cycles on Pixel 7 Pro.
3. **Zero external Omamobile dependencies** (`docs/OURS.md`, branch `own-kernel`): boot-test our kernel from `luisbaker/linux-azulejo`, absorb `omamobile-device-cheetah` and `omamobile-modem` bring-up in Rust, delete `base/`.
4. **Security foundation** (`docs/SECURITY.md`): central `azulejo-system` permission broker, per-app sandbox, storage encryption backed by the hardware security chip, signed packages.
5. **Everyday apps & OTA** (`docs/ROADMAP.md`, `docs/UPDATES.md`): clock with RTC alarms, contacts, calendar, browser, camera, Bluetooth, and signed A/B OTA updates with automatic rollback.
