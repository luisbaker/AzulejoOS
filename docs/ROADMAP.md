# Road map

The goal: everything people expect from a phone, with this interface. Hardware states come from Omamobile's documentation for release 2026.11.24. On a real Pixel 7 Pro this project has tested the recovery, and installing and starting Omamobile's image with it (2026-12-25).

**base**: works in Omamobile. **here**: made in AzulejoOS, tested on a PC only. **partly**: works with limits. **to do**. **no**: outside our control.

## Order of work

1. **Start the AzulejoOS image on a Pixel 7 Pro** with the recovery, and fill in `device/cheetah/README.md`. The recovery itself is done.
2. **Prove the SIM** on more networks: registration, call, text, data. The biggest risk.
3. **One image that needs nothing else**: setup on the phone, Wi-Fi and sound without a computer, and updates into the other system.
4. **The rest of the interface**: status bar, action centre, lock screen, settings.
5. **Everyday apps**: clock with alarms, calculator, calendar, music, email.
6. **APK apps** through Waydroid, as tiles.
7. **Security**: encryption, permissions per app, backups.
8. **A store**, and updates for AzulejoOS.

## Phone and SIM

| Feature | State | Notes |
| --- | --- | --- |
| Calls, texts, mobile data | partly | Proven on one US network |
| **Emergency calls** | to do | **Don't work.** Needs Omamobile's modem work |
| Phone app: dial pad, history, people, call screen | here | |
| Messages app: conversations | here | No pictures or groups yet |
| Signal, technology and SIM state | base | In the status bar |
| Loudspeaker and Bluetooth calls | to do | Open in the base |
| SIM PIN | to do | |
| eSIM | to do | Read on the phone; no network yet, and no screen. See [ESIM.md](ESIM.md) |
| Call waiting, conference, visual voicemail | to do | |
| Editing and syncing contacts | partly | Editing in the base's app; CardDAV to do |

## Interface

| Feature | State | Notes |
| --- | --- | --- |
| Tiles in three sizes: move, resize, pin, remove | here | |
| Live tiles: clock, battery, weather, music, notifications, any SDK app | here | |
| Accent colours, app list with letter jump | here | |
| Tile folders, picture behind the tiles, light theme, landscape | to do | |
| Status bar, action centre, lock screen, settings | base | Work, but don't match the tiles |
| Task switcher, gestures, keyboard, rotation, search, inline replies | base | |
| Languages | partly | Start screen: Portuguese, French, English. Apps: Portuguese only |
| Text size, high contrast, screen reader | to do | |

## Connections

| Feature | State | Notes |
| --- | --- | --- |
| Wi-Fi, Bluetooth audio, NFC tags | base | |
| Hotspot, airplane mode | partly | The base asks for more testing |
| VPN | partly | NetworkManager can; needs a screen |
| USB accessories, casting to a TV | to do | |
| Contactless payments | no | Needs certification by banks and wallet makers |

## Camera, sound and apps

| Feature | State | Notes |
| --- | --- | --- |
| Cameras, video, night, HDR | partly | Below Google's quality; the telephoto doesn't focus |
| Speakers and microphones | partly | Quieter than on the original system |
| Notes | here | |
| Browser, files, gallery | base | |
| Maps | partly | No spoken navigation |
| Clock with alarms | to do | An alarm must wake the phone |
| Calculator, calendar, music, email, recorder | to do | |
| APK apps | partly | Waydroid; on this phone the base has only confirmed that it starts |
| Google Play, apps that need Play Integrity | no | Many banking apps refuse an unlocked bootloader |

## Security and upkeep

| Feature | State | Notes |
| --- | --- | --- |
| PIN, password, fingerprint | base | |
| **Encrypted storage**, verified boot | to do | Planned in the base |
| App sandbox and permissions | to do | SDK apps have all of the user's access today |
| System updates | base | |
| AzulejoOS updates, app store | to do | Signed packages first |
| Backup, find my phone, several users | to do | |
| Standby | partly | About 21 hours, measured by the base with the modem off |
