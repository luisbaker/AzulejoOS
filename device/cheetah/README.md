# Pixel 7 Pro (cheetah)

Tensor G2 (gs201), 1440x3120, 480x1040 logical at scale 3. Omamobile's reference phone.

## The recovery, on a real phone (2026-12-25)

| Check | Result |
| --- | --- |
| Starts from slot A; the same files are on slot B, which hasn't been started | works |
| Screen, touch, and USB with the page on a Windows computer | works |
| Radio backup: the 7 files are the same as on the phone | works |
| Installing Omamobile's image 2026.11.24 and starting it | works |
| Going back to the recovery after a system is installed; the second system | not tested |

## AzulejoOS's own image

It first started on this phone on 2026-12-25. Fill in the last column when you try something, with the date.

| Check | Omamobile 2026.11.24 says | With AzulejoOS |
| --- | --- | --- |
| The start screen shows, touch works | | works, 2026-12-25 |
| Opening an app, the home gesture, Back | works | |
| Battery, weather, music and message tiles are live | | |
| Tiles stay after a restart | | |
| Smooth at 120 Hz | works | |
| SIM and mobile network | one US network only | eSIM read, no network yet, 2026-12-25 |
| Phone app: call out, call in, mute, hang up | one US network only | |
| Phone app: loudspeaker | open | |
| Messages app: send and receive | one US network only | |
| Emergency calls | **don't work** | |

## Known problems, from Omamobile

- No SIM PIN entry: turn the PIN lock off first.
- Speakers are quieter than on the phone's original system; the telephoto camera doesn't focus.
- No headset calls over Bluetooth, and no USB accessories.
