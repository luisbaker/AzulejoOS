# AI Project Rules (Canonical Alignment with `AGENTS.md`)

1. **Repository Is Source of Truth:** Inspect actual code before claiming status. Never invent files, symbols, test results, or security findings.
2. **Rust + Slint Only:** Never add Python or Qt code.
3. **English Documentation & 10-Language UI:** All code, comments, docs, and commits in plain English. All user-facing strings in `crates/azulejo`, `shell`, `apps`, and `crates/cli/template` must be translated across all 9 non-English `.po` files (`zh, hi, es, fr, ar, bn, pt, ru, id`) and `azulejo.json` `names`.
4. **Zero New Omamobile Dependencies:** Never add `omamobile-*` packages, `/etc/omamobile/*` paths, or external Omamobile downloads. Use `azulejo-*`, `/etc/azulejo/`, `/run/azulejo-*`, `device/<codename>/`.
5. **Privacy & No Secrets:** Never commit firmware blobs, calibration data, SSH keys, passwords, or log SSIDs, MACs, phone numbers, IMEI, IMSI, ICCID, or serial numbers.
6. **Git Hygiene:** Work in an isolated branch/worktree per task. Commit under the repository's configured user (`luisbaker`). Never add co-author trailers or assistant/tool names in commits, code, or docs. Never force-push shared branches.
7. **Real-Phone Safety:** Never dial real/emergency numbers, never reboot/flash/write partitions, never suspend, and never stop unrelated services on an attached phone without explicit owner approval.
8. **Evidence-Based Reporting:** Distinguish `CONFIRMED FACT`, `CONFIRMED DEFECT`, `POTENTIAL ISSUE`, `UNVERIFIED`, and `RECOMMENDATION`. Never mark a task completed without running relevant tests and updating documentation.
