# On-screen keyboard (`azulejo-keyboard`)

`azulejo-keyboard` (`crates/keyboard`) is AzulejoOS's own Rust + Slint on-screen keyboard, designed to replace `squeekboard` once verified on hardware.

## Features

- **Layouts (`src/layout.rs`):** `QWERTY`, `AZERTY`, `QWERTZ`, `&123` symbols (page 1 & page 2), `Numpad` (for phone, PIN, and numeric fields), and a categorized `Emoji` grid.
- **Long-press diacritics:** Hold accented base letters (`a`, `e`, `i`, `o`, `u`, `c`, `n`, `s`, `y`, `z`, `d`) or punctuation (`.`, `-`, `€`) to pick accented forms (`á à ã â ä`, `é è ê ë`, `ç`, `ñ`, etc.).
- **Smart typing:** Shift state machine (`Off` → `Once` → double-tap `CapsLock`), auto-capitalization at the start of sentences and name fields, and double-space-to-period (`". "`).
- **One-handed docking:** Dock the keyboard to the left or right edge (82% width) for thumb typing, with side controls to swap sides or expand back to full width.
- **Offline suggestions & autocorrect (`src/suggest.rs`):** Built-in English and European Portuguese word lists with accent-folding (`nao` → `não`, `definicoes` → `definições`), Damerau-Levenshtein edit-distance-1 typo correction, frequency ranking, and session-learned words (disabled in password fields).
- **Swipe typing (`src/wordflow.rs`):** Pure-Rust geometric path recognizer over normalized key-center coordinates for `QWERTY`, `AZERTY`, and `QWERTZ`.
- **Virtual cursor nub (`src/cursor.rs`):** Drag the pointing stick beside Space past the deadzone to emit smooth `Left`, `Right`, `Up`, and `Down` cursor steps with hold-to-repeat acceleration.
- **Wayland input method (`src/wayland.rs`):** Connects to `zwp_input_method_v2`, `zwp_virtual_keyboard_v1`, and `zwlr_layer_shell_v1` on Linux to show/hide on text-input focus, commit UTF-8 text, and send navigation/control keys.

## Previewing on desktop

Run the standalone preview window with a live text buffer (no `zwp_input_method_v2` compositor required):

```sh
cargo run -p azulejo-keyboard -- --preview
```

## Switching from `squeekboard` on the phone

`system/build-inside` installs `/usr/bin/azulejo-keyboard` alongside `squeekboard`. Once `azulejo-keyboard` is verified on hardware, switch `system/files/bin/azulejo-desktop` from:

```sh
/usr/bin/squeekboard &
```

to:

```sh
/usr/bin/azulejo-keyboard &
```
