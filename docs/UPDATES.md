# Updates, rollback, and migrations

How AzulejoOS is installed today, and how over-the-air (OTA) updates will work without risking a bricked phone.

## Today

- Installation runs through our own [recovery](../recovery/README.md) over USB, verifying the image's SHA-256 checksum before writing.
- The owner's debug keys (`/home/.azulejo/debug/`) and home data are kept separate from the root filesystem, and so are messages, alarms, networks, pairings and choices (`/home/.azulejo/kept/`, from the first system that has `azulejo-keep`). But full seamless OTA updates do not exist yet.

## Target OTA design

### 1. Signed A/B updates

- Ship signed system images (and binary deltas between consecutive releases) over HTTPS.
- Verify the signature against pinned AzulejoOS release keys *before* touching any slot or partition.
- Write the update into the inactive slot (or inactive system image) while the phone keeps running normally.

### 2. Automatic rollback

- Mark the newly updated slot as *unconfirmed* with a limited boot attempt counter (e.g. 2 tries).
- Only mark the slot *good* after a boot health check passes:
  - Kernel and initramfs mounted root.
  - Display session (`azulejo-shell`) started and rendered.
  - Core daemons (`azulejo-modemd`, `azulejo-power`) stayed alive without crash-looping.
- If the new build fails to reach healthy state, the recovery/bootloader automatically falls back to the previous known-good slot without losing user data.

### 3. Data and config migrations

- Every persistent user schema (`start.json`, message store, call log, contacts, settings) carries an explicit version number.
- Migrations run forward cleanly on first start of a new version, keeping a backup copy until the slot is marked good so a rollback never corrupts user data.
- Each schema change includes a unit test migrating real sample data from every previous supported version.

### 4. Recovery reset options

- **Repair system:** reinstall system files without touching `/home` or user data.
- **Factory reset:** wipe user data and keys cleanly while leaving recovery intact.
