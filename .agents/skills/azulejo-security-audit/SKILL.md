---
name: azulejo-security-audit
description: Audit and harden AzulejoOS security boundaries including crates/sandbox (bwrap, Landlock, seccomp), SO_PEERCRED broker permissions, systemd daemon hardening, fscrypt v2 encryption, Ed25519 signing, and privacy guarantees.
---

# AzulejoOS Security Audit & Hardening Skill

Use this skill when auditing, designing, or modifying security-sensitive code in `crates/sandbox/`, `crates/system/`, `system/files/units/`, `crates/updater/`, `recovery/`, or privacy-sensitive apps (`browser`, `recorder`, `camera`, `maps`).

## Reference Context
Read `DOCUMENTATION/SECURITY/SECURITY_OVERVIEW.md`, `SECURITY_AUDIT.md`, `THREAT_MODEL.md`, `SECURITY_REMEDIATION_PLAN.md`, and `DOCUMENTATION/ARCHITECTURE_DECISIONS.md` (`ADR-001`, `ADR-004`).

## Mandatory Security Controls
1. **App Sandboxing (`crates/sandbox`):** All third-party apps and built-in apps (highest priority: `apps/browser`) must run under `bubblewrap` + mandatory `Landlock` (`Scope::AbstractUnixSocket | Scope::Signal`) + `seccomp` BPF + Wayland `wp-security-context`. Never allow sandboxed apps access to `~/` or `azulejo-system/owner`.
2. **Broker & Portals (`crates/system/src/broker.rs`):** Authenticate every client via `SO_PEERCRED`, enforce `azulejo.json` permissions, never couple directly to another app's private JSON file, and pass user-chosen files only via `SCM_RIGHTS` File/Photo Picker.
3. **Systemd Hardening (`system/files/units/`):** Every daemon must run as a dedicated non-root user where possible with `NoNewPrivileges=yes`, `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`, minimal `CapabilityBoundingSet=`, `RestrictAddressFamilies=`, and `MemoryMax=`.
4. **Encryption & Auth (`ADR-001`):** Use `fscrypt` v2 for user data directories so alarms and emergency calls work before first unlock while personal data stays ciphertext; persist PIN retry limits across reboots.
5. **Debug Guard:** Gate `azulejo-debug.socket` on unlocked session state and explicit confirmation.
6. **OTA & Recovery Integrity:** Verify Ed25519 cryptographic signatures (not SHA-256 alone) on OTA images, recovery installs, and third-party packages.
7. **Privacy in Code & Logs:** Never log SSIDs, passwords, MACs, phone numbers, IMEI, IMSI, ICCID, serial numbers, or board IDs. Ensure microphone/camera pause actually halts hardware capture.

## Verification
- Write negative tests proving unauthorized filesystem/socket access returns `EACCES`/`ENOENT`.
- Verify `systemd-analyze security <unit>` scores `< 3.0` on target Linux system.
- Run `cargo audit` (when available) and update `DOCUMENTATION/SECURITY/SECURITY_AUDIT.md`.
