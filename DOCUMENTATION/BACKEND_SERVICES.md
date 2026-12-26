# Backend & Static Distribution Services Specification — AzulejoOS

> **Philosophy:** AzulejoOS is **local-first, account-free, and zero-tracking**. It does **not** require a heavy dynamic cloud backend or proprietary user accounts to reach v1.0.  
> **Timing Recommendation:** Define the static contracts now so `azulejo-updated`, `recovery/net`, and `crates/system/src/packages.rs` share one exact format; defer dedicated server hosting until pre-v1.0 (use GitHub Releases / static CDN until then).

---

## 1. What AzulejoOS Needs Now ($0 Static File Infrastructure)

### 1.1. OTA Update Distribution (`azulejo-updated` & `recovery/net`)
Served from GitHub Releases today and portable to any static HTTP/CDN host (e.g., object storage + CDN) later:

```text
https://<mirror>/ota/
└── channels/
    ├── stable/
    │   └── <device-codename>/
    │       ├── manifest.json          # version, build_date, min_recovery, sha256, size_bytes, url, changelog
    │       ├── manifest.json.sig      # Mandatory Ed25519 detached signature (verified against pinned pubkey)
    │       └── azulejo-<codename>-<ver>.img.zst
    └── beta/
        └── <device-codename>/...
```

- **Security:** Both `azulejo-updated` and `recovery/` MUST verify `manifest.json.sig` (Ed25519) before accepting any metadata, and verify SHA-256 of the downloaded image before writing.
- **Privacy:** Zero device serials, IMEIs, or tracking IDs in HTTP requests (`User-Agent: AzulejoOS-Updater/<ver>` only).

### 1.2. Third-Party Package Repository (`crates/system/src/packages.rs`)
Same static signed model:
```text
https://<mirror>/packages/
├── index.json                         # app id, version, arch, permissions[], sha256, download url
├── index.json.sig                     # Ed25519 signature
└── <app_id>-<ver>-<arch>.azpkg        # Signed package archive
```

---

## 2. External Open Services Already Used (No Proprietary Backend Required)

| Service | Used By | Endpoint / Standard | Privacy & Future Scaling |
|---|---|---|---|
| **Weather** | `apps/weather` | Open-Meteo (`api.open-meteo.com`, no API key) | Zero location tracking (manual city selection) |
| **Maps / Routing** | `apps/maps` | OpenStreetMap (Nominatim, OSRM, Raster Tiles) | Explicit consent; future self-hosted tile/OSRM mirror optional if volume grows |
| **Time Sync** | `systemd-timesyncd` | Standard NTP pools | Standard OS time sync |
| **Contacts / Calendar Sync** | Future `apps/contacts`, `apps/calendar` | Open **CardDAV / CalDAV** (Nextcloud, Radicale, Fastmail, etc.) | User brings their own server — zero AzulejoOS account lock-in |

---

## 3. Optional Post-v1.0 Backend Services (Defer Until After v1.0)
1. **Push Notifications without Google:** Support **UnifiedPush** (`ntfy` / NextPush) so apps can receive background push messages using a user-chosen or community relay.
2. **Delta OTA Server:** Binary delta patches (`bsdiff`/`zstd` or `casync`/`desync`) to cut OTA download size by 70–90%.
3. **Optional Tile / Geocoding Mirror:** Dedicated OSM tile/OSRM mirror once active user count exceeds public OSM fair-use limits.
