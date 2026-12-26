# Threat Model — AzulejoOS

> **Audited Commit:** `d99d782`.

## 1. Critical Assets
1. **User Personal Data:** SMS/call history, contacts, photos, voice recordings, notes, calendar, tasks, saved map locations.
2. **Radio Calibration & Identity Partitions:** Modem NV/EFS/IMEI partitions (must remain strictly read-only from recovery and OS).
3. **Authentication Material:** User PIN hash, SIM PIN, Wi-Fi credentials, SSH `authorized_keys`.
4. **System Integrity:** `system` partition, `init_boot` recovery image, kernel/DTBO, OTA update artifacts.

## 2. Trust Boundaries
- **Boundary 1 (Untrusted Web/Network → `apps/browser`):** Currently **BROKEN** because `apps/browser` runs outside `crates/sandbox` (`SEC-002`).
- **Boundary 2 (Third-Party App → Owner Session):** Enforced by `crates/sandbox` (`bwrap`, `Landlock`, `seccomp`, `wp-security-context`) + `SO_PEERCRED` broker.
- **Boundary 3 (User Session → System Daemons):** Enforced by UNIX socket permissions; weakened by daemons running as unrestricted `root` (`SEC-003`).
- **Boundary 4 (Physical/USB Attacker → Device):** Enforced in `recovery/` via 6-digit random code + physical on-screen confirmation; weakened in normal OS by unencrypted `data` (`SEC-001`), unlocked `azulejo-debug.socket` (`SEC-004`), and in-memory PIN retry counter (`SEC-007`).

## 3. Priority Attack Scenarios

| Scenario | Entry Vector | Current Outcome | Mitigating Tasks |
|---|---|---|---|
| **Malicious Web Page** | Exploit in `crates/web` inside `apps/browser` | Full owner read/write to all user data and `azulejo-system/owner` | `TSK-002` (Sandbox Browser) |
| **Lost / Stolen Phone** | Boot to fastboot/recovery or USB access | Plaintext extraction of entire `data` partition | `TSK-005` (LUKS2/`fscrypt` + PIN persistence), `TSK-019` (Debug Lock Guard) |
| **Compromised OTA Mirror / MITM** | Serving modified image + matching SHA-256 | Accepted by `recovery` / `updated` because no Ed25519 signature is verified | `TSK-022` (Mandatory Ed25519 signing) |
| **Malformed RF / BT Packet** | Exploit in `azulejo-btd` or `azulejo-modemd` | Immediate unrestricted root execution | `TSK-003` (Systemd daemon hardening) |
