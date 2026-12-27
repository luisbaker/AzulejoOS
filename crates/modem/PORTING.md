<!-- SPDX-License-Identifier: MIT -->
# Porting `azulejo-modem` to another modem

This guide explains how [`crates/modem`](.) is structured and how to add a
driver for a new modem family without changing the rest of AzulejoOS.
For broader background on cellular generations, standards and open-source
references, see [`docs/MODEM.md`](../../docs/MODEM.md).

---

## 1. Architecture: common service vs. modem driver

`azulejo-modem` splits cleanly into two halves:

| File | Role | Modem-specific? |
| --- | --- | --- |
| `src/service.rs` | SIM selection, saved preferences, calls, SMS queueing, PIN guard, JSON status & Unix socket API | No |
| `src/apn.rs`, `apn/apn.tsv` | Carrier APN lookup from IMSI prefix | No |
| `src/sms.rs`, `src/store.rs` | GSM/UCS-2 SMS PDU codec and persistent storage | No |
| `src/net.rs` | Brings up the data netdev (`ip`, `resolvectl`), metric `700` behind Wi-Fi (`600`), connectivity proof | No |
| `src/main.rs` | Event loop: opens channels, polls FDs, runs `Service`, runs `Net`, writes `/run/azulejo-modem/state.json` | Transport only (see §4) |
| `src/modem.rs` | The `Modem` trait, `Kind` registration, and shared types (`Line`, `Place`, `Ask`, `Heard`, `Connection`) | Contract |
| `src/shannon/` | Reference driver for the Pixel 7 Pro's Samsung Shannon S5300 (SIT protocol) | Yes |

### Sans-I/O driver rule

A driver **never opens files/sockets, never spawns threads, and never sleeps**.
`main.rs` owns all I/O and drives the implementation through three methods:

- `next(channel)` — returns the next raw message to write to `channel`, or `None`.
- `take(channel, raw)` — feeds one raw message read from `channel`.
- `tick(now)` — monotonic elapsed time since startup (called after every message and roughly once a second).

Because of this design, every state transition, retry timer, protocol parser,
and failure path can be tested deterministically with `cargo test -p azulejo-modem`
on any host OS without a phone.

---

## 2. Implementing a new driver (`src/modem.rs`)

Create a new module `src/<family>/mod.rs` (for example `src/qmi/`, `src/mbim/`,
or `src/at/`), export a `pub const KIND: Kind`, and add it to `KINDS` in
`src/modem.rs`:

```rust
pub const KINDS: &[Kind] = &[
    crate::shannon::KIND,
    crate::qmi::KIND,
];
```

`choose()` selects the first `Kind` whose `channels[0]` exists on the system
(or the first entry when `AZULEJO_MODEM_LINES` is set in simulator tests).

### `Kind` and `Start`

```rust
pub struct Kind {
    pub name: &'static str,
    pub channels: &'static [&'static str],
    pub up: (&'static str, u32, i32),
    pub files: Option<(&'static str, fn(&[u8]) -> (Vec<Vec<u8>>, bool))>,
    pub start: fn(Start) -> Box<dyn Modem>,
}
```

- `channels`: device paths opened in order (`0`, `1`, ...). On Shannon, each
  SIM slot has its own IPC channel (`/dev/umts_ipc0`, `/dev/umts_ipc1`).
- `up`: `(device, ioctl_request, expected_value)` polled before opening
  channels (skipped when `AZULEJO_MODEM_STATE=none`).
- `files`: optional auxiliary channel where the modem requests vendor files at
  boot (for Shannon, `/dev/oem_ipc1` UE capability files needed for 5G). When
  all blocks of a file are sent, `main.rs` sets `start.files_given` to `true`
  and writes `/run/azulejo-modem/files-given` so restarts know the modem already
  has them. Set to `None` if your modem does not use this mechanism.
- `Start`: provides `channels`, local wall clock `[yy, mm, dd, HH, MM, SS]`,
  a per-run `seed` (so stale replies from an earlier run are ignored), initial
  `radio` preference, and `files_given`.

### The `Modem` trait

