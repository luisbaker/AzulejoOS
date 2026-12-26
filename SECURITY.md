# Security Policy

> [!WARNING]
> **AzulejoOS is early work and not ready for daily use or private data.**
> - User storage is **not encrypted** yet.
> - Apps are **not sandboxed** from each other or from user files yet.
> - Emergency calls (112, 911) **do not work** yet.
> - Development images may include USB cable debugging when explicitly enabled by the owner ([docs/DEBUG.md](docs/DEBUG.md)).

## Reporting a vulnerability

Do **not** open a public GitHub issue for security bugs.

Report vulnerabilities privately using **GitHub Security Advisories** ("Report a vulnerability" in the repository's **Security** tab). Include:

- Which component is affected (`azulejo-modemd`, `azulejo-power`, `azulejo-shell`, `recovery`, `system`, `crates/azulejo`, or a packaged unit/rule).
- Steps to reproduce or a proof of concept.
- Impact and any suggested fix.

Please scrub personal data (IMEI, IMSI, ICCID, phone numbers, Wi-Fi credentials, MAC addresses, serial numbers) from any attached logs.

## Scope

In scope:
- Privilege escalation through systemd units, polkit rules, udev rules, sockets, or IPC handlers.
- Arbitrary code execution or data leaks in `azulejo-shell`, `azulejo-modemd`, `azulejo-power`, `recovery`, or built-in apps.
- Update, package, or recovery image verification bypasses.
- Modem protocol parsing bugs (memory safety, denial of service, unintended radio commands).

Out of scope:
- Missing security features already tracked as unbuilt on our roadmap (storage encryption, app sandboxing, verified boot) — see [docs/SECURITY.md](docs/SECURITY.md) for the planned security architecture.
- Vulnerabilities inside proprietary device bootloaders or chip firmware (report those to the hardware vendor).

## Security roadmap

See [docs/SECURITY.md](docs/SECURITY.md) for the threat model and the milestones required before AzulejoOS is recommended for everyday use.
