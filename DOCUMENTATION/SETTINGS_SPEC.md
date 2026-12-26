# Settings (`shell/ui/settings.slint`) Audit & Missing Capabilities Specification

> **Audited Commit:** `d99d782`.  
> **Current Implementation:** `shell/ui/settings.slint` currently implements **28 settings pages**: `display`, `sound`, `notices`, `battery`, `storage`, `about`, `bluetooth`, `gadget`, `wifi`, `net`, `mobile`, `esim` (placeholder note), `plane`, `tiles`, `colours`, `background`, `lock-pictures`, `start-pictures`, `lock`, `clock`, `zones`, `language`, `text`, `contrast`, `motion`, `version` (updates), `power`, `pin`, `permissions`, `limits`.

Despite this strong foundation, **critical everyday mobile settings expected on Android and iOS are still missing** and must be added systematically.

---

## 1. Missing Mobile Network & Telephony Settings (High Priority)

| Missing Setting | Android / iOS Baseline | Required Backend Support | Priority |
|---|---|---|---|
| **Manual Network Operator Search (PLMN Scan)** | Automatic vs. manual carrier scan & selection | `azulejo-modemd` PLMN scan + manual select SIT command | **P1** |
| **Preferred Network Type** | `5G SA+NSA` / `5G NSA` / `4G only` / `3G` / `2G` | `azulejo-modemd` (`NR_MODE` + allowed RATs) | **P1** |
| **APN Editor** | View, add, edit, reset Internet & MMS APNs | `azulejo-modemd` APN store & reload | **P1** |
| **Data Roaming Toggle & Dual-SIM Routing** | Independent default SIM for Data, Calls, SMS + Roaming toggle | `azulejo-modemd` (`data_sim` exists; add calls/SMS SIM & roaming persistence) | **P1** |
| **SIM PIN Management** | Enable, disable, and change SIM PIN inside Settings (not only at boot) | `azulejo-modemd` SIM lock/change PIN | **P1** |
| **Call Settings** | Call forwarding, call waiting, caller ID visibility, voicemail number | `azulejo-modemd` supplementary services (SS/USSD) | **P2** |
| **eSIM Management (`esim` page)** | Add (QR code), enable, disable, delete eSIM profiles | Local Profile Assistant (LPA) — currently placeholder text | **P2** |

---

## 2. Missing Connectivity & Networking Settings

| Missing Setting | Android / iOS Baseline | Required Backend Support | Priority |
|---|---|---|---|
| **Wi-Fi Hotspot & USB Tethering** | Share mobile data over Wi-Fi AP (SSID/password/band) or USB | NetworkManager AP mode + `iptables`/`nftables` NAT | **P1** |
| **VPN (WireGuard / OpenVPN)** | Import/configure VPN profiles + always-on kill switch | NetworkManager VPN / `wg-quick` | **P2** |
| **Private DNS (DoT / DoH)** | Automatic / Custom DNS-over-TLS hostname | `systemd-resolved` DNSOverTLS config | **P2** |
| **Advanced Wi-Fi** | Hidden SSID join, static IP/DNS, HTTP proxy, QR code share | NetworkManager connection editor | **P2** |
| **NFC Toggle** | Enable/disable NFC reader & contactless | NFC daemon (`neard` / kernel NFC) | **P3** |

---

## 3. Missing System, Privacy & Everyday Usability Settings

| Missing Setting | Android / iOS Baseline | Required Backend Support | Priority |
|---|---|---|---|
| **Global Settings Search Bar** | Instant search across all settings pages and options | Local index in `shell/src/settings.rs` | **P1** |
| **App Manager** | List all apps, storage/cache usage, clear cache, force stop, uninstall, default apps (browser/phone/SMS) | `crates/system/src/packages.rs` + `cgroup v2` | **P1** |
| **Location (GNSS) Settings** | Global location toggle + per-app permission list | Location daemon + broker `Permission::Position` | **P1** |
| **Do Not Disturb (DND) & Schedule** | Silence notifications/calls with exceptions (starred contacts / repeat callers) | `azulejo-notifyd` + `azulejo-audiod` | **P1** |
| **Developer Options** | Explicit toggle for `azulejo-debug.socket` (USB SSH), system logs export | `systemd` socket gate + LockScreen auth (`SEC-004`) | **P1** |
| **Backup & Factory Reset** | Local/USB encrypted backup + clean user-data wipe | `recovery/` + `fscrypt` key wipe | **P2** |
| **Quick Panel Essentials** | Flashlight (torch LED), Screen rotation lock, Screenshot, Screen recording | `azulejo-power` / `labwc` / `wl-copy` / `wf-recorder` | **P1** |
| **Battery Usage Breakdown** | Per-app battery/CPU wake stats & screen-on time | `cgroup v2` accounting + `azulejo-power` | **P2** |