| Method | Contract |
| --- | --- |
| `sims(&self) -> usize` | Number of logical SIM stacks (typically `1` or `2`). |
| `line(&self, sim: usize) -> &Line` | Current snapshot of SIM `sim`. `Service` reads this after every `tick()`. |
| `next(&mut self, channel: usize) -> Option<Vec<u8>>` | Next encoded outbound frame for `channel`. Apply your outbound allow-list here before returning bytes. |
| `take(&mut self, channel: usize, raw: &[u8])` | Decode one inbound frame; ignore malformed or unknown messages safely without panicking. |
| `tick(&mut self, now: Duration)` | Expire pending request timeouts, fire retry/backoff timers, advance state. |
| `want(&mut self, sim: usize, wanted: Wanted)` | Desired `{ radio, data, data_abroad }` for `sim`. Must be idempotent; never turn radio on early while resting or switching profiles. |
| `data_sim(&mut self, sim: usize)` | Called when `Service` selects or switches which SIM carries mobile data. |
| `ask(&mut self, sim: usize, ask: Ask)` | One-shot user/service action (`Dial`, `Pin`, `Answer`, `HangUp`, `Tone`, `Text`, `Stored`, `Resolved`, `Reset`). |
| `heard(&mut self) -> Vec<(usize, Heard)>` | Drain asynchronous events for `Service` (`Ring`, `Call`, `Dialed`, `AnswerFailed`, `Text`, `TextSent`, `Pin`, `Resolve`). |
| `log(&mut self) -> Vec<String>` | Drain sanitized diagnostic lines (never any owner/network secrets). |
| `describe(&self, raw: &[u8]) -> String` | One-line trace summary (message ID, error code, byte length — never payload bytes). |

### Populating `Line` (and what the shell reads)

`Service::status()` turns each `Line` into JSON in `/run/azulejo-modem/state.json`
and on the control socket:

| `Line` field | JSON key(s) | Notes |
| --- | --- | --- |
| `sim`, `pin_tries` | `sim.state`, `sim.pin_tries` | `Sim::Pin` enables the shell's PIN prompt; `Service` blocks the last try unless `last: true`. |
| `radio` | `radio` | `Some(true)` -> `"on"`, `Some(false)` -> `"off"`, `None` -> `"unknown"`. |
| `packet` / `voice` | `registration`, `network`, `tech`, `nsa` | `Line::place()` prefers `packet`, falling back to `voice` if packet is unregistered. `"nsa"` is `true` only when registered and `network == Network::G4With5`. |
| `signal` | `signal` | Normalized `0..=100` (forced to `0` in JSON when not registered). |
| `plmn`, `operator` | `plmn`, `operator_name`, `operator` | Strip NULs, trailing `#`, and control characters. |
| `access` | `data_available` | `true` once `apn::find(imsi)` succeeds (or equivalent APN config exists). |
| `connection` | `data` (`bool`) + `Net` config | `Connection { devices, address, address6, dns }`. `net.rs` tries `devices` in order, sets IPv4 `/32` and/or IPv6 `/64` (`nodad`), adds default route at metric `700`, verifies reachability with `ping`, and configures `resolvectl`. |
| `ims`, `calls`, `texts` | `ims`, `voice`, `ready`, `calls_by`, `sms` | Set `calls` to `CallWay::VoLte` / `VoNr` / `Circuit` / `Unknown` only when actually registered for calls. |

### Network generations (`Network` & `Place`)

Map RAT values conservatively — never guess:

- **2G:** `Network::G2` (`"GPRS"`, `"EDGE"`, `"GSM"`).
- **3G:** `Network::G3` (`"UMTS"`, `"HSDPA"`, `"HSUPA"`, `"HSPA"`, `"HSPA+"`).
- **4G:** `Network::G4` (`"LTE"`, `"LTE-CA"`).
- **5G NSA (EN-DC):** `Network::G4With5`, keeping `tech` as `"LTE"` / `"LTE-CA"`.
  In `Service::status()`, this emits `"network": "5G NSA"`, `"tech": "LTE"` (or
  `"LTE-CA"`), and `"nsa": true`. On NSA cells, the phone is registered on 4G;
  detect NSA from both the cell's EN-DC / NR-available indicator (so the 5G
  indicator stays steady in RRC idle) and active NR secondary carrier reports.
- **5G SA:** `Network::G5`, `tech: "NR"` (`"network": "5G SA"`, `"nsa": false`).

---

## 3. Transport extensions needed for other modem families

Today `src/main.rs` handles character devices (one `read()`/`write()` per
framed message) and `AF_UNIX` `SOCK_SEQPACKET` sockets (for simulators), plus
an `ioctl`-based online check. Other modem families will need small, clean
transport abstractions in `main.rs` while keeping `Modem` sans-I/O:

### Other Samsung Shannon devices (Pixel 6 / 7 / 7a / Fold / 8 / 9, Exynos)

