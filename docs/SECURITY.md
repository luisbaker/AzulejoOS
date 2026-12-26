# Security architecture and roadmap

AzulejoOS is currently in early bring-up. This document states honestly what is *not* protected yet, and the concrete architecture required before daily use.

## Current state (honest baseline)

- **Storage:** unencrypted ext4. Anyone with physical access or recovery access can read user files.
- **Apps:** every app runs as the owner's Linux user with full access to `~/.config`, `~/.local`, and session sockets.
- **Broker prototype:** [azulejo-system](SERVICES.md#4-central-system-broker-azulejo-system) only reports protocol capabilities. The kernel peer UID limits this test socket to the same user. It cannot distinguish apps sharing that user. The broker rejects caller-supplied identity and permission fields and denies all privileged requests. It is not in the boot path and existing apps can still reach files and daemon sockets directly.
- **Boot:** the phone's bootloader is unlocked; boot images use a public test signature that verifies nothing.
- **Rootfs:** writable system image.
- **Debugging:** root SSH over USB (`azulejo-debug.socket`) is off by default and activates only if the owner places an authorized SSH key in `/home/.azulejo/debug/authorized_keys` ([DEBUG.md](DEBUG.md)). Never ship pre-installed keys, and disable USB debug while the screen is locked in release builds.

## Security milestones before daily use

### 1. Storage encryption unlocked by PIN

- Encrypt user data (LUKS2 / fscrypt) with a key derived from the owner's PIN and bound to the phone's hardware security chip (Titan M2 on Pixel 7 Pro) where supported.
- Enforce wrong-PIN rate limiting in hardware so a reboot cannot reset the retry counter.
- Keep only what is needed before first unlock (boot, emergency calls, lock screen, alarms) outside encrypted user storage.

### 2. App sandbox and permissions

- **One UID / namespace per installed app**, with private storage under its own directory and no ambient read access to other apps or `/home`.
- **Manifest permissions in `azulejo.json`** (calls, texts, contacts, camera, microphone, location, photos, background work, network), checked by `azulejo check` and shown before installation.
- **Central broker (`azulejo-system`):** all privileged operations go through one Rust daemon that checks caller identity via kernel peer credentials (`SO_PEERCRED`) and asks the owner once at runtime.
- **Scoped file/photo picker:** apps receive a single file descriptor chosen by the owner instead of full filesystem access.

### 3. Signed packages and verified updates

- Every app package and store index is signed with a developer/publisher key; updates must match the original signing key.
- System updates (OTA) are verified with AzulejoOS release keys before flashing ([UPDATES.md](UPDATES.md)).

### 4. Hardened system services and boot

- **Read-only system partition** (dm-verity / squashfs or read-only ext4) with writable state isolated to the user/data partition.
- **Least-privilege daemons:** drop root capabilities (`CapabilityBoundingSet`, `NoNewPrivileges`, `ProtectSystem=strict`, dedicated service users) in `azulejo-modemd` and future system daemons.
- **Verified boot with owner-enrolled keys** on phones that support custom AVB keys (such as Pixel devices).
- **Network & lock-screen privacy:** randomized Wi-Fi MAC per network, DNS-over-TLS option, hiding sensitive notification text on the lock screen, and blocking USB data access while locked.

### 5. Independent review

Before recommending AzulejoOS for everyday personal use, run an external security review covering recovery, encryption, IPC boundaries, modem parsing, and update verification.
