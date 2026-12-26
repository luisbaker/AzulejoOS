# Built-in apps

**Planning snapshot · 26 December 2026** · [System roadmap](ROADMAP.md) · [SDK](SDK.md) · [Design](DESIGN.md)

Start with **Contacts, Calculator and Clock**. Contacts connects two apps people already use. Calculator can ship without a new service. Clock gives us a practical way to test whether alarms survive sleep. Start browser integration research in parallel because engine maintenance and isolation will take longer.

This is a proposed order for app work. Emergency calling, audio, power and data protection remain [system priorities](ROADMAP.md). An app appearing in the launcher does not prove that the underlying hardware works.

## What exists

[Main at 4af55ee](https://github.com/luisbaker/AzulejoOS/tree/4af55ee/apps) contains five app directories. The next steps below are acceptance tests for future work.

| App | Next useful result |
| --- | --- |
| [Phone](../apps/telefone) | Verify incoming and outgoing calls on an approved test network, with two-way audio, mute, hang-up and proximity blanking. Emergency calls remain unavailable. |
| [Messages](../apps/mensagens) | Verify SMS delivery in both directions. Keep a draft across restart and retry a failed send without duplicating it. Add attachments later. |
| [Notes](../apps/notas) | Recover an interrupted edit, search by content and share a copy through the system picker. |
| [Files](../apps/ficheiros) | Fix the [recursive search test](../apps/ficheiros/tests/app.rs). Searching for `TRAIN` must find `Trip/Tickets/train.pdf`. Add a picker that grants access to one selected file. |
| [Photos](../apps/fotos) | Open a new camera capture, rotate it, share a copy and recover a deleted picture. Verify large albums on the phone. |

**Contacts is in progress** on [feature/contacts at 2eb639d](https://github.com/luisbaker/AzulejoOS/tree/2eb639d/apps/contactos). That branch adds local vCard editing, search and undo. Before merging, reconcile the [Start screen](../shell/src/start.rs) entry `azulejo.pessoas` with the manifest ID `azulejo.contactos`. Test pinning on a fresh profile and an existing profile. Keep one address book when adding the People view.

## First milestones

| Order | App | First version | Acceptance test |
| --- | --- | --- | --- |
| 1 | Contacts | Finish the existing branch. Keep imported cards intact. | Edit a local name, restart, then find the new name in both Phone and Messages. Undo a deletion. |
| 2 | Calculator | Arithmetic, percent, sign, backspace and local history. | Test decimal comma and decimal point, division by zero and clearing history. Works offline. |
| 3 | Clock | Stopwatch, countdown, recurring alarms, snooze and a next-alarm tile. Start already has a clock tile. | Verify elapsed time after reopening. On hardware, prove an alarm wakes the phone, rings and can be dismissed. Test a timezone change and a restart. |
| 4 | Calendar | Local agenda, month view, recurring events and a next-event tile. | Edit one occurrence without changing the series. Verify reminders across daylight saving changes. |
| 5 | Browser | Maintained engine, address bar, tabs, bookmarks and opening links from other apps. | Test process isolation, certificate errors, permission denial, clearing site data and downloading through Files. Assign an owner for engine security updates. |
| 6 | Camera | Viewfinder, front and rear cameras, still capture and a shortcut to Photos. | Denying permission leaves the camera closed. A saved photo has the right orientation. Closing the app releases the camera. |

Clock and Calendar should share one scheduler. Until [power management](POWER.md) and [audio](AUDIO.md) pass the wake-and-ring test, label alarms experimental. Browser and Camera both need [app isolation and permission checks](SECURITY.md) before daily use.

## Next apps, grouped by what unlocks them

| Shared dependency | App | Smallest useful release |
| --- | --- | --- |
| Local storage | Tasks | Lists, due dates, completion and a tile for today's tasks. Add reminders through the shared scheduler. |
| File picker | Document viewer | Open PDFs from Files, zoom, search and remember the last page. |
| Network and scheduled refresh | Weather | Choose a city manually. Show the last update time on the tile and retain a forecast offline. |
| Account storage and sync | Mail | One account, inbox, drafts, send and attachments. Use the same account service for calendar and contact sync. |
| Audio focus and media controls | Music | Play local files, queue tracks, pause for calls and resume from the lock screen. |
| Audio capture and microphone permission | Voice Recorder | Record, pause, rename and export. Show a recording indicator and stop when access is revoked. |
| Video decoding and audio focus | Video | Open from Files or Photos, show subtitles and resume playback. |
| Camera and file picker | Scanner | Scan QR codes with a preview before opening links. Export a document scan as PDF. |
| Location and map data | Maps | Search places, save an area offline and show location only after consent. Add directions later. |
| Signed packages and rollback | App Store | Show publisher, permissions and update history. Reject untrusted updates and preserve the installed version on failure. |

## Features that belong in the system

- **Settings** owns Wi-Fi, Bluetooth, SIM and eSIM management, battery usage, storage, permissions, backup and system updates.
- **Shell** owns the app switcher, notification history, screenshots, search, sharing, quick settings and lock-screen controls.
- **Contacts** can grow into People with pinned contacts, photos and an optional history of calls and messages. Each source needs separate consent.
- **SDK and system services** own reusable interfaces for alarms, permissions, accounts, media, file selection and background work. Follow the [service contracts](SERVICES.md) and [internal API rules](INTERNAL-API.md).

## Before marking an app ready

- [ ] Register the manifest, icon and stable app ID. Verify launch from All apps and a pinned tile.
- [ ] Include English and Portuguese text. Check large text, high contrast, both themes and Back navigation with the keyboard open.
- [ ] Test an empty state, a denied permission, loss of network and recovery after restart where applicable.
- [ ] Keep private content off the lock screen by default. Use synthetic data in tests and screenshots.
- [ ] Link the GitHub Actions run and record a dated [device test](../device/cheetah/README.md) with the commit, expected result and observed result.
- [ ] Update this inventory and the [roadmap](ROADMAP.md) when the app lands or its hardware status changes.
