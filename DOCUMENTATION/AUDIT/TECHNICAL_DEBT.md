# Technical Debt Audit — AzulejoOS

> **Audited Commit:** `d99d782`.

| ID | Category | Debt Description | Evidence | Recommended Refactor |
|---|---|---|---|---|
| `TD-01` | Architecture | **Monolithic `shell/src/lib.rs`:** Home, App List, LockScreen, Settings, Notification Shade, SIM PIN, Wi-Fi, BT, and Updates are concentrated in one large file. | `shell/src/lib.rs` | Split into domain submodules (`home.rs`, `lock.rs`, `shade.rs`, `sim_pin.rs`, `settings/`). |
| `TD-02` | Portability | **Omamobile & Pixel 7 Pro remnants:** `/etc/omamobile/*`, `gs201-cheetah.bin`, `base/`, and `recovery/` relying on external `boot`/`vendor_boot`. | `system/files/units/`, `base/`, `recovery/README.md` | Move device specifics into `device/<codename>/` + `/etc/azulejo/device.conf` and integrate `recovery/vendor`. |
| `TD-03` | Persistence | **Flat JSON rewrites for all stores:** SMS, contacts, call history, calendar, notes, tasks, music, recordings, and maps rewrite entire JSON files on every mutation. | `apps/*/src/model.rs` | Migrate high-volume stores (SMS, Contacts, Call History, Music) to SQLite with FTS5 search; keep atomic JSON for small config stores. |
| `TD-04` | Legacy Code | **Obsolete Python/QML prototype directories & CI step:** `plugin/`, `sdk/`, `preview/` remain at repo root, and `.github/workflows/test.yml` still installs `PySide6-Essentials`. | `plugin/`, `sdk/`, `preview/`, `.github/workflows/test.yml` | Archive or remove legacy prototype directories and align `test.yml` strictly to Rust/Slint CI. |
| `TD-05` | Coupling | **Broker reads `azulejo.calendar/events.json` directly:** Tightly couples `crates/system` to `apps/calendar` internal file format. | `crates/system/src/broker.rs` | Define a versioned shared schema crate or IPC service boundary. |
| `TD-06` | SDK Design | **Misplaced timestamp helper:** `weather`, `tasks`, `recorder`, `maps` import `azulejo::phone::now_ms()`. | `apps/{weather,tasks,recorder,maps}/src/` | Move to `azulejo::time::now_ms()` and add `today_local_iso()`. |
| `TD-07` | External CLIs | **Shelling out to `curl`, `df`, `pw-play`, `pw-record`, `arecord`:** Fragile in strict sandboxes and lacks proper stream/error control. | `apps/{weather,maps,files,music,recorder}/src/` | Use Rust HTTP (`ureq`+`rustls`), `statvfs`, and native PipeWire/audio crates. |
| `TD-08` | Error Handling | **Ignored persistence errors (`let _ = self.save()`):** Several paths in `apps/music` and `apps/maps` silently discard write failures. | `apps/music/src/library.rs`, `apps/maps/src/lib.rs` | Propagate errors and surface user-facing toast via `invoke_say`. |
| `TD-09` | CI & Supply Chain | **No `cargo audit` / `cargo deny` or workspace-wide 10-language CI gate.** | `.github/workflows/` | Add security advisory scanning and mandatory 10-language validation across all 16 apps. |
