# Cloud, CI/CD & Infrastructure Security — AzulejoOS

> **Audited Commit:** `d99d782`.

## 1. Cloudflare Security Skill & Usage Report (Mandatory Disclosure)

- **Cloudflare Security Skill Status:** **UNAVAILABLE** in the current execution environment (not present in the installed skills catalog). Therefore, skill-automated Cloudflare checklists could not be executed.
- **Actual Repository Cloudflare Usage (`CONFIRMED FACT`):** Inspection of `site/`, `.github/workflows/*.yml`, and `docs/*.md` confirms **zero Cloudflare configuration, Workers, Pages, Tunnels, or `wrangler` files** exist in AzulejoOS.
- **Actual Website Hosting (`CONFIRMED FACT`):** `.github/workflows/site.yml` deploys `site/` directly to **GitHub Pages** (`https://luisbaker.github.io/AzulejoOS/`) using `actions/upload-pages-artifact@v3` and `actions/deploy-pages@v4` with least-privilege permissions (`contents: read`, `pages: write`, `id-token: write`).

### Recommendations If Cloudflare Is Added Later (`RECOMMENDATION` — Official Cloudflare Guidance)
If a custom domain with Cloudflare is placed in front of `site/` or future OTA/package distribution endpoints:
1. Enforce **TLS Full (Strict)** + **Always Use HTTPS** + **HSTS** + **DNSSEC**.
2. Configure **WAF Managed Rules** and **Rate Limiting** on OTA metadata/download endpoints to mitigate abuse/DDoS.
3. Add strict security headers (`Content-Security-Policy`, `X-Content-Type-Options: nosniff`, `Referrer-Policy`, `X-Frame-Options: DENY`).
4. Never rely on edge TLS alone for OS updates — enforce **end-to-end Ed25519 signature verification** on the device (`TSK-022`).

---

## 2. GitHub Actions CI/CD Security Audit

| Workflow | Permissions | Finding / Recommendation |
|---|---|---|
| `site.yml` | `contents: read`, `pages: write`, `id-token: write` | Good least-privilege scoping (`CONFIRMED FACT`). |
| `test.yml` | `contents: read` | Good permissions; however still runs `pip install PySide6-Essentials` for legacy `preview/preview.py` (`TD-04`). |
| All 7 workflows | Uses floating major tags (`actions/checkout@v4`, etc.) | **Recommendation:** Pin third-party Actions to full commit SHAs and add `cargo audit` / `cargo deny` (`SEC-010`). |

---

## 3. OTA & External API Supply-Chain Security

- **External APIs called by apps:**
  - `apps/weather`: `https://api.open-meteo.com/v1/forecast` (HTTPS, no API key).
  - `apps/maps`: `nominatim.openstreetmap.org`, `router.project-osrm.org`, `tile.openstreetmap.org` (HTTPS with explicit `User-Agent`).
- **OTA Distribution (`crates/updater`, `recovery/net`):** Must transition from SHA-256-only verification to **Ed25519 signed release manifests** with the public key pinned in `recovery/` and `crates/updater` (`SEC-006`, `TSK-022`).