- Same SIT protocol family; often reusable directly inside `src/shannon/`.
- Verify per-device: IPC device paths (`/dev/umts_ipc*`), boot status ioctl
  (`/dev/umts_boot0`), carrier profile database path (`src/shannon/profile.rs`),
  UE capability files path (`src/shannon/abilities.rs`), and any SIT message
  version differences (check payload lengths before indexing).

### Qualcomm modems (QMI over QRTR)

- **Boot/readiness:** handled by `qrtr-ns`, `rmtfs`, and `pd-mapper` (no
  `umts_boot0` ioctl; wait for QRTR service lookup notifications instead).
- **Transport:** `AF_QIPCRTR` socket in `main.rs`. Each QMI service (DMS, UIM,
  NAS, WDS, WMS, Voice, IMS) has a QRTR `(node, port)` endpoint; either map one
  channel per service or carry a small `(service_id, qmi_pdu)` framing between
  `main.rs` and the `qmi` driver so the driver remains pure bytes-in/bytes-out.
- **Data plane:** WDS `Start Network` + `Get Current Settings` yield IPv4/IPv6
  and DNS for `Connection`; netdevs are typically `rmnet_data0` / `rmnet_ipa0`
  (with QMAP/RMNET framing configured via netlink or kernel IPA driver).
- **5G NSA/SA:** NAS `Get Serving System` / `System Info` (ENDC available +
  DCNR restriction + NR5G status) and `Get RF Band Info`.

### USB / PCIe WWAN modules (MBIM, QMI, AT)

- **MBIM (`/dev/cdc-wdm*`, `/dev/wwan0mbim0`):** one `read()`/`write()` per
  MBIM control message (matches `main.rs`'s existing char-device model closely;
  add a simple `up` mode that just checks device existence). Use CIDs for
  `SUBSCRIBER_READY_STATUS`, `PIN`, `REGISTER_STATE`, `SIGNAL_STATE`,
  `CONNECT`, `IP_CONFIGURATION`, `SMS`, and `wwan0` as `Connection::devices`.
- **AT (`/dev/ttyUSB*`, `/dev/wwan0at0`):** stream-oriented TTY, so `main.rs`
  needs line framing (`\r\n`) or the driver can buffer incoming byte chunks
  until `\r\n` (remember `take()` already accepts `&[u8]`). Watch out for
  unsolicited result codes (`+CREG`, `+CGREG`, `+CEREG`, `+C5GREG`, `+CMT`,
  `RING`, `+CLCC`) interleaved with command responses.

---

## 4. Recommended bring-up order and lessons learned

Bring up features strictly in this order, verifying each step before moving on:

1. **Outbound allow-list first.** Gate every outgoing request in one function
   (like `shannon::sit::request()`) with a unit test asserting dangerous IDs
   are rejected.
2. **SIM status, PIN, and IMSI.**
   - Read current radio power state at startup before toggling power (a modem
     left on by an earlier daemon run may refuse "radio on" with an error).
   - Send `Ask::Pin` **once** and never cache or auto-retry it.
   - If the SIM is absent, locked, or slow, still turn the radio on after a
     short wait so emergency-capable radio state is never blocked indefinitely.
3. **Carrier config & APN.**
   - Look up APNs via `apn::find(imsi)`; carriers often have multiple APNs
     (e.g. phone vs. data-only SIM), so rotate through `access.internet` on
     failure with exponential backoff.
   - If the modem needs a carrier profile or capability files (like Shannon's
     `PROFILE` and `abilities`), wait for them before enabling 5G or cycling
     the radio.
   - **Late PIN lesson (Shannon):** if the radio was already on while waiting
     for a SIM PIN, turning radio off and immediately back on after loading the
     carrier profile left the modem unable to register. Resting the radio off
     for ~4 s (`RADIO_REST`) before turning it back on resolved registration.
     Ensure `want()` does not cut that rest short when data/roaming flags
     change.
4. **Registration & generations (2G -> 3G -> 4G -> 5G NSA -> 5G SA).**
   - Do not poll in a tight loop; react to network-change indications.
   - If enabling 5G mode (`NR_MODE`) is refused while the radio is off, while a
     carrier profile is applying, or before registration, retry once on state
     transition — and stop if still refused once registered (never loop).
5. **Data connection.**
   - Query existing active connections at startup (`DATA_LIST`) so daemon
     restarts adopt an already-open session seamlessly without dropping data.
   - Support IPv4-only, IPv6-only, and dual-stack (`Connection` accepts either
     or both).
   - Handle unsolicited disconnects cleanly and back off retries.
