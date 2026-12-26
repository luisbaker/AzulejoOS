# Security Overview — AzulejoOS

> **Audited Commit:** `d99d782`. Aligned with OWASP MASVS / MASTG principles adapted to a Linux/Rust mobile operating system.  
> **Sensitive Data Policy:** No passwords, keys, tokens, SSIDs, MAC addresses, IMEI, IMSI, ICCID, or serial numbers appear in this document.

## 1. Current Security Posture

AzulejoOS already implements strong foundational security primitives:
- **Real Linux Sandbox (`crates/sandbox`):** Combines `bubblewrap` namespaces, mandatory `Landlock` (`Scope::AbstractUnixSocket | Scope::Signal`), `seccomp` BPF filtering, Wayland `wp-security-context`, `close_range(CLOEXEC)`, and `memfd`.
- **Authenticated Local IPC:** `crates/system/src/broker.rs` verifies caller identity via kernel `SO_PEERCRED`.
- **Privacy-Aware Modem Logging:** `crates/modem/src/shannon/sit.rs` redacts payload contents in `Debug` formatting so subscriber identities are not written to `journald`.
- **Physical Consent in Recovery:** `recovery/app` generates a fresh 6-digit `/dev/urandom` code per boot, hashes user PINs with SHA-512 (`sha_crypt`), verifies SHA-256 of incoming images, and requires on-device physical confirmation before erasing storage.

However, **five critical gaps** prevent production deployment today:
1. Unencrypted `data` partition (`SEC-001`).
2. `apps/browser` and all 16 built-in apps run outside `crates/sandbox` (`SEC-002`).
3. Seven root `systemd` daemons have zero hardening directives (`SEC-003`).
4. `azulejo-debug.socket` allows USB SSH regardless of lock-screen state (`SEC-004`).
5. `apps/recorder` pause button leaves microphone capture running (`SEC-005`).

## 2. OWASP MASVS Control Mapping

| MASVS Domain | Current AzulejoOS Status | Key Gap / Reference |
|---|---|---|
| **MASVS-STORAGE** (Data at Rest) | **FAIL** | Unencrypted `ext4` `data` partition (`SEC-001`); no system Keystore. |
| **MASVS-CRYPTO** (Cryptography) | **PARTIAL** | SHA-512 PIN hash & SHA-256 image integrity exist; no Ed25519 signature verification for OTA/recovery/packages (`SEC-006`). |
| **MASVS-AUTH** (Authentication) | **PARTIAL** | LockScreen PIN exists, but retry counter is in-memory only (reset on reboot; no Titan M2 persistence) (`SEC-007`). |
| **MASVS-NETWORK** (Transport) | **PARTIAL** | HTTPS used for Open-Meteo/OSM/OSRM via external `curl`; `recovery/net` has Rust TLS; no certificate pinning for OTA. |
| **MASVS-PLATFORM** (IPC & Permissions) | **PARTIAL** | `SO_PEERCRED` broker exists, but 5 permissions unserved, `open_app` disabled in sandbox, and built-in apps bypass sandbox (`SEC-002`, `SEC-008`). |
| **MASVS-PRIVACY** (Sensors & Logs) | **PARTIAL** | Privacy-first defaults in `weather`/`maps` and redacted modem logs; broken mic pause in `recorder` (`SEC-005`) and no StatusBar mic/cam/GPS indicators (`SEC-009`). |
| **MASVS-RESILIENCE** (OS Hardening) | **FAIL** | 7 root daemons unhardened (`SEC-003`); `azulejo-debug.socket` unguarded (`SEC-004`). |
