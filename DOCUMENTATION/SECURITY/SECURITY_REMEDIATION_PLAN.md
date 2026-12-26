# Security Remediation Plan — AzulejoOS

| Order | Finding ID | Task ID | Action | Verification Gate |
|---|---|---|---|---|
| 1 | `SEC-005` | `TSK-001` | Fix `apps/recorder` pause to halt real microphone capture | Unit + audio capture test confirms zero recording while paused |
| 2 | `SEC-002` | `TSK-002` | Sandbox `apps/browser` via `crates/sandbox` | Negative test confirms `apps/browser` cannot read `~/` or `owner` socket |
| 3 | `SEC-003` | `TSK-003` | Harden all 7 root `systemd` daemons | `systemd-analyze security` < 3.0 on all 7 units |
| 4 | `SEC-001`, `SEC-007` | `TSK-005` | Encrypt `data` partition (`LUKS2`/`fscrypt`) + persist PIN retry limit | Offline recovery inspection confirms ciphertext; reboot preserves backoff |
| 5 | `SEC-004` | `TSK-019` | Gate `azulejo-debug.socket` on unlocked screen | USB SSH refused while screen is locked |
| 6 | `SEC-008`, `SEC-002` | `TSK-012`, `TSK-013` | Complete broker permissions + `SCM_RIGHTS` picker + sandbox all 16 built-in apps | All built-in apps pass functional tests inside `crates/sandbox` |
| 7 | `SEC-009` | `TSK-017` | Add StatusBar mic/camera/GPS privacy indicators | Visual/state test confirms indicator lights up on sensor open |
| 8 | `SEC-006`, `SEC-010` | `TSK-022` | Mandatory Ed25519 signing for OTA/recovery/packages + `cargo audit` in CI | Tampered image/package rejected; CI fails on high/critical advisories |