6. **SMS.**
   - Emit `Heard::Text { ticket, pdu }` and wait for `Ask::Stored(ticket)`
     before acknowledging to the network, so a disk failure never loses a
     message.
7. **IMS / Calls (VoLTE / VoNR / CS).**
   - Always keep `CallWay::Nothing` until voice/IMS registration is confirmed.
   - Check that no call is active before dialing, and handle call-end timeouts
     via `Ask::Reset`.
   - Emergency calls come **last**, and are never tested on a live network.

---

## 5. Safety and privacy rules (mandatory for every driver)

- **Allow-list all outbound commands.** Never send requests that write modem
  NV, touch calibration, change IMEI/identity, alter SIM/network locks, toggle
  SIM card power destructively, or reset factory settings.
- **Zero private data in logs or errors.** Never include IMEI, IMSI, ICCID,
  phone numbers, PINs, IP addresses, or SMS contents in `log()`, `describe()`,
  or `Debug` impls. Keep `Connection`, `Ask`, and `Heard` without `Debug`, and
  add a unit test asserting private strings never appear in `log`.
- **Never call emergency numbers in tests.** `Service` blocks emergency numbers
  today; test call flows against a simulator or private test network.
- **MIT licensing.** Studying GPL/AGPL projects (`ModemManager`, `libqmi`,
  `libmbim`, `oFono`, `libsamsung-ipc`) and 3GPP/IETF specs to learn protocol
  facts is fine, but **never copy code** from copyleft projects into this
  repository.
- **Honest status reporting.** Only mark a generation or feature as working on
  real hardware after running it on a real phone, and record the date.

---

## 6. Testing a new driver

### 1. Driver unit tests (`cargo test -p azulejo-modem`)

Every driver should ship deterministic unit tests covering:

- Packet/message encoding & decoding, including truncated and malformed inputs.
- Outbound allow-list rejecting forbidden commands and oversized payloads.
- Privacy check: `log` and `describe()` never contain IMSI, PIN, phone numbers,
  IP addresses, or message bodies.
- Startup -> SIM ready -> registration -> data -> IMS -> call -> SMS flow.
- Late SIM PIN, wrong PIN (`pin_tries`), and "PIN goes once" guarantee.
- Radio already on at startup (adopting existing data connection) and aeroplane
  mode (`Wanted { radio: false, .. }`).
- Roaming data block (`data_abroad: false`) and APN fallback on refusal.
- 2G, 3G, 4G, 5G NSA (both EN-DC offer and active NR carrier add/drop), and
  5G SA transitions, plus reset when off network.
- Timeouts and protocol refusals without infinite retry loops.
- Fuzzing every event/answer ID with junk payloads (must never panic).

### 2. End-to-end simulator test (`tests/service.rs`)

Before running on a real phone, write a simulator that binds a Unix
`SOCK_SEQPACKET` socket (like `base/tools/sit-sim`) and run `azulejo-modemd`
against it using the built-in test environment overrides:

| Environment variable | Purpose |
| --- | --- |
| `AZULEJO_MODEM_LINES` | Comma-separated simulator socket paths. An empty value runs the socket service with no modem channels. |
| `AZULEJO_MODEM_STATE=none` | Skips the kernel readiness `ioctl` |
| `AZULEJO_MODEM_RUN` | Temporary directory for `socket` and `state.json` |
| `AZULEJO_MODEM_SAVED` | Temporary path for saved preferences (`modem.json`) and `texts/` |
| `AZULEJO_MODEM_NET` | Fake `/sys/class/net` tree (`<netdev>/statistics`) |
| `AZULEJO_MODEM_TRACE=1` | Prints sanitized `describe()` lines for every inbound message |

### 3. Hardware verification

Once unit and simulator tests pass:

1. Cross-compile a static binary for the target phone (e.g.
   `cargo build --release --target aarch64-unknown-linux-musl -p azulejo-modem`
   with `RUSTFLAGS="-C linker=rust-lld -C linker-flavor=ld.lld"`).
2. Back up `/usr/bin/azulejo-modemd`, install the new binary, and restart
   `azulejo-modemd.service` (no flashing or reboot needed).
3. Verify sanitized `/run/azulejo-modem/state.json` and `journalctl -u azulejo-modemd`
   for SIM detection, registration, `"network"` / `"tech"` / `"nsa"`, active
   IPv4/IPv6 traffic over the data netdev, and clean shutdown/restart.
