# Road map

The goal: everything people expect from a phone, with this interface.

*Updated on 26 December 2026.* The states are about **AzulejoOS's own image**, not about what its base can do:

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

This list has two halves. Stages 1 to 4 are what a person sees. The rest is what an operating system needs underneath, and what makes it possible for others to write apps:

[Services](#underneath-the-services-every-app-stands-on) · [SDK](#for-developers-the-sdk) · [Security](#security-and-privacy) · [Upkeep](#keeping-it-alive) · [Law](#what-a-phone-must-have-by-law-or-by-contract)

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
| Volume keys, vibration, silent mode | written | The keys, the volume panel, silent mode and Settings, through the audio service. There is no sound to hear them with yet, and no vibration |
| Wi-Fi | written | Works in the recovery; still to be proven in the system |
| SIM PIN | written | In the service; no screen for it yet |
| Lock with PIN | written | |
| Clock with alarms, timer, stopwatch | written | They ring with the app closed, also over the lock. No sound yet, and waking a sleeping phone isn't proven |
| A battery that lasts the day | written | Screen off, sleep and slowing down when hot; not measured on the phone |
| Encrypted storage | to do | |
| Setup on the first start | to do | Language, Wi-Fi, name, PIN |

## Stage 2: what everyone uses each day

See the [built-in app plan](APPS.md) for priorities, shared dependencies and acceptance tests.

| Feature | State | Notes |
| --- | --- | --- |
| Status bar, quick settings, notifications, Settings | written | |
| Keyboard | phone | Squeekboard; ours should suggest and correct words, and have emoji |
| Copy and paste, selecting text | to do | |
| Switching between open apps, by holding Back | written | |
| Camera and photos | written | The app is there; the phone's cameras don't work yet |
| Browser | written | Whole pages, with scripts, drawn by the system's web engine; tried on the phone with a real site. Zoom with two fingers, sending files and a page's questions are missing. [How it works](../apps/browser/ENGINE.md) |
| Contacts | started | Search, add, edit and delete local vCards with undo. Other address books are read-only. Import and sync are still to do. |
| Pictures and groups in Messages | to do | |
| Calendar, calculator, files, music, tasks, voice recorder | written | |
| Email, video | to do | |
| Weather | written | With a live tile |
| Bluetooth: headphones, car, watch | written | On and off, search, pair, connect, forget and battery, in Settings and on the panel. No phone's Bluetooth tried; no pairing with a code |
| Rotation, brightness by itself | to do | The sensor service is written; the phone's sensors aren't on yet |
| Taking a picture of the screen | to do | |
| Two SIMs at once | written | Turn each off, choose one for the internet and one for calls and texts |
| eSIM profiles | to do | [ESIM.md](ESIM.md) |
| Updates on the phone | written | The checks and going back; downloading and installing are missing |
| App store | to do | Permissions and signed packages are written |

## Stage 3: the AzulejoOS shell and app experience

| Feature | State | Notes |
| --- | --- | --- |
| Tiles in three sizes: move, resize, pin, remove | written | |
| Live tiles that turn and show news | written | Clock and our own apps so far |
| Accent colours, light and dark, app list with letters | written | |
| **People**: contacts with their calls, texts and photo in one place, as a tile | to do | |
| Panoramas and pivots in every app | written | Pivots only |
| Picture behind the tiles, tile folders | written | |
| Picture on the lock, and one app's news there | to do | |
| Quiet hours, with the people who may still get through | to do | |
| Word-flow typing, by sliding over the keys | to do | |
| Clock while the screen is off | written | |
| Kid's corner, driving mode | to do | |
| Battery, data and storage savers | to do | Showing what each app uses |
| Phone search | to do | Apps and settings can be searched already |
| The phone as a computer, on a monitor | to do | |
| A voice assistant | to do | Only if it works on the phone itself |

## Stage 4: the rest of a modern phone

| Feature | State | Notes |
| --- | --- | --- |
| 5G, VoNR, Wi-Fi calling | written | Internet on 5G NSA seen on a phone, also where the operator gives only IPv6. 5G SA and calls on it are still to be seen. [MODEM.md](MODEM.md) |
| Fingerprint | to do | |
| Position and maps, with directions | written | The satellite chip runs on the phone and Maps shows where it is |
| Hotspot, VPN, NFC tags | to do | |
| Backup, find my phone, several users | to do | |
| Screen reader | to do | Text size and high contrast are written |
| Conference calls, call waiting, voicemail | to do | |
| USB accessories, casting to a TV | to do | |
| APK apps | to do | Through Waydroid |
| XAP and APPX apps | inspection only | [Read manifests](SDK.md#legacy-app-packages), then test an isolated single-page XAP |
| Verified start | to do | |
| Contactless payments | no | Need certification by banks and wallet makers |
| Google Play, and apps that ask Google whether the phone is unchanged | no | Many banking apps refuse an unlocked bootloader |

## Underneath: the services every app stands on

What nobody sees, and most of what separates an operating system from a set of apps. Our own apps must use exactly these, with no private way in.

| Service | State | What it must do |
| --- | --- | --- |
| **One system service**, in Rust | written | For installed apps: knows which app is asking, and refuses what it may not have. Contacts, calendar, notifications and tiles; calls, texts, position and alarms are missing. Built-in apps still go around it |
| **Permissions** | written | For installed apps: asks the first time, remembers, and takes it back in Settings. What each app used and when is missing |
| **App life** | to do | Starting, pausing in the background, saving what was open, closing when memory runs out |
| Work in the background | to do | Set times, "when there is Wi-Fi", "when charging", with a limit for each app |
| Alarms and wake-ups | written | Clock, timers and Calendar's reminders use it, and apps through the SDK; waking the phone isn't proven |
| Notifications | written | One place for the panel, the lock, the tiles, texts, missed calls and the SDK; kept after a restart. Buttons and replies in them are missing |
| Push messages | to do | One connection for all apps instead of one each; an open protocol, such as UnifiedPush |
| Accounts and passwords | to do | One place to sign in, a safe store for secrets, filling in passwords, passkeys |
| Contacts, calendar, messages and call history | to do | One shared, private store for each, with import and sync (CardDAV, CalDAV) |
| Files and photos | to do | A picker, so that an app gets the one file chosen and not all of them |
| Sharing between apps | to do | "Share with…", opening links and files with the right app, default apps |
| Sound | written | Tunes, music and alarms go to the loudspeakers, which only play with their protection running. Calls and the microphone have no sound yet |
| Our keyboard and bars | written | In the session, with squeekboard when our keyboard cannot run. Typed with and seen in the image test, not on a phone |
| Camera and microphone | to do | Shared fairly, with a light in the status bar while in use |
| Position | written | Satellites, through the SDK (`azulejo::position`), for built-in apps. Wi-Fi and cells, exact or rough, and installed apps are missing |
| Sensors and vibration | written | The service; the phone's sensors aren't on yet |
| Network | to do | For each app: Wi-Fi only, data used, no internet at all |
| Settings store | written | One format that is carried over from one version to the next |
| Search | to do | Apps can add their own results |
| Printing, casting, Bluetooth devices | to do | |
| Languages and formats | written | English and Portuguese; dates, numbers, plurals, right-to-left writing, all keyboards |

## For developers: the SDK

[SDK.md](SDK.md) says what works today.

| Part | State | Notes |
| --- | --- | --- |
| Components, theme, live tiles, languages | written | Lists that load as you scroll, forms, dates, charts, video and maps are missing |
| Calls and texts | written | Still speaks to the old service; must go through ours, with permission |
| **An interface for each service above** | to do | Contacts, calendar, photos, files, camera, position, sensors, sound, alarms, background work, sharing, accounts |
| **A sandbox for each app** | written | For installed apps, tried in the image on a computer: [SECURITY.md](SECURITY.md). Built-in apps still can do everything you can |
| What an app asks for, written in `azulejo.json` | written | Checked by `azulejo check`, shown by `azulejo install` |
| Versions of the SDK | to do | What is promised to stay the same, and how something old is retired |
| **Signed packages** | written | A key for each developer; an update must have the same one. Replacing a lost key is missing |
| `azulejo` command | written | `new`, `run`, `check`, `key`, `package`, `install`; running on a phone by cable and live preview are missing |
| Simulator of the whole phone | to do | Start screen, calls, texts, no network, low battery, permissions |
| Finding faults | to do | Logs of one app, speed, memory, battery used, crash reports |
| Tests for apps | written | Pictures compared; pretend services are missing |
| Reference for every function, guides and examples | to do | Written from the code itself |
| Other languages than Rust | to do | A stable interface that others can be built on |
| **Store** | to do | Sending an app, checking it, updates, reports, a list anyone can host |

## Security and privacy

| Feature | State | Notes |
| --- | --- | --- |
| **Encrypted storage**, unlocked by the PIN | to do | With the key held in the phone's security chip. Until then, who finds the phone reads it all |
| Waiting longer after each wrong PIN | written | Forgotten at a restart; must be held by the security chip |
| Verified start with our own keys | to do | Where the phone lets the owner add them |
| System that can't be written to | to do | Changes only through a signed update |
| Services with only the rights they need | to do | Many still run with all of them |
| Security updates, with a date | to do | Kernel, modem, libraries; and a list of what is known and not yet fixed |
| No reading of the phone's data by cable while locked | to do | The test images leave a way in for development. **It must not be in a normal release** |
| Changing Wi-Fi address, private DNS | to do | |
| Hiding what is written in notifications on the lock | to do | |
| Apps behind a PIN or finger, hidden photos | to do | |
| Erasing the phone, from the phone or from afar | to do | |
| A review by someone from outside | to do | Before anybody is told to rely on it |

## Keeping it alive

| Part | State | Notes |
| --- | --- | --- |
| **Updates over the air** | written | Checks and going back only. Signatures and downloads are missing |
| Carrying data from one version to the next | to do | With a test for each version |
| Recovery | phone | Installs, repairs and shows the logs. A reset that keeps your files is missing |
| Starting safely after repeated crashes | to do | |
| Crash reports | to do | Only if the owner agrees, with nothing personal |
| Battery: health, limit at 80 %, what used it | to do | |
| Heat | to do | Slowing down, and saying so, before it is too hot |
| Low memory and full storage | to do | |
| Time, time zone, summer time | written | From the internet; from the mobile network is missing |
| Starting in seconds, 60 to 120 pictures a second | to do | Measured on every build |
| Tests on a real phone for each change | to do | Today: on GitHub, without a phone |
| Diagnosis: screen, touch, sound, sensors, radio | to do | A hidden page to test a phone |
| Moving from another phone | to do | Contacts, texts, photos |

## What a phone must have by law or by contract

Not code, but nobody can sell or recommend a phone without it.

| Matter | State | Notes |
| --- | --- | --- |
| **Emergency calls**, also with no SIM and with the phone locked | to do | Tested in a laboratory or with the network's agreement, never by calling the real number |
| Position sent to the emergency services | to do | Required in the European Union |
| Public warnings on the screen (EU-Alert) | to do | |
| Accessibility | to do | Screen reader, live text in calls, captions, hearing aids |
| SAR and radio rules | no | The phone's own approval covers the radio as sold; we never change its calibration |
| Licences of everything in the image | to do | A page in Settings, and the source of each part |
| Privacy policy | to do | Everything that leaves the phone, and why |

## Order for all of this

1. The built-in apps through the permission service too, Phone and Messages first.
2. The sandbox tried on the phone, and for the built-in apps, the browser first.
3. Alarms, app life and sound, which the clock, calls and music need.
4. Contacts, calendar, photos and files, each with its store and its SDK interface.
5. Encrypted storage and updates over the air, **before the first release for daily use**.
6. Push, accounts, simulator and store, for developers from outside.

What the base can already do with this phone's hardware, such as sound and cameras, is a starting point for each of these: see [OURS.md](OURS.md).
