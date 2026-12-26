# Modems and the mobile network

What we know, where it comes from, and how to add another modem. The eSIM has [its own page](ESIM.md). Our service is [`crates/modem`](../crates/modem), in Rust.

## How a phone gets on a network

1. **The modem starts.** On the Pixel 7 Pro its firmware is loaded from the phone's own partitions.
2. **The SIM is read:** is it there, does it want a PIN, which network is it from (the first digits of the IMSI).
3. **The access point is set:** what the modem registers with, from [our list](../crates/modem/apn/apn.tsv).
4. **The carrier's profile** is given to the modem (below). Without it, ours saw every network and joined none.
5. **The radio goes on,** once, and stays on.
6. **The modem looks for a network** and registers: for calls (CS), for data (PS), or both. A data-only SIM only has the second.
7. **Data:** the modem opens a connection and gives an address, which goes on a network interface.
8. **IMS:** calls and SMS over 4G and 5G are SIP messages through a connection of their own. Emergency calls normally go this way too.

## Generations

| Network | Data | Calls and SMS | Our service today |
| --- | --- | --- | --- |
| 2G (GSM, GPRS, EDGE) | Very slow | By the network itself (CS) | Recognised; no calls or SMS there |
| 3G (UMTS, HSPA) | Slow | By the network itself (CS) | Recognised; no calls or SMS there |
| 4G (LTE) | Fast | **VoLTE**, through IMS. Without it, the phone drops to 2G or 3G for the call (CSFB) | **Works:** network and internet, seen on Bouygues Telecom (tray) on 2026-12-26; an eSIM registered too. Calls and texts are written, not proven |
| 5G NSA | 5G speed added to a 4G connection (EN-DC). The phone is registered on **4G** | VoLTE, as on 4G | Allowed; data passes, a 5G carrier not yet seen in use |
| 5G SA | 5G alone, with a 5G core | **VoNR**, or a drop to 4G for the call (EPS fallback) | Allowed; not yet seen on a phone |

