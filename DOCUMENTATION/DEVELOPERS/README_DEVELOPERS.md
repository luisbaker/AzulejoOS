# AzulejoOS — Developer Guide

> **Canonical Reference:** Always read `AGENTS.md`, `DOCUMENTATION/SYSTEM_ARCHITECTURE.md`, and `DOCUMENTATION/PROJECT_STATUS.md` before changing code.

## 1. Environment Setup
- **Rust toolchain:** Stable Rust (`rustup update stable`), edition 2021.
- **Linux desktop / CI dependencies** (from `.github/workflows/test.yml`): `libegl1`, `libgl1`, `libxkbcommon0`, `libdbus-1-3`, `libfontconfig1`, `libfontconfig-dev`, `fonts-open-sans`.
- **Recovery cross-compilation:** `rustup target add aarch64-unknown-linux-musl`.

## 2. Build & Run Locally
```sh
# Fast targeted tests (preferred locally; leave full ARM64/image builds to GitHub Actions)
cargo test -p azulejo --test languages
cargo test -p azulejo-modem
cargo test -p azulejo-power
cargo test -p azulejo-shell
cargo test -p azulejo-recorder
cargo test -p azulejo-music
cargo test -p azulejo-maps

# Run a single app on desktop (Wayland/X11/Windows via winit)
cargo run -p azulejo-weather
cargo run -p azulejo-tasks

# Build recovery for ARM64 musl
cd recovery/app && cargo build --release --target aarch64-unknown-linux-musl
```

## 3. Coding Standards
1. **Rust + Slint only:** Never introduce Python or Qt code.
2. **Pure logic separation:** Keep state machines, parsers, and policies separate from Linux/hardware I/O so unit tests run headlessly on any PC without a phone.
3. **Atomic persistence:** Always use `azulejo::paths::write_atomic` and propagate/surface I/O errors instead of discarding `Result`/`bool`.
4. **One door per resource:** Never add side-channels to hardware or daemon state; keep app-side IPC clients inside `crates/azulejo` and follow `docs/INTERNAL-API.md`.
5. **Mandatory 10-language i18n:** Every user-facing string (`tr(...)` / `@tr(...)`) must be translated across all 9 non-English `.po` files (`zh, hi, es, fr, ar, bn, pt, ru, id`) and `apps/*/azulejo.json` `names`.
6. **Zero external CLI shells in apps:** Prefer Rust libraries/syscalls over `Command::new("curl"|"df"|"pw-play"|"pw-record")`.
7. **Privacy in logs:** Never log SSIDs, passwords, MACs, phone numbers, IMEI, IMSI, ICCID, serial numbers, or board IDs.

## 4. Internal APIs & IPC
- **Modem (`azulejo-modemd`):** `/run/azulejo-modem/state.json` (snapshot) and `/run/azulejo-modem/socket` (newline-delimited JSON: `status`, `subscribe`, `data_sim`, `sim-pin`, `dial`, `accept`, `hangup`, `delete-call`, `dtmf`, `audio`, `sms-list`, `sms-delete`, `sms-send`, `sms-status`).
- **Broker (`crates/system/src/broker.rs`):** `SO_PEERCRED`-authenticated UNIX socket serving `contacts`, `calendar`, `notify`, `tile`, `home`, `search`.
- **Live Tiles:** `azulejo::Tile::new("<app_id>").update(count, title, body)` / `.clear()`.
- **Settings KV:** `azulejo::Storage::open("<app_id>")`.

## 5. Deployment & Troubleshooting
- **System images & ARM64 builds:** Executed via GitHub Actions (`.github/workflows/system.yml`, `recovery.yml`, `kernel.yml`).
- **Website (`site/`):** Auto-deployed to GitHub Pages on `main` via `.github/workflows/site.yml`.
- **Windows worktree push issue:** If `git push` inside a nested worktree fails with `fatal: '$GIT_DIR' too big`, push from the main repo path: `git -C <main-repo> push -u origin <branch>`.
