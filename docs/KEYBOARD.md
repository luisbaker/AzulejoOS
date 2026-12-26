# On-screen keyboard (`azulejo-keyboard`)

`azulejo-keyboard` (`crates/keyboard`) is AzulejoOS's own Rust + Slint on-screen keyboard, and the one the session starts. `squeekboard` comes in its place only when ours can't run. Tried in the image test; not yet on a phone.

## Features

- **Layouts (`src/layout.rs`):** `QWERTY`, `AZERTY`, `QWERTZ`, `&123` symbols (page 1 & page 2), `Numpad` (for phone, PIN, and numeric fields), and a categorized `Emoji` grid.
- **Long-press diacritics:** Hold accented base letters (`a`, `e`, `i`, `o`, `u`, `c`, `n`, `s`, `y`, `z`, `d`) or punctuation (`.`, `-`, `€`) to pick accented forms (`á à ã â ä`, `é è ê ë`, `ç`, `ñ`, etc.).
- **Smart typing:** Shift state machine (`Off` → `Once` → double-tap `CapsLock`), auto-capitalization at the start of sentences and name fields, and double-space-to-period (`". "`).
- **One-handed docking:** Hold `&123` for the seldom changed things: left or right edge (82% width), full width, the next layout, and the keyboard away. Docked, two side buttons swap sides or give the full width back.
- **Look:** Letters on dark keys, keys that do something on lighter ones; suggestions are plain text above, the best one bold. No hints on the keys.
- **Offline suggestions & autocorrect (`src/suggest.rs`):** Built-in English and European Portuguese word lists with accent-folding (`nao` → `não`, `definicoes` → `definições`), Damerau-Levenshtein edit-distance-1 typo correction, frequency ranking, and session-learned words (disabled in password fields).
- **Swipe typing (`src/wordflow.rs`):** Pure-Rust geometric path recognizer over normalized key-center coordinates for `QWERTY`, `AZERTY`, and `QWERTZ`.
- **Virtual cursor nub (`src/cursor.rs`):** Drag the dot between Shift, `z` and the row below past the deadzone to emit smooth `Left`, `Right`, `Up`, and `Down` cursor steps with hold-to-repeat acceleration.
- **Wayland input method (`src/wayland.rs`):** A layer at the bottom edge that takes its room from the window and never the focus (`zwlr_layer_shell_v1`). It is there while a text box has the focus, writes with `zwp_input_method_v2` and sends Backspace, Enter and the arrows with `zwp_virtual_keyboard_v1`. A held Backspace repeats.

## Previewing on desktop

Run the standalone preview window with a live text buffer (no `zwp_input_method_v2` compositor required):

```sh
cargo run -p azulejo-keyboard -- --preview
```

## Boxes that don't say what is in them

Slint's text boxes never tell the keyboard what is written in them, and don't let it replace what is there. Then the keyboard only knows what it typed itself since the box got the focus: it changes no word by itself, starts no box with a capital, and suggests only words that go on from what is written. With a box that tells, all of the above works.

The emoji page needs a font with pictures. Without one, as in today's image, its key isn't there and Space is wider.

## When it can't run

`system/files/bin/azulejo-desktop` starts it again when it ends. After three ends in a row, each within 10 seconds of its start, `squeekboard` starts instead, until the next session. `system/test` types with our keyboard, then ends it until it is given up, and checks that the other one shows itself for a text box.

Known fault, in the toolkit (winit 0.30): when a mouse or another input device is taken away, programs that are open forget their text input, and no keyboard comes up in them until some device is added or they are opened again. The touch screen never goes away, so this needs a mouse.
