# Mobile Feature Gaps Analysis — AzulejoOS

> **Basis:** [MOBILE_ANDROID_IOS_COMPARISON.md](MOBILE_ANDROID_IOS_COMPARISON.md) and code audit at `d99d782`.

## 1. Essential Mobile Capabilities Missing (Must-Have for Daily Use)
1. **Bidirectional VoLTE/VoNR Call Audio (`AoC ↔ S5300`)** — Calls currently have no voice.
2. **Emergency Calls (`112`/`911`) + LockScreen Emergency Dialer + AML** — Legally and practically mandatory on a phone.
3. **Storage Encryption (`LUKS2`/`fscrypt`) + Persistent PIN Retry Limit** — Protects user data on physical loss/theft.
4. **Sandboxing of `apps/browser` & Built-in Apps + Hardened Systemd Daemons** — Essential mobile security boundary.
5. **Real Camera Capture (`libcamera`/V4L2) & Video Recording/Playback** — Core smartphone function.
6. **Real Map Tile Rendering (`apps/maps`) & GNSS Integration** — Core navigation function.
7. **Native Audio Engine (`apps/music`, `apps/recorder`) + Audio Focus + MediaSession** — Fixes destructive pause, mic privacy bug, and lock-screen controls.
8. **`cgroup v2` App Freezer + Mobile OOM Killer + Decoupled `labwc`/`shell`** — Essential for battery life and multi-app stability.
9. **Broker Completion + `SCM_RIGHTS` File/Photo Picker + Share Sheet + Sandboxed `open_app()`** — Core inter-app workflow.
10. **Ed25519 Signed OTA + `boot-confirm` Rollback** — Prevents bricking during updates.

## 2. High-Value UX & Platform Gaps
- **StatusBar Privacy Indicators** (mic/camera/location active dots).
- **Complete 10-Language Localization** (including RTL verification for Arabic `ar`).
- **MMS Support & Message Search** in `apps/messages`.
- **Background Reminders** for `apps/calendar` and `apps/tasks`.
- **Accessibility Verification** (screen reader support, touch target minimums, dynamic text scaling).
- **USB Debug Lock Guard** (`azulejo-debug.socket` gated on unlocked screen + host confirmation).

## 3. Optional / Post-v1.0 Ecosystem Features
- System Keystore (`azulejo-keystored`) + CardDAV/CalDAV/IMAP sync (`apps/mail`).
- Graphical App Store / Package Manager (`azulejo.store`).
- Biometric unlock (fingerprint sensor bring-up).
- NFC / contactless & eSIM LPA management.
