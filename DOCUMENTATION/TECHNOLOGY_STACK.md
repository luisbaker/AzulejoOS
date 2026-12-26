# AzulejoOS — Technology Stack

> **Verified from:** `Cargo.toml`, `recovery/*/Cargo.toml`, `system/files/units/`, and `.github/workflows/`.

| Layer | Technology | Evidence / Configuration |
|---|---|---|
| **Primary Language** | Rust (Edition 2021, workspace `resolver = "2"`) | `Cargo.toml` (`crates/*`, `apps/*`, `shell`), `recovery/{app,image,net,vendor}` |
| **UI Framework** | Slint `1.19` (`backend-winit`, `renderer-femtovg`, `renderer-software`, `accessibility`) | `Cargo.toml` (explicitly no Qt in active Rust codebase) |
| **Display / Compositor** | Wayland (`labwc` compositor) | `system/files/units/azulejo-session@.service` |
| **Init & Service Manager** | `systemd` (14 unit/socket files) | `system/files/units/azulejo-*.service`, `azulejo-debug.socket` |
| **IPC & Serialization** | UNIX domain sockets (`SO_PEERCRED`) + newline-delimited JSON (`serde` 1, `serde_json` 1) | `crates/system/src/broker.rs`, `crates/modem/src/service.rs` |
| **Sandboxing & Isolation** | `bubblewrap`, Linux `Landlock` (`AbstractUnixSocket \| Signal`), `seccomp` BPF, Wayland `wp-security-context`, `close_range(CLOEXEC)`, `memfd` | `crates/sandbox/` |
| **Telephony / Modem** | Custom Rust Shannon S5300 SIT binary protocol over `/dev/umts_ipc0` & `/dev/umts_ipc1` + IMS (VoLTE/SMS) | `crates/modem/src/shannon/{sit,stack,ims,isim}.rs` |
| **Audio** | PipeWire / ALSA (`azulejo-audiod`), plus external CLI invocations (`pw-play`, `ffplay`, `aplay`, `pw-record`, `arecord`) in `music`/`recorder` | `crates/audio/`, `apps/music/src/library.rs`, `apps/recorder/src/model.rs` |
| **Web Engine** | Embedded web engine wrapper (`crates/web`, `azulejo-web`) | `crates/web/`, `apps/browser/` |
| **Recovery OS** | Rust static binary (`aarch64-unknown-linux-musl`), Slint DRM framebuffer, `tiny_http`, `sha_crypt` (SHA-512), `wpa_supplicant` | `recovery/app/Cargo.toml`, `recovery/README.md` |
| **Persistence** | Atomic JSON files (`paths::write_atomic`) in `$XDG_DATA_HOME/<app_id>/` and `$XDG_STATE_HOME` | `crates/azulejo/src/paths.rs`, `apps/*/src/` |
| **Internationalization** | Gettext `.po` catalogs compiled via `azulejo-build` + runtime `azulejo::tr()` / Slint `@tr()` | `crates/azulejo/src/lang.rs`, `apps/*/lang/*.po` |
| **Testing** | Rust `cargo test` + `tempfile` 3 + `azulejo` `testing` feature + legacy Python `PySide6` preview in `test.yml` | `Cargo.toml`, `.github/workflows/test.yml`, `apps/*/tests/app.rs` |
| **Static Website** | Plain HTML/CSS/JS + Open Sans WOFF2 deployed via GitHub Pages | `site/`, `.github/workflows/site.yml` |
| **CI/CD** | GitHub Actions (`ubuntu-latest` / `ubuntu-24.04`) | `.github/workflows/*.yml` |
