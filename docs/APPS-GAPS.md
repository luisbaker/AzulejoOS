# Built-in apps and shell functional gap audit

*Code-grounded audit against `main` (`d99d782`, 26 December 2026).*

All 16 built-in apps (`phone`, `messages`, `contacts`, `notes`, `files`, `photos`, `calculator`, `clock`, `calendar`, `weather`, `music`, `tasks`, `recorder`, `browser`, `camera`, `maps`), `shell`, `azulejo-keyboard`, and `azulejo-chrome` now exist in the repository.

This document records **the concrete everyday features still missing inside each app and the shell** before AzulejoOS can replace a daily-use phone.

---

## 1. Shell, Bars, and Keyboard

| Component | Working today | Missing for everyday use |
| --- | --- | --- |
| **Start & Shell (`shell/`)** | Live tiles (3 sizes, folders, transparency, wallpaper), A–Z jump grid, Lock screen + Glance OLED, Reachability (hold Start), App Switcher (hold Back), 12-tile Action Center, 10 languages, Battery health/life | Power menu (hold Power: Power off / Restart / Emergency), Hardware screenshot (`Power + Vol Down`), Volume HUD popup on volume keys, Lock-screen media controls, Active Mic/Camera/GPS privacy dots, First-boot Setup Wizard (OOBE), Interactive notification actions / quick reply, Share sheet & default-app chooser |
| **Settings (`shell/ui/settings.slint`)** | Categorized menus/submenus, live search, Wi-Fi, Cellular & SIM PIN, Display/Timeout/Scale, Battery health, Lock/Glance, Accent/Wallpaper, 10 languages, Privacy & security overview | Visual Bluetooth pairing/device management (`azulejo-btd`), eSIM QR/profile management (`lpac`), Manual carrier/APN editor, Wi-Fi Hotspot & USB tethering, Per-app battery/data/storage usage, Live permission management UI wired to `azulejo-system`, OTA Updates screen wired to `azulejo-updated`, Factory reset |
| **System Bars (`crates/chrome`)** | Persistent top Status Bar (signal, 5G/5G+/4G, Wi-Fi, battery %, clock) & bottom Nav Bar (`exclusive_zone`) over all apps | Privacy indicator dots (Mic/Camera/GPS), Pull-down gesture directly opening Action Center, Hold-Back App Switcher & Hold-Start Reachability triggers when another app is focused |
| **Keyboard (`crates/keyboard`)** | QWERTY/AZERTY/QWERTZ, `&123`, Numpad, Emoji, long-press diacritics, EN/PT suggestions & autocorrect, Word-Flow swipe engine, virtual cursor nub, one-handed dock, Wayland `input-method-v2` | Hardware verification on Pixel 7 Pro, Dictionaries for all 10 supported languages (`zh`, `hi`, `es`, `fr`, `ar`, `bn`, `ru`, `id` + RTL Arabic layout), Subtle haptic key tap via `azulejo-sensord`, Global clipboard paste bar |

---

## 2. Communication & People Apps

| App | Working today | Missing for everyday use |
| --- | --- | --- |
| **Phone (`apps/phone`)** | Wired to `azulejo-modemd`, real status reasons (SIM PIN, searching, data-only SIM, etc.), dialer, history, emergency refusal | Two-way VoLTE/VoNR call audio (earpiece/speaker/Bluetooth/mute), Proximity ear-blanking, Incoming call UI above Lock Screen + ringtone/vibration, Call waiting / hold / conference, Voicemail shortcut, Number blocking, **Emergency calls (112/911 + AML location)** |
| **Messages (`apps/messages`)** | Wired to `azulejo-modemd`, threads, send/retry, SIM PIN prompt | Verified two-way SMS on real carrier, **MMS** (pictures & group messages), Saved drafts across restart, In-thread & global search, One-tap 2FA/OTP copy from notification, Delivery receipts, Block/spam list, Sharing photos from Photos/Camera |
| **Contacts (`apps/contacts`)** | Local vCards, search, edit, undo, shared with Phone & Messages | Import/export `.vcf` via File Picker, **CardDAV sync** (Nextcloud/Fastmail/iCloud), Contact photos, Favorites & duplicate merge, **People Hub** unified timeline (calls + SMS + mosaic live tile) |

---

## 3. Productivity & Daily Utility Apps

