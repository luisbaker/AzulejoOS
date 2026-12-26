# Interface rules

The rules for every screen of AzulejoOS: the system, its apps and apps made with the [SDK](SDK.md). They describe the goal; the [road map](ROADMAP.md) says what exists. "Must" has no exceptions. To break any other rule, write the reason in the code.

All sizes are logical pixels (px). The first phone, the Pixel 7 Pro, has 1440 × 3120 pixels at scale 3, so **480 × 1040 px**, and 1 mm is 6.7 px. Colours, sizes and times come from the [tokens](#tokens), never from numbers in an app.

1. [Principles](#principles) · 2. [Where it comes from](#where-it-comes-from) · 3. [Screen and grid](#screen-and-grid) · 4. [Type](#type) · 5. [Colour](#colour) · 6. [Tiles](#tiles) · 7. [Start and the app list](#start-and-the-app-list) · 8. [Lock screen](#lock-screen) · 9. [Status bar, notifications, quick settings](#status-bar-notifications-and-quick-settings) · 10. [Navigation and Back](#navigation) · 11. [Apps](#how-an-app-is-built), [Settings](#settings) · 12. [Controls](#controls) · 13. [Touch](#touch) · 14. [Motion](#motion) · 15. [Keyboard](#keyboard) · 16. [Sound and vibration](#sound-and-vibration) · 17. [Words](#words) · 18. [Accessibility](#accessibility) · 19. [Landscape](#landscape) · 20. [Icons](#icons) · 21. [Tokens](#tokens) · 22. [Checklist](#checklist-for-a-new-screen)

## Principles

| Principle | Test |
| --- | --- |
| **Content first.** Type, colour and space do the work of boxes, lines and shadows | There are no shadows, gradients, rounded corners or ornaments, and no circles but the ones in this document |
| **One thumb.** What you read is at the top, what you touch is at the bottom | The main action is in the lower half: y > 520 |
| **At a glance.** A tile, a row or a notification answers before it is opened | The news is readable without a tap |
| **Back always works.** | Back from any state reaches Start, and never loses text |
| **Fast before pretty.** | Something changes within 100 ms of a touch. No motion makes the user wait |
| **Honest.** | The interface never says that something worked, is safe or is possible when it isn't |
| **Everyone.** | It works at text size 200 %, without colour, and with a screen reader |

## Where it comes from

The inspiration is Windows Phone 8.1 and Windows 10 Mobile. AzulejoOS isn't made or approved by Microsoft, and must not contain its fonts, icons, logos, sounds, pictures or product names. Microsoft's older pages are written for Windows Phone 8. What has no link below comes from knowing the phones.

| Subject | Phone 8 / 8.1 | Windows 10 | We follow | Why |
| --- | --- | --- | --- | --- |
| Headers | Very large, light, lower case | Smaller, sentence case | 8.1 | Fills the part the thumb can't reach, and gives the system its face |
| Layout unit | 12 px margins on a 480 px wide screen ([theme resources][theme]) | Multiples of 4 ([layout][layout]) | 10, with 16 px margins | Sharp at every scale; room for the curved edge |
| Touch target | 9 mm; 7 mm is the least ([interactions][touch]) | Similar | 8.1 | It's a measured size, and we know the phone's |
| Command bar | 72 px, up to 4 buttons, a menu behind the dots ([graphics][bars]) | At the bottom on phones; labels hidden until opened ([command bar][cmd]) | 8.1: icons in circles, in the middle; labels when it is lifted | A quiet bar, and the names are one touch away |
| Tiles | Three sizes ([tiles][tiles]) | Four, but not the large one on phones | 8.1 | Three are enough for 480 px |
| Badge | Upper right in 8.1 | Lower right ([live tiles][live]) | 10 | Beside the name, clear of the live text |
| Picture on Start | Seen through the tiles | Behind the tiles | 10 | Works with coloured tiles too |
| Quick settings | At the top | At the top, can expand | 10 | They come under the finger that pulls the panel down |
| Dialogs | At the top | Centre or top | Neither: at the bottom | Same |
| Notifications | Accent bar on top, about 10 s | Dark card with actions and reply | 10 | You can answer without leaving the app |
| Back | Button; closes pop-ups first, then goes back ([navigation][nav]) | Same ([back][back]) | Both | They agree |
| Lock screen | Clock low, text over a picture ([lock][lock]) | Same | Both | It goes up when the keypad needs the room |
| Settings | One long list | Search, then categories with an icon and a line of grey text | 10 | Nothing is more than three steps away |
| Motion | Turnstile, slide, tilt; fast in, soft stop ([motion][motion]) | Shorter and flatter | 8.1's kinds, 10's lengths | Character without the wait |

[theme]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/ff769552(v=vs.105)
[layout]: https://learn.microsoft.com/en-us/windows/apps/design/layout/screen-sizes-and-breakpoints-for-responsive-design
[touch]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/hh202889(v=vs.105)
[bars]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/hh202884(v=vs.105)
[cmd]: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/command-bar
[tiles]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/hh202948(v=vs.105)
[live]: https://learn.microsoft.com/en-us/archive/blogs/tiles_and_toasts/whats-new-with-live-tiles-in-windows-10
[nav]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/hh202911(v=vs.105)
[back]: https://learn.microsoft.com/en-us/windows/uwp/ui-input/back-navigation
[lock]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/jj662927(v=vs.105)
[motion]: https://learn.microsoft.com/en-us/previous-versions/windows/apps/hh202871(v=vs.105)

## Screen and grid

| From the top | Height | What |
| --- | --- | --- |
| 0 | 48 | Status bar, with the camera hole |
| 48 | 944 | The app, or Start |
| 920 | 72 | Command bar, when there is one; part of the app's 944 |
| 992 | 48 | Navigation bar |

- An app's window is the app and the navigation bar: 480 × 992. "Page y" below counts from the top of that window.
- The unit is 4. Sizes and gaps are 4, 8, 12, 16, 24, 32 or 48. The exceptions are the tile grid and text.
- Margins: 16 at the sides of a page, 12 at the sides of Start and of full-width cards. 8 between controls that belong together, 24 between groups.
- Text is aligned to the left margin. Only text in buttons, keys and quick settings is centred.
- **Camera hole:** nothing is drawn or touched in the middle 72 px of the status bar.
- **Round corners:** in the top and bottom 48 px, content starts 24 from the side. A full-width colour may run under the corners.
- The hole, the corners and the fingerprint sensor must be measured on a real phone and kept in `device/<codename>/device.json`. Layout reads them from there; 72 and 24 are the starting values.
- Pictures and maps may go under the status bar if its text keeps its contrast.

## Type

**Open Sans**, under the [SIL Open Font License 1.1](https://openfontlicense.org), [source](https://github.com/googlefonts/opensans). The system image and every tool ship it with its licence, the recovery and the PC build too, so a screen looks the same everywhere. Weights: Light 300, Regular 400, SemiBold 600. No italics, no other font, no underlines except links.

| Token | Size / line | Weight | Use |
| --- | --- | --- | --- |
| `text-display` | 96 / 132 | 300 | Clock on the lock screen |
| `text-hero` | 64 / 88 | 300 | Clock tile, timer, temperature |
| `text-title` | 48 / 64 | 300 | Page title |
| `text-pivot` | 44 / 60 | 300 | Pivot headers |
| `text-key` | 32 / 44 | 300 | Keys of the PIN and dial pads |
| `text-heading` | 24 / 32 | 300 | First line of a row, dialog title; 600 when unread |
| `text-subheading` | 20 / 28 | 400 | Title on a live tile, badge, empty page |
| `text-body` | 17 / 24 | 400 | Text, buttons, text boxes, settings |
| `text-secondary` | 15 / 20 | 400 | Second line of a row, tile name |
| `text-caption` | 14 / 20 | 400 | Times, command labels; 600 in capitals for the app's name |

- 14 is the smallest text anywhere. Light 300 is for 24 and up only.
- The line heights are the font's own, rounded: leave Slint's `line-height-factor` at 1.
- Lines of text that is read, not scanned, are at most 60 characters.
- At most four of these sizes on one page. One line that doesn't fit ends in "…" (`overflow: elide`). Never cut a phone number, an amount or an error: let it wrap.

## Colour

Black is `#000000`: on OLED those pixels are off. Dark is the default theme; light is for the sun and for those who prefer it.

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `background` | `#000000` | `#FFFFFF` | Page |
| `chrome` | `#1F1F1F` | `#F2F2F2` | Command bar, cards, dialogs, menus, keys |
| `pressed` | `#333333` | `#D9D9D9` | `chrome` under a finger |
| `quick` | `#333333` | `#E3E3E3` | A quick setting that is off; `#4D4D4D` and `#C9C9C9` under a finger |
| `foreground` | `#FFFFFF` | `#000000` | Text, icons, borders |
| `subtle` | `#A0A0A0` | `#595959` | Second lines, times, headers not chosen |
| `line` | `#767676` | `#767676` | Slider track, empty checkbox |
| `danger` | `#FF6B5E` | `#A80F16` | Text of an error, a missed call |
| `danger-fill` | `#D3202F` | `#D3202F` | Button that destroys or hangs up; white on it |
| `go-fill` | `#0A7D1E` | `#0A7D1E` | Answer a call; white on it |
| `box` | `#CCCCCC` | `#E6E6E6` | Text box without focus; black in it |
| `box-hint` | `#505050` | `#505050` | Hint in a text box |

**Contrast.** Text must have at least 4.5:1 with what is behind it, whatever its size; icons and the edges of controls 3:1. Every pair allowed in this document passes. Disabled things are exempt. Text over a picture needs the picture dimmed to 35 % brightness (white on the brightest point is then 7:1).

**Accent.** The user picks one of twelve colours. White on each is at least 4.5:1, and each is at least 3:1 against black and white. As text on the page the accent isn't always readable, so text uses `accent-text`.

| Name | `accent` | White on it | `accent-text` dark | `accent-text` light |
| --- | --- | --- | --- | --- |
| Azul (default) | `#0072CE` | 4.9 | `#59A3DF` | `#005BA5` |
| Tejo | `#007A99` | 5.0 | `#59A9BD` | `#006882` |
| Água | `#007F78` | 4.9 | `#59ACA7` | `#006660` |
| Pinhal | `#1E8230` | 4.9 | `#6DAE78` | `#186826` |
| Oliva | `#6B7A00` | 4.8 | `#97A24C` | `#566200` |
| Ocre | `#A66300` | 4.8 | `#C1924C` | `#854F00` |
| Barro | `#C24A14` | 4.9 | `#D78966` | `#9B3B10` |
| Cereja | `#D3202F` | 5.2 | `#E7848D` | `#B31B28` |
| Rosa | `#CF1770` | 5.2 | `#E57FB0` | `#B0145F` |
| Uva | `#9A3FD0` | 5.3 | `#C28CE3` | `#8336B1` |
| Cortiça | `#8C6239` | 5.4 | `#B4997E` | `#775330` |
| Ardósia | `#5F7383` | 4.9 | `#8F9DA8` | `#4C5C69` |

- The accent means *live, on, chosen or main*: tiles, a control that is on, the one main button of a page, progress, links, focus in a text box. It is never decoration, and never the only sign of a state.
- One filled accent button per page. The accent never means an error; `danger` never means anything else.
- Text and icons on the accent are always white, never `foreground`, and never half transparent.
- An app may give its own tile and headers a colour if white on it is 4.5:1. Everything else follows the user. In the dark theme, no large white areas: they glare, and what stays still can burn in.

## Tiles

Start is six columns wide. A small tile is one cell of **71**, the gap is **6**, the side margin **12**.

| Size | Cells | px | Icon | Name | Live content |
| --- | --- | --- | --- | --- | --- |
| Small | 1 × 1 | 71 × 71 | 32 | No | Badge only |
| Medium | 2 × 2 | 148 × 148 | 48 | Yes | On the back: title, 3 lines |
| Wide | 4 × 2 | 302 × 148 | 48 | Yes | On the front: title, 3 lines, or one picture |

**Larger tiles** is a setting: four columns, gap 8, tiles of 108, 224 and 456 × 224. It turns on by itself when the text size is 150 % or more.

- The first tile is at y 60. Tiles fill the first free place, from left to right and down. Inside a tile: 12 from every side. The name is `text-secondary` at the bottom left, one line. The badge is `text-body` in a circle of `dim` at the bottom right, 8 from the corner; on a small tile, `text-caption`, 4 from it. One flat colour, a white icon.
- **Badge:** new things since the app was last opened, 1 to 99, then "99+". Zero shows nothing.
- **Live content** is news for this person: who, what, when. No advertising, no "open me". It expires: an event that has passed goes away. On the lock screen and for apps set to private, only the number shows.
- **Timing:** each tile shows a face for 6 to 10 s, a random time, so that they don't move together. One tile moves at a time. A flip takes 500 ms; a cycle through pictures (at most 5) slides up in 500 ms. Tiles move only while Start is on the screen, unlocked and still. They rest in battery saver and with reduced motion, showing the newest news.
- **Picture on Start:** behind the tiles, dimmed to 35 %, moving at half the speed of the tiles. Tile opacity goes from 100 % down to 0 % in steps of 20; white stays readable at each because both the accent and the dimmed picture pass.
- **Folders:** a medium tile with up to nine icons of 32 in a 3 × 3 grid, and a name. A tap opens it in place: a strip as wide as the screen under its row, pushing the rest down, with its tiles in the same grid. Tap it again, or Back, to close. Drop one tile on another and hold 500 ms to make one. A folder with one tile left becomes that tile.

**Editing.** Hold a tile for 500 ms: a short vibration, the tile grows to 105 %, the others shrink to 92 % and dim to 60 %.

| Do | Result |
| --- | --- |
| Drag | The tile follows the finger, the others make room; near the top or bottom 80 px the board scrolls |
| Tap the round button at its lower right corner | Next size: small, medium, wide, small |
| Tap the round button at its upper right corner | Unpinned, with "undo" for 5 s. The app stays installed |
| Tap an empty place, or press Back or Start | Done; the layout is saved |

The two buttons are drawn at 32 and touched at 48. A screen reader gets the same as actions: move earlier, move later, change size, unpin.

## Start and the app list

![Start](images/design/start.svg) ![The app list](images/design/apps.svg)

- Start scrolls up and down only. It opens at the top when the Start button is pressed on it; coming back from an app, it is where it was.
- Under the last tile, on the right, a round arrow (40, touched at 48) opens the app list. So does a swipe to the left.
- The board leaves 96 free at the end, so the last tiles can be scrolled to the thumb. **Reach:** hold the Start button to move any screen down by 400; a tap on the empty part, Back or 8 s bring it back.
- **App list:** no title; the search, then rows of 64: icon tile 48 at x 16, name `text-heading` at x 80. A swipe to the right, Back or Start returns to the tiles.
- Order: by name in the phone's language, ignoring accents and capitals ("Água" is under *a*). Names that start with a number go under `#`, other alphabets under a globe. Settings is an app like any other. Apps installed in the last three days have "new" under the name.
- **Jump letters:** each letter is a row of 64 with a 48 square, border 2 and letter in `accent-text`. A tap opens a grid of all letters, four columns of 108 × 96, gap 8, above the navigation bar. Letters with apps are filled with the accent; the others are `chrome` with `subtle` letters and do nothing. A tap jumps there; Back closes the grid.
- **Search apps** is a text box fixed at the top, where the keyboard never covers it. The list filters while you type, from the start of any word; Enter opens the first.
- Hold an app: *pin to start* (or *unpin*), *app info*, *uninstall*. System apps don't show *uninstall*.

## Lock screen

![Lock screen with PIN](images/design/lock.svg)

- **At rest:** the time in `text-display` at x 20 and y 560, the date in `text-heading` under it, then up to five apps with something new, each its icon and a number, then room for the fingerprint sensor. The status bar has no time, as it is below. It says how strong the networks are, not which they are. Behind it, black or the user's picture, dimmed as in [Colour](#colour).
- By default, a notification shows the app and the number, not the text. Showing the text is a setting. A tap on one asks for the PIN, then opens it.
- A swipe up of 60, or a tap on an empty place, asks for the PIN. The clock goes up to y 72 as the keypad comes from below. Back, a swipe down, or 15 s without a touch returns.
- **Keypad:** 3 × 4 keys of 144 × 80, gap 8, from y 560. Digits `text-key`, letters `text-caption`. Bottom left deletes **one** digit, all of them when held. Bottom right confirms.
- Each digit is a dot. The dots don't tell how long the PIN is. Pressed keys don't light up if *hide keys* is on.
- **Wrong PIN:** "That's not the PIN" in `danger`, the dots shake once (8 px, 200 ms) and one long vibration. After five in a row: "Try again in 30 seconds", with the seconds counting, doubling each time.
- **Emergency call** must be visible and one tap away on the keypad screen, and on every other screen that keeps the owner out: SIM PIN, storage password at start-up, first setup, too many tries. It is a button of at least 56, as wide as the keys, always the lowest one. It opens a dial pad that calls only emergency numbers, works without a SIM or a PIN, and gives access to nothing else. **While emergency calls aren't proven to work on a phone, the button stays and says so before anything is dialled:** "Emergency calls (112, 911) don't work on this phone yet. Use another phone."
- Also without the PIN: answer or refuse a call, stop an alarm, the torch, the camera (only pictures taken since), music controls. Not quick settings that weaken the phone: aeroplane mode, Wi-Fi, mobile data.
- **Always-on clock** (off by default): time, date and icons in `#767676` on black, no fills, moved by up to 8 px every minute. Off in a pocket and in battery saver.

## Status bar, notifications and quick settings

![Notifications and quick settings](images/design/quick.svg)

**Status bar**, 48 high, icons 16, thin. Left from x 24, in this order: aeroplane mode or the mobile signal with its technology, small and raised, before the steps, Wi-Fi, Bluetooth. Right to x 456: charging, battery, time. The % is in the panel. No background of its own; it takes the page's. A call, recording, hotspot or use of the location puts the bar in the accent with its name; a tap goes there. Microphone or camera in use always shows a dot beside the time.

| Sign | When |
| --- | --- |
| Five steps, the missing ones at 35 % | On a mobile network. "2G" to "5G" is before them, when known; 5G alone (SA) and added to 4G (NSA) are both "5G", and the mobile page says which |
| Five faint steps | The SIM is ready and there is no network |
| Card with a line through it; card with a lock | No SIM; a SIM that asks for its PIN, or that the phone can't use |
| Wi-Fi fan, four strengths | On a Wi-Fi network |
| Nothing | There is no news from the modem. **A signal is never guessed** |

Each has a label for the screen reader, such as "Mobile signal, 3 of 5".

**The panel** opens with a swipe down from the status bar, or a swipe down anywhere on Start when it is at the top. It covers all but the two bars. A swipe up on an empty place, Back or Start closes it. From the top: a line with the operator, the battery % and the date; quick settings; brightness; *Clear all* and *Expand*; the notifications; and a handle in the accent, which closes it.

**Notifications** are under the name of their app, in `text-body` 600 over a thin line. The app with the newest is first.

- A square of 40 in the accent with the icon, title `text-body`, up to two lines of text in `subtle`, time at the right. Up to three actions as text in `accent-text`, 48 high. *reply* opens a text box in the card.
- Tap: opens the thing itself, not the app's first page. Swipe to the right: gone. Hold: *turn off for this app*, *settings*.
- Four kinds: **urgent** (call, alarm: full screen, sound, passes *silent* only for alarms), **message** (banner, sound), **normal** (in the panel, no banner), **quiet** (in the panel, under the others). An app asks for a kind, the user decides. New apps get *normal*.
- **Banner:** a card of at least 72 at y 48, for 6 s. Never two: the next waits. A swipe to the right sends it away, a swipe up leaves it in the panel. Nothing covers a call, the keypad of the lock screen or a full-screen video, except a call or an alarm.

**Quick settings:** tiles 70 high, five per row (four on a narrow screen, two from a text size of 150 %), gap 4. One row, all of them after *Expand*; *All settings* is always in the first. Icon 20 at the top left, 13 px text at the bottom left, up to two lines. On is the accent, off is `quick`; a screen reader says "on" or "off". A tap switches at once, and goes back with a message if it failed. Hold opens its page in settings. The user chooses the order.

## Navigation

The **navigation bar** is the default: three buttons of 160 × 48 on black, in every app, drawn by the system.

| | Tap | Hold 500 ms |
| --- | --- | --- |
| **Back** (left) | One step back | Task switcher |
| **Start** (middle) | Start | Reach: moves the screen down |
| **Search** (right) | Search of the phone: apps, people, settings, files | Torch, if turned on in settings |

**Gestures** are a setting, for those who want the 48 px: from the bottom edge up is Start, up and hold is the task switcher, from either side inwards is Back. The side zones are 20 wide, and don't exist in the lower 72. The bar becomes a line of 120 × 4. We start with buttons because they are visible, exact with one thumb and don't fight with the Pivot.

**Task switcher:** cards at 60 % of the screen, side by side, the newest in the middle, the name above. Tap opens, swipe up closes, *close all* below. Apps marked private show their icon instead of a picture.

**Back**, in this order. It does the first that applies, and one thing per press:

| Where | Back does |
| --- | --- |
| Reach is on | Moves the screen back up |
| Panel, menu, picker, jump letters, dialog open | Closes it, with nothing chosen. A dialog's Back is *cancel* |
| Keyboard open | Closes the keyboard; the text stays |
| Selecting, editing tiles, searching | Leaves that mode; changes to tiles are kept |
| Full-screen picture or video | Shows the bars and the page |
| A page inside an app | The page before, where it was scrolled to |
| A page with unsaved text | Saves (notes, drafts), then goes back. If it can't be saved: "Discard?" |
| A page opened from a notification, tile or another app | Back to where the user came from |
| Any part of a Pivot | Leaves the page. It doesn't go to the previous part |
| First page of an app | Start. The app stays open |
| App list, or a folder open on Start | Tiles, folder closed |
| Start | Scrolls to the top; then nothing |
| Lock keypad | Lock screen at rest |
| During a call | Leaves the call screen, not the call. The status bar shows the call |
| Ringing | Silences the ring; doesn't refuse |
| First setup | The step before; on the first, nothing |

No Back, home or close button inside an app. Splash, sign-in and loading pages are never gone back to.

## How an app is built

![A Pivot app](images/design/pivot.svg) ![A dialog](images/design/dialog.svg)

An app is at most three levels deep: a **Pivot** or list, a **detail** page, a **form** or picker.

| Part | Page y | Rule |
| --- | --- | --- |
| App name | 12 | `text-caption` 600, capitals |
| Page title | 30, height 64 | `text-title`, one line. Not together with a Pivot |
| Pivot headers | 34, height 62 | 2 to 5 parts of one or two words. Chosen is `foreground`, the others `subtle`. Gap 20 |
| Content | 102 | Scrolls under the header, which stays. A list ends with 24 free |
| Command bar | 872 | 72 high |

- **Pivot:** same things seen in other ways, or the parts of an app. Tap a header or swipe. It stops at the first and last; it doesn't go round. It remembers its part and each part's scrolling. Nothing inside one is swiped sideways, except a row of pictures with its own edge.
- **List:** rows of 72 with two lines, 56 with one, no lines between them. The tap opens. A tap that costs money, calls or deletes is never the row itself: it is an icon of 48 at the right. People have a circle of 52 at the left (`person`), as they do in Phone and Messages.
- **Detail page:** title, the thing itself, then actions as rows with verb and object ("Call mobile / 912 345 678"). The most used are in the command bar.
- **Command bar:** `chrome`, up to 4 buttons in the middle, the main first. Icon 24 in a circle of 44, border 2; pressed, the circle is filled. The dots, 48 wide at the right, or a swipe up on the bar, lift it: the labels show under the icons, `text-caption`, one word, and under them the menu, rows of 48, at most 5, `text-subheading`, in order of use, destructive last. No button that is always disabled. It's for the page on the screen: on a Pivot it changes with the part.
- **Dialog:** only for a question that must be answered now. At the bottom, as wide as the screen, `chrome`, over the page dimmed to 40 %. Title `text-heading`: the question. Text: what happens. Two buttons at most, 48 high, in halves: the action on the left with its verb, *cancel* on the right, under the thumb. Not "yes/no", not "OK/Cancel". A tap outside is *cancel*, except with typed text.
- **Undo before asking:** deleting one thing happens at once, with *undo*. Ask when it can't be undone: many at once, restart, turn off, reset, a payment. Those that erase the phone also need the PIN.
- **Message** (`App.say`): what the app just did or couldn't. A bar in the accent, white `text-body`, at least 56, just above whatever is fixed at the bottom: command bar, box for writing, keyboard. 5 s, 8 s with an action, until touched with a screen reader. One action at most. Not for errors that must be fixed: those go beside the field.
- **Empty:** one line in `text-subheading`, `subtle`, at the content's top: what isn't there ("No notes yet"). A second in `text-body` says how to begin, if it isn't in the command bar.
- **Loading:** nothing for the first 300 ms. Then the moving dots at the top of the content. Show what is stored while the new comes. After 10 s say what it's waiting for, with *cancel*.
- **Error:** what happened, and what to do, in the content's place: "Can't reach the server. Your messages are kept here." and *try again*. No codes; those go in *details*. What the user typed must never be lost.
- **Permission:** asked when first needed, with the reason, and the app works without it.
- **Conversation:** what others wrote is in `tile`, at the left, with a corner that points up; what you wrote is in `chrome`, at the right, with a corner that points down.
- **Settings of an app:** one page from the menu, changes at once, no *save*. **Splash:** none; the first frame, with real or stored content, is drawn within 500 ms.

## Settings

The first page has the gear and SETTINGS in capitals, *Find a setting*, and the categories: an icon of 32 in `accent-text`, the name, and a line in `subtle` that says what is inside. A category opens its pages; Back goes up one level. The line under a page's name is its state when it has one: "Casa", "Off", "68%".

| Category | Pages |
| --- | --- |
| System | Display, Notifications, Battery, Storage, About |
| Devices | Bluetooth |
| Network & wireless | Wi-Fi, Mobile & SIM (with eSIM), Aeroplane mode |
| Personalisation | Start, Colours, Background, Lock screen |
| Time & language | Date & time, Language |
| Ease of access | Text size, High contrast, Less motion |
| Update & security | Phone update, Restart and turn off |
| Privacy & security | Lock PIN, App permissions |

- **A control is there only when it works.** What the phone can't do yet is one plain line in the control's place: "Bluetooth isn't working on this phone yet." Never a switch that does nothing.
- A new page goes in `Map` in `shell/ui/settings.slint`; the search finds it from there, by its name and by the line under it.
- **Wi-Fi:** the network in use, then the others by strength, with a lock on those that want a password. It is typed on the network's page, and an eye shows it. A network that refused is not kept. No password goes on a command line or in a log.

## Controls

Every control has: rest, pressed, focus (outline of 2 in `foreground`, 2 outside), disabled (40 % opacity, says so to a screen reader), and where it applies, on. Shapes are square. Sizes are width × height.

| Control | Size | Rest | Pressed / on |
| --- | --- | --- | --- |
| Button | ≥ 96 × 48 | Border 2 `foreground`, text `text-body`, padding 16 | Filled `foreground`, text `background` |
| Main button | same | Filled `accent`, white | Filled `foreground`, text `background` |
| Dangerous button | same | Filled `danger-fill`, white | same as main |
| Icon button | 48 × 48 | Icon 24, no border | `pressed` behind |
| Toggle | 56 × 28, in a row of 64 | Border 2 `foreground`, square thumb 16 at the left | On: filled `accent`, white thumb at the right. The word "On" or "Off" beside it. The whole row is touched |
| Checkbox | 24 in a row of 48 | Border 2 `foreground` | On: filled `accent`, white tick |
| Radio | 24 circle in a row of 48 | Border 2 `foreground` | On: dot of 12 in `foreground`. 2 to 5 choices; more is a picker |
| Slider | full width × 48 | Track 4 `line`, thumb 12 × 28 `foreground` | Done part `accent-text`; the value above while dragging |
| Text box | full width × 48; many lines ≥ 96 | `box`, black text, padding 12, hint `box-hint` | Focus: white, border 2 `accent`, a clear button when one line |
| Error in a box | under it | | Border `danger-fill`, `text-secondary` in `danger` with an icon |
| Picker | row of 64: label, value in `accent-text` | | Up to 5: opens in place. More: full page, with search from 20 |
| Date and time | full page | Three columns of 96 × 72 cells that turn; *done* and *cancel* in the bar | Chosen: `accent`. Tapping it types the number |
| Progress, known | full width × 4 | `chrome` | `accent-text`, with "3 of 12" or % under it |
| Progress, unknown | full width × 4 | Five dots of 4 crossing in 2 s | Reduced motion: "Loading…" |
| Context menu | 240 to 448 wide, rows of 48 | `chrome`, `text-body`, 2 to 6 rows | At the finger, above it, inside the margins |
| Link | text, 48 to touch | `accent-text`, underlined inside text | `subtle` |

- Label above the field in `text-secondary`, `subtle`. The hint is an example, not the label. A switch acts at once; a checkbox waits for the form's button.
- **Hold (500 ms)** opens the context menu, with a short vibration. It is a short cut: everything in it is also somewhere visible. The held row keeps its colour, the rest dims to 60 %.

## Touch

- Must be at least **44 × 44** to touch. Use 48 (7 mm) for ordinary things and 60 (9 mm) for what is used most or costs most: dial pad, answer, send, emergency.
- At least 8 between targets that do different things; 24 beside one that deletes or hangs up. Rows and keys may touch each other.
- The drawing may be smaller than the target, never under 24, except the boxes of text links.
- Action on release. Sliding off cancels. Exceptions: keyboard, dial tones and the camera, on touch.
- Double tap, two fingers and swipes on a row are short cuts, never the only way. Nothing dangerous where the thumb rests: the lowest 72 px have no *delete* that can't be undone.

## Motion

Motion says where things come from. Times are lengths, not frames, so 60 and 120 Hz look alike. Entering is `ease-enter`, leaving is `ease-leave`.

| Motion | What moves | Time | Curve |
| --- | --- | --- | --- |
| **Tilt** (press) | Tile, row, button to 97 %, about its centre; tiles also 2 px towards the finger | 80 in, 160 back | `ease-enter` |
| **Turnstile** (open an app, back to Start) | The page turns on its left edge: width 85 → 100 %, x 40 → 0, opacity 0 → 1. Leaving: to 85 % and 0 | 240 in, 120 out | enter / leave |
| **Slide** (page in an app) | x 90 → 0, opacity 0 → 1; from −90 on Back | 240 | `ease-enter` |
| **Pivot** | Follows the finger 1:1, then settles; headers go with it | 280 | `ease-enter` |
| **From below** (dialog, menu, keyboard, keypad) | y 100 % → 0, page dims | 200 in, 120 out | enter / leave |
| **Panel** | Follows the finger, then settles | 240 | `ease-enter` |
| **Stagger** | First 8 rows or tiles, 20 apart, only when an app opens | ≤ 160 more | `ease-enter` |
| **Flip** (tile) | Height 100 → 0 → 100 %, the face changes in the middle | 500 | enter, then leave |
| **Row added or removed** | The others close or make room | 200 | `ease-enter` |

- Slint has no perspective: turnstile and flip are made with `transform-scale-x`, `transform-scale-y` and `transform-origin`, as above.
- Input is never blocked: a touch in the middle of a motion ends it and counts.
- Only position, scale and opacity move; not sizes of text, not blur. 120 Hz while a finger or motion is active, then the screen rests: no motion runs on a page that nobody touches, except live tiles, progress and playing media. A frame has 8 ms.
- **Reduced motion** (setting, and battery saver): all of the above become a fade of 100, tiles don't flip, nothing shakes, dots become words. What follows the finger still does.

## Keyboard

- It comes from below, over the navigation bar's top: 4 rows of keys 48 × 56 and a line of 48 for suggestions, 272 in all. The app gets the height that is left: it isn't covered.
- The box with the focus is scrolled to 16 above the keyboard, with its label. The command bar goes up with it if it has *send* or *save*; otherwise it hides.
- It opens by itself only on a page whose purpose is to write: new message, new note, search. Never on a page to read.
- The kind fits the field: text, email, address, number, phone. Fields for names start in capitals. Passwords, PINs and codes have no suggestions and learn nothing; an eye shows the password.
- The Enter key says what it does: *next*, *search*, *send*, *new line*. *next* goes to the next field; on the last one it does the main action.
- Hold a letter for its accents. Portuguese: á à â ã, é ê, í, ó ô õ, ú, ç. Hold 500 ms, choose by sliding. Space held moves the cursor.
- A real keyboard: Tab goes through in reading order, Enter acts, Escape is Back.

## Sound and vibration

| When | Vibration | Sound |
| --- | --- | --- |
| Key of the keyboard or dial pad | 10 ms | Off by default |
| Hold recognised, tile picked up or dropped, slider at an end | 20 ms | None |
| Wrong PIN, action refused | 2 × 40 ms | None |
| Message | 2 × 100 ms | Short, under 1 s |
| Call, alarm | 800 ms on, 800 off | Repeats, starts quiet and is full after 10 s |

Buttons, pages and tiles have no sound. *Silent* turns off all but alarms, media the user starts and emergency tones; *vibrate* is separate. A sound never carries news alone: the screen says it too. Sounds are our own or free, with their licence in `NOTICE`.

## Words

- Short, plain, to one person. Say what happened, then what to do. No "please", "oops", "successfully", exclamation marks or blame.
- **Lower case:** page titles, Pivot headers, buttons, command labels, context menus and hints ("new message", "delete"). **Sentence case:** everything else: rows, settings, dialog titles, messages, errors, names of apps. **Capitals:** only the app's name above the title. Names keep their capitals everywhere.
- Buttons are verbs: *send*, *delete*, *turn off*. The same thing has one name in the whole system. No full stop after titles, labels or one short phrase; full stops in sentences.
- Write in English (British spelling), mark with `@tr` or `tr`, translate in `lang/`. Never glue pieces of sentences together: `@tr("Hello {}", name)`.
- **European Portuguese:** *tu*, as in "Escreve o teu PIN". Say *telemóvel, ecrã, definições, ficheiro, apagar, guardar, palavra-passe, a carregar*; not *celular, tela, configurações, arquivo, deletar, salvar, senha, carregando*. "Can't send. The message is kept here." is "Não foi possível enviar. A mensagem ficou guardada aqui."

- **Text grows.** Leave 40 % more room than the English text; labels of one word, 100 %. Buttons get wider, then two lines, then one above the other. Test each page in Portuguese.
- **Plurals** use the language's own forms, `@tr("{n} note" | "{n} notes" % count)`, never "note(s)". Zero is its own text: "No notes yet".

| | English | Português |
| --- | --- | --- |
| Time | 14:42; 12 h if chosen: 2:42 pm | 14:42 |
| Today, yesterday, this week | 14:42, Yesterday, Mon | 14:42, Ontem, seg |
| Older; another year | 24 Dec; 24 Dec 2025 | 24 dez; 24 dez 2025 |
| Long date | Friday, 25 December | sexta-feira, 25 de dezembro |
| Number | 12,345.6 | 12 345,6 (no-break space) |
| Percent, money, temperature | 78%, €12.50, 12 °C | 78%, 12,50 €, 12 °C |

A phone number is grouped as its country does (912 345 678). The format follows the region, which can differ from the language. The week starts on the region's day. Time zones show only when they differ from the phone's.

## Accessibility

- **Text size** 100, 115, 130, 150, 175 or 200 %, for the whole system. Text up to 24 grows in full; larger text up to 125 %, as it is already large. Heights in this document are the least: they grow with their text. At 150 % a row's time goes to its own line. No text or control may be lost at 200 %.
- **High contrast:** black background, white text and `subtle`, `accent-text` and focus `#FFFF00`, tiles, bars and cards black with a border of 2, chosen things and the main button `#FFFF00` with black text. Components take these from `fill`, `on-fill`, `tile` and `edge`. No picture on Start or behind the lock.
- **Screen reader:** every control has `accessible-role`, `accessible-label` and its action; on, chosen and off state too. The label is the word seen on it, then what is missing: "Messages, 2 new". A row is one element. Pictures have a description or are ignored. Decoration is silent. Order is top to bottom, left to right. Any time limit can be made longer. Messages and errors are said as they appear; live tiles aren't, until touched.
- When a dialog or menu opens, focus goes in and stays in; when it closes, it returns to where it was.
- **Right to left** comes later. Until then: say *start* and *end* in names, keep swipes in one place in the code, and don't put text in pictures. In those languages the page, the Pivot, Back and arrows are mirrored; clocks, numbers, media controls and pictures aren't.

## Landscape

- Start, the lock screen and calls stay upright, so tiles keep their places. Everything else turns, if the user allows it.
- 1040 × 480: the navigation bar stays at the phone's lower edge, now at a side, 48 wide. The command bar stands beside it, 72 wide, icons upright. The status bar is 32 high on top, and hides in pictures, video and games.
- Keep 48 free on the side of the camera. The title is `text-heading` in one line with the app's name.
- From 840 px of width: list and detail side by side, 360 and the rest. Text lines stay at 60 characters.
- The keyboard is 4 rows of 44; one line of what is written stays visible. Turning takes 240 ms and keeps the page, scrolling, text and cursor.

## Icons

- [Material Icons](https://github.com/google/material-design-icons), filled, Apache 2.0, in `crates/azulejo/ui/icons`. One colour, `foreground`, or white on a fill. The icons of the status bar, the settings and the navigation bar are ours, in outlines of one weight (`shell/ui/icons`). No other set, no emoji as icons.
- Drawn on a grid of **24**, with 2 free on each side: the shape is 20. Our own icons use strokes of 2, square ends and corners, no perspective, no gradient. An app's icon is one white shape on transparent, with no frame.
- Sizes: 16 status bar, 24 bars, rows and buttons, 32 small tile, 48 medium and wide tile. Never between these.
- An icon has a word next to it, except Back, Start, Search, the dots, clear, media controls and the status bar. The words of the command bar show when it is lifted. Those have a label for the screen reader.
- **Start** is a square with a smaller one turned inside it: a tile. Not a house, and not four panes.
- Back is the arrow, *close* the cross, *delete* the bin, *remove from a list* the minus.

## Tokens

For `global Theme` in `crates/azulejo/ui/azulejo.slint`. Colours are dark / light. **Present** has this value now, **changed** exists with another (the old one in brackets), **new** doesn't exist. Text and icon sizes are multiplied by `text-scale` in `Theme`, so an app does nothing.

| Token | Value | State |
| --- | --- | --- |
| `accent` | `#0072CE` | changed (`#0078D7`, white on it is 4.499:1) |
| `accent-text`, `on-accent` | `#59A3DF` / `#005BA5`, set with `accent`; `#FFFFFF` | new |
| `fill`, `on-fill` | `accent`, `on-accent`; high contrast `#FFFF00`, `#000000` | present |
| `tile`, `edge` | `accent`, 0px; high contrast `#000000`, 2px | present |
| `background`, `foreground` | `#000000` / `#FFFFFF`, `#FFFFFF` / `#000000` | present in dark; light is new |
| `subtle` | `#A0A0A0` / `#595959` | changed (`#999999`) |
| `chrome` | `#1F1F1F` / `#F2F2F2` | present in dark; light is new |
| `pressed`, `line` | `#333333` / `#D9D9D9`, `#767676` | new |
| `danger` | `#FF6B5E` / `#A80F16` | changed (`#FF4030`) |
| `danger-fill`, `go-fill` | `#D3202F`, `#0A7D1E` | new |
| `box`, `box-focus` | `#CCCCCC` / `#E6E6E6`, `#FFFFFF` | new (fixed in `TextBox`) |
| `box-text`, `box-hint`, `dim` | `#000000`, `#505050`, `#00000099` | new (hint is `#666666`) |
| `light`, `high-contrast`, `reduced-motion` | `false` | new |
| `font` | `"Open Sans"` | present; changed on Windows in `lib.rs` |
| `text-scale`, `weight-light`, `weight-regular`, `weight-strong` | 1.0 to 2.0, 300, 400, 600 | new |
| `text-display`, `text-hero` | 96px, 64px | new |
| `text-title`, `text-pivot` | 48px, 44px | new (fixed in `Page`, `PivotHeaders`) |
| `text-key`, `text-heading`, `text-subheading`, `text-body`, `text-secondary`, `text-caption` | 32px, 24px, 20px, 17px, 15px, 14px | new |
| `margin` | 16px | present |
| `margin-start`, `gap`, `gap-group` | 12px, 8px, 24px | new |
| `corner`, `hole-width` | 24px, 72px, from the device | new |
| `status-height`, `nav-height`, `bar-height` | 48px, 48px, 72px | new (48 and 74 are fixed in the components) |
| `bar-circle`, `settings-head`, `face` | 44px, 56px, 52px | present |
| `row`, `row-single`, `row-setting` | 72px, 56px, 64px | new |
| `control`, `touch-min`, `touch-large`, `border` | 48px, 44px, 60px, 2px | new (buttons and boxes are 50) |
| `tile-small`, `tile-gap` | 71px, 6px; large 108px, 8px | new |
| `icon-status`, `icon`, `icon-tile-small`, `icon-tile` | 16px, 24px, 32px, 48px | new (`Glyph` is 22) |
| `time-press`, `time-release` | 80ms, 160ms | new (90 both ways) |
| `time-out`, `time-below`, `time-page`, `time-pivot` | 120ms, 200ms, 240ms, 280ms | new (240 and 280 are fixed) |
| `time-stagger`, `time-flip`, `time-hold` | 20ms, 500ms, 500ms | new |
| `ease-enter` | `cubic-bezier(0.33, 1, 0.68, 1)` | new name, value in use |
| `ease-leave` | `cubic-bezier(0.32, 0, 0.67, 0)` | new |

## Signature system features

Beyond the core shell, these signature features define AzulejoOS's day-to-day character and guide future work under one cohesive specification:

- **One-handed reachability (Reach):** Holding the Start button slides any screen down by 400 px so top headers, search boxes, and tiles come under one thumb; tapping the dark space above, pressing Back, or waiting 8 s restores it.
- **Glance screen (Always-on clock):** When the screen is off, a low-power OLED view shows the time, date, charging state, and quick status icons in `#767676` on pure `#000000`, shifting by up to 8 px every minute to prevent burn-in. It turns off automatically in a pocket or during battery saver.
- **Quiet hours with breakthrough contacts:** Silences non-urgent notification banners and sounds during scheduled or manual quiet hours, while allowing calls and messages from a chosen inner circle of breakthrough contacts (and repeated calls within 3 minutes) to ring through.
- **Live tile folders:** Dropping one tile onto another and holding for 500 ms creates an in-place folder tile (showing a 3 × 3 grid of miniature icons). Tapping expands a full-width strip directly below its row without leaving Start.
- **Tile transparency over wallpaper:** A personal Start background picture sits dimmed to 35 % brightness behind the grid, scrolling at half speed (parallax), while tile opacity adjusts from 100 % down to 0 % in 20 % steps so white icons and text always keep ≥ 4.5:1 contrast.
- **People hub:** Contacts is not just an address book — each person's Pivot unites their details, recent calls, messages, and shared history in one place, with pinned people tiles on Start showing live updates.
- **Swipe-to-type keyboard (Word-flow):** In addition to tap typing and long-press accents, gliding a thumb across letters traces words with a subtle accent trail and predicts Portuguese and English words in the 48 px suggestion strip above the keys.
- **Phone-on-monitor desktop mode:** Connecting an external display (USB-C DisplayPort / HDMI) projects a full desktop workspace with a Start menu, taskbar, and resizable windows while the phone screen stays independent or acts as a touchpad and keyboard.

## Checklist for a new screen

1. The main thing is seen in one second, and the main action is below y 520.
2. Only `Theme` tokens and `@azulejo` components: no colours, sizes or times of its own.
3. Works in dark, light and each accent; text 4.5:1.
4. Everything touched is at least 44 × 44, and 8 from its neighbour.
5. Nothing under the camera hole, corners, navigation bar or keyboard.
6. Back does what the [table](#navigation) says, with menu, dialog and keyboard open.
7. Loading, empty, error, no network and very long content are drawn.
8. Typed text survives Back, a call, turning the phone and the app being closed.
9. Deleting can be undone or asks. Nothing that costs happens by touching a row.
10. Every text is translated; Portuguese fits; plurals, dates and numbers follow the region.
11. Nothing is lost at text size 200 %.
12. The screen reader says each control, its state and errors, in order.
13. Reduced motion and high contrast work. No meaning by colour alone.
14. Smooth at 120 Hz, and still when nobody touches it.
15. A picture test with the `testing` feature, in English and Portuguese.
