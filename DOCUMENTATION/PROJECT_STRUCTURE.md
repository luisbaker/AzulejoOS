# AzulejoOS — Project Structure

> **Source of Truth:** Workspace `Cargo.toml` and directory layout at `d99d782`.

## 1. Top-Level Directory Map

```text
AzulejoOS/
├── Cargo.toml                 # Rust workspace (resolver = 2): crates/*, apps/*, shell
├── AGENTS.md                  # Canonical repository rules and priority queue
├── README.md                  # Public project overview
├── shell/                     # Core Wayland mobile shell (azulejo-shell)
├── apps/                      # 16 built-in Slint applications
│   ├── browser/               # azulejo.browser (uses crates/web)
│   ├── calculator/            # azulejo.calculator
│   ├── calendar/              # azulejo.calendar
│   ├── camera/                # azulejo.camera
│   ├── clock/                 # azulejo.clock
│   ├── contacts/              # azulejo.contacts
│   ├── files/                 # azulejo.files
│   ├── maps/                  # azulejo.maps
│   ├── messages/              # azulejo.messages
│   ├── music/                 # azulejo.music
│   ├── notes/                 # azulejo.notes
│   ├── phone/                 # azulejo.phone
│   ├── photos/                # azulejo.photos
│   ├── recorder/              # azulejo.recorder
│   ├── tasks/                 # azulejo.tasks
│   └── weather/               # azulejo.weather
├── crates/                    # 17 core libraries & system daemons
│   ├── alarms/                # azulejo-alarmd (RTC alarms)
│   ├── audio/                 # azulejo-audiod (PipeWire/ALSA volume & routing)
│   ├── azulejo/               # App SDK (UI helpers, paths, Storage, Tile, i18n, phone client, permissions)
│   ├── bluetooth/             # azulejo-btd
│   ├── build/                 # Build-time Slint & i18n helper (azulejo-build)
│   ├── chrome/                # Shared Slint UI chrome/components
│   ├── cli/                   # azulejo-cli (package/dev tool + app template)
│   ├── keyboard/              # On-screen virtual keyboard
│   ├── modem/                 # azulejo-modemd (Shannon S5300 SIT, IMS VoLTE/SMS, 4G/5G)
│   ├── notifications/         # azulejo-notifyd
│   ├── power/                 # Screen blanking, power key, s2idle sleep
│   ├── sandbox/               # bwrap + Landlock + seccomp + wp-security-context launcher
│   ├── sensors/               # azulejo-sensord (brightness, orientation, proximity)
│   ├── splash/                # azulejo-splash (boot splash)
│   ├── system/                # Permission broker, package manager, owner socket
│   ├── updater/               # azulejo-updated (OTA update client)
│   └── web/                   # Embedded web engine wrapper (azulejo-web)
├── recovery/                  # Standalone musl recovery OS (app, image, net, vendor, wifi)
├── system/                    # OS image files and 14 systemd service/socket units
│   └── files/units/           # azulejo-*.service, azulejo-debug.socket
├── device/                    # Per-device hardware notes and configs (e.g., cheetah)
├── base/                      # Remaining base OS / Omamobile bootstrap files (scheduled for removal)
├── docs/                      # Existing English design/protocol docs + audit summaries
├── DOCUMENTATION/             # Canonical English engineering & audit knowledge base
├── DOCUMENTACAO/              # Portuguese audit documentation tree
├── site/                      # Static project website deployed to GitHub Pages
├── tests/                     # Shell & integration test scripts
├── tools/                     # Build/dev helper scripts
├── .github/workflows/         # 7 GitHub Actions workflows (test, system, kernel, driver, recovery, release, site)
└── [LEGACY — Scheduled for cleanup]
    ├── plugin/                # Historical prototype plugin files
    ├── sdk/                   # Historical Python/QML prototype SDK
    └── preview/               # Historical PySide6 preview runner (still invoked by .github/workflows/test.yml)
```

---

## 2. Standard Built-in Application Layout

Every built-in app under `apps/<name>/` follows a uniform structure:

```text
apps/<name>/
├── azulejo.json               # App manifest (id, name, names{}, version, exec, icon, permissions[])
├── Cargo.toml                 # Depends on azulejo, slint, serde/serde_json, azulejo-build
├── build.rs                   # Compiles ui/main.slint + lang/*.po via azulejo-build
├── icon.svg                   # Monochrome vector app icon
├── lang/*.po                  # Translation catalogs (9 non-English languages required by AGENTS.md)
├── src/
│   ├── main.rs                # Thin binary entrypoint calling lib::open()
│   ├── lib.rs                 # Slint controller & callbacks
│   └── model.rs (or similar)  # Pure Rust domain logic + unit tests
├── ui/main.slint              # Slint declarative UI (Windows Phone 10 / Metro-inspired layout)
└── tests/app.rs               # Headless Slint UI integration tests
```