| App | Working today | Missing for everyday use |
| --- | --- | --- |
| **Browser (`apps/browser` + `crates/web`)** | Bottom address bar, tabs, private tabs, favorites, reading list, history, real web engine (`crates/web`) | Pinch-to-zoom, Downloads integrated with `apps/files`, File upload via system picker, Audio/video playback & media session, Password/autofill via keystore, TLS certificate error UI, Process isolation & per-site permission prompts |
| **Clock (`apps/clock`)** | Alarms (recurring, snooze, undo, live tile), Countdown timer, Stopwatch with laps surviving restart | Verified hardware RTC wake (`azulejo-alarmd`) + ringtone/vibration above Lock Screen, World clock / timezone changes & DST verification |
| **Calendar (`apps/calendar`)** | Agenda + 6×7 Month grid, recurrence + single-occurrence exceptions, undo, live tile | **CalDAV sync**, Alarm/reminder wakeups via `azulejo-alarmd`, Event invites (`.ics` import/export), Timezone & DST reminder tests |
| **Notes (`apps/notes`)** | Create/edit/delete notes, live tile | Crash/interrupted-edit recovery, Full-text search, Checklist items, Share note / export text via Share sheet |
| **Files (`apps/files`)** | Browse folders, copy, move, rename, delete, recursive search | System **File Picker** mode (`SCM_RIGHTS`), Open PDFs/videos/audio in default apps, ZIP extract/compress, Trash bin, USB-OTG / external storage & MTP |
| **Calculator (`apps/calculator`)** | Arithmetic, `%`, `±`, comma/point decimal, history + undo | Scientific mode (landscape or toggle), Unit/currency converter |
| **Tasks (`apps/tasks`)** | Multiple lists, due dates, priority, Today/All/Lists/Done, undo, live tile | Reminders via `azulejo-alarmd`, Subtasks / recurring tasks, CalDAV VTODO sync |
| **Weather (`apps/weather`)** | 18 starter cities + custom coords, Open-Meteo parser, offline cache, `°C`/`°F`, live tile | Hourly forecast chart, Background periodic refresh (when WorkManager exists), Optional consent-gated GNSS current city, Severe weather alerts |

---

## 4. Media, Camera & Navigation Apps

| App | Working today | Missing for everyday use |
| --- | --- | --- |
| **Photos (`apps/photos`)** | Gallery grid, viewer, wallpaper behind Lock/Start | Smooth pinch-to-zoom, Rotate/crop basic edits, Video playback, Albums & Trash (30-day recovery), EXIF viewer, Share sheet & Picker mode |
| **Camera (`apps/camera`)** | Pro manual dials (`WB`, `MF`, `ISO`, `S`, `EV`), Photo/Video modes, grids, flash, timer, lens toggle, Photos shortcut | Real Pixel 7 Pro ISP/`libcamera` bring-up, Tap-to-focus & pinch zoom, Real video+audio recording, Live QR code scanner, Correct EXIF orientation |
| **Music (`apps/music`)** | Local library scanner (`~/Music`), queue/shuffle/repeat/playlists, Metro Pivot, live tile | Embedded ID3/Vorbis/FLAC tag & album-art reader, Real PipeWire playback & seek bar, Audio Focus (pause on calls) & Lock-screen `MediaSession` controls, Bluetooth AVRCP remote control |
| **Voice Recorder (`apps/recorder`)** | Record/pause/stop, WAV persistence, rename, delete+undo, live tile | Live waveform level meter, Seekable playback, Real PipeWire capture with Mic privacy dot & background recording while screen is dark (wakelock), Share/export recording |
| **Maps (`apps/maps`)** | OSM slippy-tile math, offline area cache, Nominatim search, OSRM directions, saved places, consent-first location | Real rendered map tiles & smooth touch pan/pinch-zoom, Live GNSS turn-by-turn navigation with voice prompts & wakelock, Offline vector maps / routing |

---

## 5. Built-in apps still missing completely

1. **Email (`apps/mail`)** — IMAP/SMTP inbox, drafts, attachments, shared account store.
2. **Document / PDF Viewer (`apps/documents`)** & **Video Player (`apps/video`)** — opened directly from Files.
3. **App Store (`apps/store`)** — only after signed packages, permissions, and app sandboxing are complete.
