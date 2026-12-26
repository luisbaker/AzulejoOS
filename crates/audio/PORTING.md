<!-- SPDX-License-Identifier: MIT -->
# Porting `azulejo-audio` to another device

`crates/audio` (`azulejo-audiod`) is hardware-agnostic by design: there are no
device names, ALSA card names, or amplifier assumptions compiled into the core
policy or IPC daemon. Adding audio support for a new phone requires adding a
declarative JSON profile under `device/<codename>/audio.json`.

---

## 1. Architecture

| File | Role | Device-specific? |
| --- | --- | --- |
| `src/profile.rs` | `AudioProfile` schema, validation, and generic fallback | No |
| `src/policy.rs` | Pure sans-I/O volume streams, ringer modes, call routing, volume keys, speaker protection guard | No |
| `src/service.rs` | `/run/azulejo-audio/state.json` atomic snapshots, Unix `socket` IPC, modem state watcher | No |
| `src/linux.rs` | `alsaucm` / `wpctl` execution, `/dev/input/event*` volume keys, firmware path checks | Linux only |
| `device/<codename>/audio.json` | Card name, UCM verbs, dBFS ceiling, smart-amp firmware paths, supported routes | Yes |

If `/usr/share/azulejo/device/audio.json` is absent, `azulejo-audiod` falls
back to a safe generic Linux ALSA/PipeWire profile (`device: "generic"`,
`card_name: "default"`, `requires_speaker_protection: false`).

---

## 2. Adding a new device profile

Create `device/<codename>/audio.json` with the following schema:

```json
{
  "device": "cheetah",
  "card_name": "aoc-snd-card",
  "ucm_media_verb": "HiFi",
  "ucm_call_verb": "Voice Call",
  "speaker_max_db": -3.0,
  "requires_speaker_protection": true,
  "firmware_paths": [
    "/lib/firmware/cirrus/cs35l41-dsp1-spk-prot-cheetah.wmfw",
    "/lib/firmware/cirrus/cs35l41-dsp1-spk-prot-cheetah-top.bin",
    "/lib/firmware/cirrus/cs35l41-dsp1-spk-prot-cheetah-bottom.bin"
  ],
  "routes": ["earpiece", "speaker", "headset", "bluetooth"]
}
```

### Field reference

| Field | Required | Meaning |
| --- | --- | --- |
| `device` | Yes | Device codename matching `device/<codename>/device.json`. |
| `card_name` | Yes | ALSA sound card name passed to `alsaucm -c <card_name>`. |
| `ucm_media_verb` | No (`"HiFi"`) | UCM2 verb used for media, ringtones, and alarms. |
| `ucm_call_verb` | No (`"Voice Call"`) | UCM2 verb activated automatically when a voice call becomes active. |
| `speaker_max_db` | No (`0.0`) | Maximum speaker drive ceiling in dBFS (must be `<= 0.0`). |
| `requires_speaker_protection` | No (`false`) | Set `true` for phones with smart speaker amplifiers that can be damaged if driven without thermal/excursion protection firmware. |
| `firmware_paths` | Required when `requires_speaker_protection` is `true` | On-device paths of vendor-extracted amplifier firmware/tunings verified before speakers are allowed to unmute. Never commit proprietary firmware blobs to this repository. |
| `routes` | No (all 4) | Supported output routes (`earpiece`, `speaker`, `headset`, `bluetooth`). |

---

## 3. Smart-amplifier safety rule

When `requires_speaker_protection` is `true`:

1. `azulejo-audiod` checks every path in `firmware_paths` on startup.
2. If any file is missing, `speaker_protection` is published as `"missing"`,
   speakers remain muted, and `set-route` requests for `"speaker"` are refused
   with an explicit error.
3. Earpiece, wired headset, and Bluetooth routes continue working normally.

---

## 4. Testing your profile without hardware

Validate your JSON profile and run the full unit + Unix socket integration test
suite on any Linux host:

```sh
cargo test -p azulejo-audio
```

To run `azulejo-audiod` against a custom profile and temporary runtime directory:

```sh
export AZULEJO_AUDIO_PROFILE="$PWD/device/<codename>/audio.json"
export AZULEJO_AUDIO_DIR="$(mktemp -d)"
export AZULEJO_MODEM_STATE_PATH="$AZULEJO_AUDIO_DIR/modem-state.json"
cargo run -p azulejo-audio --bin azulejo-audiod
```
