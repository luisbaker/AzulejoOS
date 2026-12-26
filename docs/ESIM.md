# eSIM

How it works, what this phone can do, and how AzulejoOS manages it. The network side is in [MODEM.md](MODEM.md).

## What it is

An eSIM is a SIM chip that stays in the phone (the **eUICC**). Instead of one fixed SIM it holds several **profiles**, each a whole SIM of some carrier. To the modem, the profile that is on looks like any other SIM.

| Word | Meaning |
| --- | --- |
| EID | The chip's own number, 32 digits. Private, like the IMEI |
| ICCID | A profile's number. Private too |
| Profile | A carrier's SIM on the chip: on or off |
| ISD-R | The part of the chip that manages profiles |
| LPA | The program on the phone that talks to the chip and to the carrier's server |
| SM-DP+ | The carrier's server that gives out profiles |
| SM-DS | A server that can tell the phone that a profile is waiting for it |
| Activation code | What the QR code says: `LPA:1$server$code`, sometimes with a confirmation code asked for as well |

## What happens

**Adding one**

1. The owner scans the QR code or types the code. The phone needs internet: Wi-Fi, or another SIM.
2. The phone connects to the server. The chip and the server check each other's certificates, so the phone in between can't read or change the profile.
3. The server says which carrier and plan it is. **The owner accepts before anything is installed.**
4. The profile comes in encrypted blocks, which only this chip can open.
5. The profile is installed and still **off**. It's turned on, and the modem reads the SIM again.
6. The phone sends the chip's **notice** to the server: installed.

**Turning on, off and changing.** With one available eUICC port, enabling a second profile replaces the first active profile on that port. The physical tray and the eSIM have separate modem channels on the reference device. Two active eSIM profiles require support in the eUICC, modem integration and service. See the [slot, subscription and line model](../DOCUMENTATION/AOSP_ARCHITECTURE_COMPARISON.md#5-modem-sim-subscriptions-and-esim).

**Deleting can't be undone.** Most QR codes work once, so the carrier has to give a new one. Deleting a profile doesn't end the contract.

**Notices** (installed, on, off, deleted) are kept on the chip until the server has them. If one is never sent, the carrier may think that the profile is still in use and refuse to give it again.

## On the Pixel 7 Pro

Seen on real phones, by the base's authors (7 December 2026) and by us (25 December 2026):

- The chip follows SGP.22 version 2.3.1 and has about 850 KB free when empty.
- It is on the modem's second channel, `/dev/umts_ipc1`. The tray is on the first.
- `lpac` can read the chip, and has downloaded, turned on, turned off and deleted a test profile, notices included.
- Turning a profile on needs the **refresh** option. Without it the modem doesn't see the change. With it the SIM is ready within 5 seconds, without a restart.
- The modem sometimes stops halfway through a download. A harmless question (`0200`) after 3 seconds of silence makes it go on.
- A data-only test profile reached the ready state but was denied registration. The [modem report](MODEM.md) also records a successful eSIM registration. Simultaneous lines and switching still need an end-to-end hardware check.

The chip is reached with three requests: `020d` opens a channel to the ISD-R, `020f` sends a command, `020e` closes it. Details are in the [message notes](../base/device/cheetah/MODEM-SIT-RESEARCH.md) and [the phone's notes](../base/device/cheetah/NOTES.md).

## Who does what

| Part | Now | Later |
| --- | --- | --- |
| Talking to the server and the chip (LPA) | `lpac`, a separate program (AGPL-3.0) | Perhaps our own, in Rust |
| Carrying commands to the chip | Nothing now | `azulejo-modemd` |
| Settings > Network & wireless > Mobile & SIM | Controls for each modem line, the preferred data line, a shared preference for calls and texts, and data roaming | Profile listing, provisioning and switching through the service |

Only one program may use a channel of the modem at a time, so the modem service has to carry the commands itself. It keeps other requests waiting during a download.

## The screen

What Mobile & SIM has to offer:

- **List:** each profile by name and carrier, which one is on, and the physical SIM next to them.
- **Add:** scan with the camera (once it works), or type the code. Then the carrier's name, and accept or cancel.
- **On and off**, saying which SIM loses its connection.
- **Name** of one's own, "Work" or "Travel".
- **Which SIM** is for data, for calls and for messages, and whether data may be used abroad.
- **Delete**, with a clear warning that it can't be undone and may need a new code. It asks for the phone's PIN.
- **EID**, hidden until touched, because some carriers ask for it.

Errors in plain words: the code was already used, no internet, wrong confirmation code, no room, the server refused. A failed download says whether anything was installed.

## Rules

- A profile is never deleted, turned off or changed without the owner asking for it on the screen. Installing the system or going back to factory settings asks separately whether to keep the profiles; keeping them is the default.
- The EID, ICCIDs and activation codes are never logged or shared.
- Server certificates are always checked, against the GSMA's own authority.
- Tests use the simulator or a free test profile, never the owner's paid one.

## Reading and tools

| What | About | Licence |
| --- | --- | --- |
| GSMA SGP.21 and SGP.22 | The rules and the protocol for phones | Free to read |
| [eUICC manual](https://euicc-manual.osmocom.org/) | Real chips, servers and their certificates | See the site |
| [lpac](https://github.com/estkme-group/lpac) | A complete LPA in C | AGPL-3.0 |
| [pySim](https://gitea.osmocom.org/sim-card/pysim) | Looking into a chip and its profiles | GPL-2.0 |
| [osmo-smdpp](https://github.com/osmocom/pysim/blob/master/docs/osmo-smdpp.rst) | A server of one's own for tests. It has test certificates, so only test chips accept it, not a phone's | GPL-2.0 |
