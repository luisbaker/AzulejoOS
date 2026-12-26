# Audio and voice calls

Current status and target design for speakers, earpiece, microphones, ringing, and voice call routing on AzulejoOS.

## Current status

Audio is **not yet included in the AzulejoOS system image**. Hardware support exists in `base/packages/omamobile-audio` for the Pixel 7 Pro (`cheetah`), and bringing it into AzulejoOS cleanly (then replacing its scripts with Rust) is one of the highest priorities for Stage 1.

## Staging speaker protection files

On Linux, `azulejo-vendor --speakers PATH_TO_SUPER OUT_DIR` reads a vendor
partition read-only and stages the CS35L41 firmware and both tunings under
`OUT_DIR/cirrus`. Use a private staging directory on the phone. The command
refuses an existing `cirrus` directory. It only accepts a complete set from
one partition matching a cheetah entry in the [verified list](../base/packages/omamobile-audio/verified-firmware).
The digest covers three newline-terminated SHA-256 hex strings in order
(firmware, top, bottom).

This is opt-in. Recovery and normal Wi-Fi extraction are unchanged. The
command does not read factory calibration, load drivers or enable sound.
Hardware testing and safe amplifier startup are still pending.

## Pixel 7 Pro hardware pipeline

1. **AoC (Audio on Chip):** the `gs201` audio DSP exposes ALSA PCMs through `aoc-snd-card` (speaker playback on EP6 → TDM 0, built-in microphones on EP1, and a direct AoC ↔ S5300 modem voice path for calls).
2. **Smart amplifiers (Cirrus CS35L41):** top and bottom speakers require thermal/excursion protection firmware and per-speaker calibration extracted from the phone's own vendor partitions (never redistributed in this repository).
   - `snd_soc_cs35l41_spi` is blacklisted until the speaker-protection service loads the firmware safely.
3. **Session audio server:** PipeWire + WirePlumber + ALSA UCM2 (`HiFi` verb for media/ringing, `Voice Call` verb for earpiece/calls), with a PipeWire loudness/limiter filter capping amplifier drive at -3 dBFS.

## What AzulejoOS needs for everyday use

| Capability | Requirements |
| --- | --- |
| **Media & ringing** | Safe speaker bring-up on boot, volume keys (hardware `KEY_VOLUMEUP` / `KEY_VOLUMEDOWN`), silent / vibrate mode, ringtone playback when `azulejo-modemd` reports `ringing-in` |
| **Voice calls (VoLTE / VoNR)** | Switch UCM profile to `Voice Call` when a call becomes active; connect AoC voice path to S5300 modem; implement `audio` action in `azulejo-modemd` (earpiece, speakerphone, mute, wired/Bluetooth headset) |
| **Proximity sensor** | Blank the display and inhibit touch automatically while the phone is held to the ear during a call, without suspending the phone |
| **Audio focus & streams** | Separate volumes for ring, media, call, and alarms; pause/duck media when a call arrives; never mute alarms in silent mode |
| **Bluetooth audio** | PipeWire/BlueZ A2DP for headphones/speakers and HFP/mSBC for hands-free calls |

## Path to making audio ours

1. Extract the device's own speaker protection blobs in `azulejo-firmware` alongside Wi-Fi/Bluetooth blobs (never leaving the phone).
2. Enable PipeWire, WirePlumber, UCM2, and safe amplifier bring-up in the AzulejoOS image and verify speaker, mic, and volume keys on a real Pixel 7 Pro.
3. Wire call audio setup/teardown and mute/speakerphone switching between `azulejo-modemd` and the audio service.
4. Rewrite amplifier setup and audio policy helpers in Rust (`crates/audio`), then remove `base/packages/omamobile-audio`.
