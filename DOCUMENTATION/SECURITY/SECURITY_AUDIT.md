# Detailed Security Audit Findings — AzulejoOS

> **Audited Commit:** `d99d782`. All findings are strictly evidence-based.

---

## Critical Findings

### `SEC-001` — Unencrypted User Data Partition (`CONFIRMED FACT` | `CRITICAL`)
- **Affected Component:** `recovery/app/src/gpt.rs`, `recovery/README.md`, `system/`
- **Evidence:** `recovery/README.md` explicitly confirms *"Your files aren't encrypted."* All app stores (SMS, contacts, call history, notes, photos, recordings) reside on plaintext `ext4`.
- **Risk & Impact:** Physical loss or theft allows trivial extraction of all personal data via fastboot/recovery.
- **Remediation:** Enable `LUKS2` or `fscrypt` v2 encryption on `data`, unlocking via user PIN (+ hardware security chip when available).
- **Validation:** Boot into recovery without entering PIN and verify `$HOME` / app data cannot be read.

### `SEC-002` — `apps/browser` and All 16 Built-in Apps Run Unsandboxed (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected Component:** `crates/sandbox/`, `crates/system/src/packages.rs`, `shell/`, `apps/browser/`
- **Evidence:** `crates/sandbox` is only invoked for third-party packages (`packages::outside`). `apps/browser` (`crates/web`) parses untrusted web content as the owner user with access to `$HOME` and `azulejo-system/owner`.
- **Risk & Impact:** Any renderer/JS exploit grants full owner compromise across all apps and system controls.
- **Remediation:** Launch `apps/browser` inside `crates/sandbox` immediately (`TSK-002`), then migrate all 15 remaining built-in apps (`TSK-013`).
- **Validation:** Attempt to read `/home/<user>` and connect to `azulejo-system/owner` from inside `azulejo-browser` process; verify `EACCES`/`ENOENT`.

### `SEC-003` — Seven Systemd Daemons Run as Unrestricted `root` (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected Component:** `system/files/units/azulejo-{modemd,audiod,btd,sensord,alarmd,notifyd,updated}.service`
- **Evidence:** All 7 units execute as `root` with `StartLimitIntervalSec=0`, `RestartSec=1`, and zero hardening directives (`NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`, `CapabilityBoundingSet`, `MemoryMax`).
- **Risk & Impact:** A memory corruption or parser bug in Bluetooth (`btd`), modem (`modemd`), or OTA (`updated`) immediately yields unrestricted root execution.
- **Remediation:** Assign dedicated service users, restrict Linux capabilities to exact device nodes, enforce `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`, and `MemoryMax`.
- **Validation:** `systemd-analyze security <unit>` scores `< 3.0` on all 7 daemons without breaking device operation.

### `SEC-004` — USB Debug SSH Active While Screen Is Locked (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected Component:** `system/files/units/azulejo-debug.socket`, `azulejo-debug@.service`
- **Evidence:** `azulejo-debug.socket` accepts SSH connections over USB (`172.16.42.1:2222`) whenever `authorized_keys` is present, independent of LockScreen state.
- **Risk & Impact:** Any paired/stolen SSH key or unlocked host can obtain root shell while the phone is locked.
- **Remediation:** Gate `azulejo-debug.socket` on unlocked session state and explicit on-screen confirmation (or require developer-mode toggle per session).
- **Validation:** Verify connection to `172.16.42.1:2222` is refused while screen is locked.

### `SEC-005` — Microphone Continues Recording While `apps/recorder` Shows "Paused" (`CONFIRMED DEFECT` | `CRITICAL`)
- **Affected Component:** `apps/recorder/src/model.rs:254-269`
- **Evidence:** `pause_recording()` only updates `self.state = CaptureState::Paused`; `capture_proc` (`pw-record`/`arecord`) is never paused or stopped.
- **Risk & Impact:** Covert/unintended audio capture violating user privacy expectations.
- **Remediation:** Pause/stop actual audio capture stream on pause; switch to native PipeWire capture.
- **Validation:** Record → Pause → speak → Resume → Stop; verify audio spoken during pause is absent from WAV.

---

## High & Medium Findings

- **`SEC-006` (`HIGH` — `CONFIRMED FACT`):** No Ed25519 cryptographic signature verification on OTA images (`crates/updater`), recovery installs (`recovery/app/src/server.rs`), or third-party packages — only SHA-256 integrity is checked.
- **`SEC-007` (`HIGH` — `CONFIRMED FACT`):** LockScreen PIN retry backoff is in-memory only; rebooting resets failed attempts (no Titan M2 / persistent counter).
- **`SEC-008` (`HIGH` — `CONFIRMED FACT`):** Broker directly reads `azulejo.calendar/events.json` and leaves 5 permissions unserved (`Calls, Texts, Position, Alarms, Background`).
- **`SEC-009` (`MEDIUM` — `CONFIRMED FACT`):** No StatusBar privacy indicators when microphone, camera, or GNSS is active.
- **`SEC-010` (`MEDIUM` — `CONFIRMED FACT`):** No automated dependency vulnerability scanning (`cargo audit` / `cargo deny`) in `.github/workflows/`.