- **NSA isn't a network of its own.** The modem still says "LTE", and tells of the 5G part separately. The phone shows "5G" from that.
- **SA is another way to register** ([TS 24.501](https://www.3gpp.org/dynareport/24501.htm)) and needs a SIM and a plan that allow it.
- **2G and 3G are being switched off** in many countries. A phone without VoLTE then has no calls at all, so VoLTE comes before CS calls here.
- **5G needs the modem's own files.** At each start, and when a SIM is ready, the modem asks on `/dev/oem_ipc1` for the files that say which bands it can join together. Without an answer it joined NSA but nothing came back. Our service now gives it those files, taken from the phone's own partition, and only then asks for 5G. On 26 December 2026, with `0748` = 3 on a cell that offers NSA, 8 of 8 pings and a web page came back; before, 0 of 6. The modem reported no 5G carrier in use during that test, so 5G speed is still to be proven.
- **A PIN typed late** leaves the radio on a cell without joining it. The service turns the radio off, waits 4 seconds, and turns it on again.
- **Emergency calls** differ on each: CS on 2G and 3G, IMS on 4G and 5G, or a drop to an older network. All of them have to work before we say that 112 does.

On this modem, `070a` sets which generations are allowed (`16` allows NR, LTE, WCDMA and GSM), `0748` the 5G mode (0 is off, 1 is NSA, 3 is both), `073d` EN-DC (for NSA) and `0754` SA (`{"sa_mode":1}`). `0742` lists the carriers in use: the only place where the 5G of NSA shows. When serving `/vendor/firmware/uecapconfig/*.binarypb` on `/dev/oem_ipc1`, our service replaces carrier-restricted band-combo tables in memory with `WILDCARD.binarypb` (keeping the requested carrier's header ID) so all hardware-supported CA and EN-DC combinations are available on every carrier.

## The carrier's profile

The phone's own modem files have a database of carriers and a set of profiles for the modem: timers, bands, which services it may use. Our service reads the database ([`profile.rs`](../crates/modem/src/shannon/profile.rs)), finds the SIM's carrier by the start of its number, or else the profile for everybody, and sends its number with `4600`. Many carrier profiles disable 5G SA via two hashed NV items per slot (`0x01` instead of `0x11`); when a writable overlay folder is shared with the modem's file server, our service stages the chosen manifest with two small SA-enable confseqs appended (setting both slots to `0x11`) so every carrier keeps its own profile settings while unlocking 5G SA. The modem uses it and says so with `4601`, about 3-12 seconds later. Nothing is written to the phone's partitions: it's gone at the next start, and sent again. A SIM that is on a network already isn't sent one.

## Access points and addresses

A network may have several access points: one for phones and another for data-only SIMs. Each is tried in turn. Some networks only give IPv6 addresses. Names of sites then work, as the network translates; an IPv4 address written by hand doesn't yet (it needs 464XLAT).

## Kinds of modem

| Kind | Phones | How to talk to it | Open source to learn from |
| --- | --- | --- | --- |
| Samsung Shannon | Pixel 6 and later, Samsung Exynos | SIT messages on `/dev/umts_ipc*` (Pixel); older ones: Samsung IPC | Our own notes below, libsamsung-ipc |
| Qualcomm | Most other phones | QMI, over QRTR | libqmi, qrtr, rmtfs |
| USB and PCIe modules | PinePhone, laptops | MBIM, QMI or AT commands | libmbim, ModemManager, oFono |
| MediaTek | Many cheaper phones | Its own protocol | Nothing complete that we know of |

Only the first one is being written. The others are here so that the common part never assumes a Shannon.

## Open source projects

Reading is always fine; **copying code is not**. Our code is MIT, so GPL and AGPL code can't go into it. Those programs can still be used as separate programs, with their licence.

| Project | What it teaches | Licence |
| --- | --- | --- |
| [ModemManager](https://gitlab.freedesktop.org/mobile-broadband/ModemManager) | One service for many modems: how a common part and drivers are split | GPL-2.0 |
| [libqmi](https://gitlab.freedesktop.org/mobile-broadband/libqmi) | Qualcomm's messages, described as data files | LGPL / GPL |
| [libmbim](https://gitlab.freedesktop.org/mobile-broadband/libmbim) | MBIM's messages | LGPL / GPL |
| [oFono](https://git.kernel.org/pub/scm/network/ofono/ofono.git) | A complete phone service: calls, SMS, SIM, supplementary services | GPL-2.0 |
| [libsamsung-ipc](https://git.replicant.us/replicant/external_libsamsung-ipc) | Older Samsung modems ([notes](https://redmine.replicant.us/projects/replicant/wiki/Samsung-IPC)) | GPL |
| [qrtr](https://github.com/linux-msm/qrtr), [rmtfs](https://github.com/linux-msm/rmtfs) | What a Qualcomm modem needs from the phone to start | BSD-3-Clause |
| [The S5300's kernel driver](https://android.googlesource.com/kernel/google-modules/radio/samsung/s5300) | How our modem starts, its channels and its states | GPL-2.0 |
| [The radio interface](https://android.googlesource.com/platform/hardware/interfaces/+/refs/heads/main/radio/aidl) | Names and meanings that Shannon's messages follow closely | Apache-2.0 |
| [lpac](https://github.com/estkme-group/lpac) | eSIM: list, download and switch profiles | AGPL-3.0 |
| [pySim](https://gitea.osmocom.org/sim-card/pysim) | Every file on a SIM and how to read it | GPL-2.0 |
| [libosmocore](https://github.com/osmocom/libosmocore) | SMS alphabets, 2G and 3G messages | GPL-2.0 |
| [baresip](https://github.com/baresip/baresip), [re](https://github.com/baresip/re) | SIP and voice, for IMS | BSD-3-Clause |
| [Open5GS](https://github.com/open5gs/open5gs), [srsRAN 4G](https://github.com/srsran/srsRAN_4G) | A whole 4G network of one's own, to test calls and SMS without a carrier. Needs radio hardware and a shielded setup or a licence to transmit | AGPL-3.0 |
| [FirmWire](https://github.com/FirmWire/FirmWire), [ShannonBaseband](https://github.com/grant-h/ShannonBaseband) | How Shannon firmware works inside | BSD-3-Clause, MIT |
| [QCSuper](https://github.com/P1sec/QCSuper) | Capturing radio messages on Qualcomm phones | GPL-3.0 |

In the Linux kernel: [the WWAN drivers](https://docs.kernel.org/networking/device_drivers/wwan/index.html).

## Standards

All free to read at 3GPP and the IETF.

| Document | About |
| --- | --- |
| [TS 23.122](https://www.3gpp.org/dynareport/23122.htm) | How a phone chooses a network, abroad too, and which ones it stops trying |
| [TS 24.008](https://www.3gpp.org/dynareport/24008.htm), [24.301](https://www.3gpp.org/dynareport/24301.htm), [24.501](https://www.3gpp.org/dynareport/24501.htm) | Registering on 2G/3G, 4G and 5G, and **what each reject cause means** |
| [TS 31.102](https://www.3gpp.org/dynareport/31102.htm) | The files on a SIM |
| [TS 23.040](https://www.3gpp.org/dynareport/23040.htm), [23.038](https://www.3gpp.org/dynareport/23038.htm) | SMS and its alphabets |
| [TS 27.007](https://www.3gpp.org/dynareport/27007.htm) | AT commands |
| [TS 24.229](https://www.3gpp.org/dynareport/24229.htm), [RFC 3261](https://www.rfc-editor.org/rfc/rfc3261), [RFC 3310](https://www.rfc-editor.org/rfc/rfc3310) | IMS: SIP, and signing in with the SIM |
| GSMA IR.92 and SGP.22 | Voice over 4G; eSIM profiles |

## The Pixel 7 Pro's modem

The detailed notes, message by message, are in [`base/device/cheetah`](../base/device/cheetah): [SIT messages](../base/device/cheetah/MODEM-SIT-RESEARCH.md), [networks' settings](../base/device/cheetah/MODEM-PROVIDER-PROFILES.md), [IMS](../base/device/cheetah/IMS-SHANNON.md).

Seen on a real phone on 25 December 2026, with our service:

- There are two channels: `umts_ipc0` is the SIM tray, `umts_ipc1` the eSIM. Each has its own radio switch.
- Reading a channel with nothing waiting gives 0 bytes, not an error. It doesn't mean that the modem is gone.
- `0800` (radio on) is refused with error 2 when the radio is already on. Ask `0801` first.
- `093f` takes **0 for one SIM and 1 for two**. The number of SIMs itself is refused with error 2; the older notes have this wrong.
- `0740` takes the number of the SIM that has mobile data. `0625` takes two bytes; the first is mobile data and the second is most likely data abroad.
- `0956` reads 2 (data first) from the start, so it isn't what keeps a data-only SIM off 4G.

**Open:** a data-only eSIM is read and accepted, and none of the networks is on its forbidden list, but the modem reports "denied" without trying to register.

## Rules

- **Never call an emergency number to test.** It takes a line from somebody who needs it. Use the simulator ([`sit-sim`](../base/tools/sit-sim)), a test network, or an arrangement with the carrier.
- Never write to the modem's own partitions, and never send a request that changes the phone's identity, its calibration or a SIM lock. The service has a list of what it may send; everything else is refused.
- Never log or share IMEI, IMSI, ICCID, phone numbers or messages.
- What comes from reading the phone's own programs is written down as facts (numbers, sizes, order). Their code never goes into this repository.

## Adding a modem

1. Find out which kind it is and how the kernel shows it (`/dev`, `/sys`, QRTR).
2. Write down its start and its messages here, and say what was seen and what is a guess.
3. Write a driver for it in `crates/modem`. The common part stays as it is.
4. Make a simulator for it before touching a real phone.
5. Test in this order: SIM, network, data, SMS, calls. Emergency calls last, and never on a live network without an arrangement.
