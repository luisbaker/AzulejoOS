# Road map

The goal: everything people expect from a phone, with this interface.

*Updated on 25 December 2026.* The states are about **AzulejoOS's own image**, not about what its base can do:

**phone**: seen working on a real Pixel 7 Pro. **written**: made and tested on a computer, not yet proven on the phone. **to do**. **no**: outside our control.

## Order of work

1. **A SIM on a network** with our own modem service: data, then texts and calls. The biggest risk.
2. **The new look on the phone**, with Wi-Fi, sound and everything in Settings proven there.
3. **Our own kernel** starting the phone: [what is still not ours](OURS.md).
4. **One image that needs nothing else**: setup on the phone and updates without a computer.
5. **A second phone**, the Pixel 7, which shows what is still tied to the first: [PORTING.md](PORTING.md).
6. **Everyday apps**: clock with alarms, calculator, calendar, music, email.
7. **Security**: encryption, permissions per app, backups.
8. **APK apps** through Waydroid, and **a store**.

## Stage 1: a phone you can carry

Without these it isn't a phone.

| Feature | State | Notes |
| --- | --- | --- |
| Start screen and touch | phone | |
| SIM on a network | phone | 4G, a physical SIM and an eSIM |
| Mobile data | phone | 4G. An IPv4 address written by hand doesn't open on networks with only IPv6 |
| Texts | written | Our modem service; the app still has to be linked to it |
| Calls over 4G | written | No sound yet, and the Phone app isn't linked |
| Calls on 2G and 3G | to do | |
| **Emergency calls** | to do | **Don't work.** They come before any daily use |
| Speakers, microphone, earpiece, ringing | to do | |
| Volume keys, vibration, silent mode | to do | |
| Wi-Fi | written | Works in the recovery; still to be proven in the system |
| SIM PIN | written | In the service; no screen for it yet |
| Lock with PIN | written | |
| Clock with alarms, timer, stopwatch | to do | An alarm must wake the phone |
| A battery that lasts the day | to do | Sleep, and waking up for calls |
| Encrypted storage | to do | |
| Setup on the first start | to do | Language, Wi-Fi, name, PIN |

## Stage 2: what everyone uses each day

| Feature | State | Notes |
| --- | --- | --- |
| Status bar, quick settings, notifications, Settings | written | |
| Keyboard | phone | Squeekboard; ours should suggest and correct words, and have emoji |
| Copy and paste, selecting text | to do | |
| Switching between open apps, by holding Back | to do | |
| Camera and photos | to do | |
| Browser | to do | |
| Contacts: edit, import, sync | to do | |
| Pictures and groups in Messages | to do | |
| Calendar, calculator, email, files, music and video | to do | |
| Weather | to do | With a live tile |
| Bluetooth: headphones, car, watch | to do | |
| Rotation, brightness by itself | to do | |
| Taking a picture of the screen | to do | |
| eSIM management | to do | [ESIM.md](ESIM.md) |
| Updates on the phone | to do | |
| App store, permissions for each app | to do | Signed packages first |

## Stage 3: what made Windows Phone special

| Feature | State | Notes |
| --- | --- | --- |
| Tiles in three sizes: move, resize, pin, remove | written | |
| Live tiles that turn and show news | written | Clock and our own apps so far |
| Accent colours, light and dark, app list with letters | written | |
| **People**: contacts with their calls, texts and photo in one place, as a tile | to do | |
| Panoramas and pivots in every app | written | Pivots only |
| Picture behind the tiles, tile folders | to do | |
| Picture on the lock, and one app's news there | to do | |
| Quiet hours, with the people who may still get through | to do | |
| Word-flow typing, by sliding over the keys | to do | |
| Clock while the screen is off | to do | |
| Kid's corner, driving mode | to do | |
| Battery, data and storage savers | to do | Showing what each app uses |
| Phone search | to do | Apps and settings can be searched already |
| The phone as a computer, on a monitor | to do | |
| A voice assistant | to do | Only if it works on the phone itself |

## Stage 4: the rest of a modern phone

| Feature | State | Notes |
| --- | --- | --- |
| 5G, VoNR, Wi-Fi calling | to do | The modem joins 5G, but nothing comes back yet. [MODEM.md](MODEM.md) |
| Fingerprint | to do | |
| Position and maps, with directions | to do | |
| Hotspot, VPN, NFC tags | to do | |
| Backup, find my phone, several users | to do | |
| Screen reader | to do | Text size and high contrast are written |
| Conference calls, call waiting, voicemail | to do | |
| USB accessories, casting to a TV | to do | |
| APK apps | to do | Through Waydroid |
| Verified start | to do | |
| Contactless payments | no | Need certification by banks and wallet makers |
| Google Play, and apps that ask Google whether the phone is unchanged | no | Many banking apps refuse an unlocked bootloader |

What the base can already do with this phone's hardware, such as sound and cameras, is a starting point for each of these: see [OURS.md](OURS.md).
