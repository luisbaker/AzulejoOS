# The app SDK

An app is a small Rust program with a [Slint](https://slint.dev) interface, an `azulejo.json` and an icon. It runs the same on the phone and on a PC, with a pretend modem.

```sh
azulejo new my-app org.example.myapp "My app"
azulejo run my-app            # on a PC, with a pretend modem; --sim does that on the phone
azulejo check my-app
azulejo key                   # once: what your packages are signed with
azulejo package my-app        # org.example.myapp-0.1.0-aarch64.azl, when built on the phone
azulejo install org.example.myapp-0.1.0-aarch64.azl
azulejo list
azulejo remove org.example.myapp
```

You need [Rust](https://rustup.rs). From a checkout, use `cargo run -p azulejo-cli --` in place of `azulejo`, or put it in your path with `cargo install --path crates/cli`.

A package has a built program, so it is for one kind of processor. To make the phone's on a PC, add `--target aarch64-unknown-linux-gnu`; Rust needs that target and a linker for it.

> [!CAUTION]
> Installed apps run in a [sandbox](SECURITY.md#2-app-sandbox-and-permissions), which hasn't been tried on a phone or looked at by others yet. Install only what you trust.

## The files

| File | What it is |
| --- | --- |
| `azulejo.json` | `id`, `name`, `names` (the name in other languages), `version`, `exec` (the program's name), `icon` and [`permissions`](#permissions) |
| `ui/main.slint` | What is on the screen |
| `src/main.rs` | What the app does |
| `lang/*.po` | Translations for each supported language (`zh`, `hi`, `es`, `fr`, `ar`, `bn`, `pt`, `ru`, `id`) |
| `build.rs` | `azulejo_build::compile("ui/main.slint")`, which finds `"@azulejo"` |

## A small app

`ui/main.slint`:

```slint
import { App, AppBar, AppBarButton, AppWindow, Icons, Page, Pivot, PivotPage, Theme } from "@azulejo";
export { App, Theme }

export component MainWindow inherits AppWindow {
    in-out property <int> tab;
    callback add();
    title: "My app";
    fixed-bottom: Theme.bar-height;   // messages show above the command bar
    Page {
        app-title: "my app"; bar: true;
        parts := Pivot {
            headers: ["one", "two"];
            current <=> root.tab;
            PivotPage { index: 0; position: parts.position; Text { x: Theme.margin; y: 0; text: "Hello"; color: Theme.foreground; } }
            PivotPage { index: 1; position: parts.position; Text { x: Theme.margin; y: 0; text: "Swipe back"; color: Theme.foreground; } }
        }
    }
    AppBar { AppBarButton { glyph: Icons.add; text: "new"; tapped => { root.add(); } } }
}
```

`src/main.rs`:

```rust
use slint::ComponentHandle;
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id("org.example.myapp");   // the id in azulejo.json
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);                      // language, colours, text size, Start and Search
    let (tile, weak) = (azulejo::Tile::new("org.example.myapp"), ui.as_weak());
    ui.on_add(move || {
        tile.update(1, "Hello", "From my app");
        weak.unwrap().global::<App>().invoke_say("On the tile".into());
    });
    ui.run()
}
```

Export `App` and `Theme` from your main file: `prepare!` needs both.

## Languages

Write every text in English, and mark it: `@tr("Hello {}", root.name)` in Slint, `azulejo::tr("Hello {}").replace("{}", name)` in Rust. In Rust, call `tr` after `prepare!`.

To add a language, French for example:

1. Copy `lang/pt.po` to `lang/fr.po`, change `Language:` and `Plural-Forms:` at the top, and translate each `msgstr`. A text left empty stays in English.
2. Add the app's name to `azulejo.json`: `"names": { "pt": "A minha app", "fr": "Mon app" }`.
3. Build again. The translations go into the program; nothing else is needed on the phone.

The SDK has texts of its own, such as the warning about emergency calls. They are in `crates/azulejo/lang`. A new language needs a file there too, and its line in `SDK` in `crates/azulejo/src/lang.rs`.

The language comes from the phone's locale: the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set. `pt_BR` uses `lang/pt_BR.po`, or else `lang/pt.po`. Without a file for the language, the app is in English. To try one: `LANG=pt_PT.UTF-8 azulejo run my-app`.

For now, translations made in Rust don't do plurals; `@tr("{n} note" | "{n} notes" % count)` in Slint does.

## Components

The rules for how an app looks and behaves are in [DESIGN.md](DESIGN.md). In short: colours, sizes and times come from `Theme`, never from numbers of your own; then dark, light, high contrast and larger text need little or no work.

| Component | What it is |
| --- | --- |
| `AppWindow` | The window. `page` is the page shown; Back closes a dialog or menu, or else calls `back()`, which goes to page 0, then home. The bar with Back, Start and Search is part of it, and the content gets the height above. `fixed-bottom` is the height of what is fixed at the bottom, so messages show above it |
| `Page` | `app-title`, `title`, content. `bar: true` leaves room for an `AppBar`; `content-height` is what is left for the content, for what doesn't fill it by itself |
| `Pivot`, `PivotPage` | `headers` and `current`, for pages side by side: tap a header or swipe. Each page is a `PivotPage` with its `index` and the Pivot's `position` |
| `AppBar`, `AppBarButton` | The command bar: up to 4 buttons with `glyph`, `text` and `tapped()`. `menu` is a list of texts behind the dots; `chosen(i)` says which was tapped |
| `MetroButton` | `glyph`, `text`, `tapped()`; `filled` for the page's main button, `danger`, `on`, `enabled` |
| `IconButton` | An icon alone: `glyph`, `label` for screen readers, `tapped()` |
| `Toggle` | `text`, `on`, `toggled(on)` |
| `ListRow` | `title`, `subtitle`, `detail`, `tapped()`. What calls or costs goes in an icon at the right: `action`, `action-label`, `acted()`. With `index`, its place in the list, rows come in one after the other as the app opens. Put them in a `ListView` from `std-widgets.slint` |
| `TextBox` | `text`, `label`, `placeholder`, `error`, `multiline`, `accepted()`, `edited()` |
| `Empty`, `Glyph` | What an empty list says, with `hint` for how to begin; an icon |
| `Touchable` | What the buttons are made of: `tapped()`, `pressed`, and an outline when chosen with a keyboard |
| `App` | `page`; `leave()`, to Start; `say(text)`; `offer(text, action)`, whose action calls `acted()`, for undo; `ask(title, text, action, danger)`, a question whose answer calls `agreed()` |
| `Theme`, `Icons` | Colours, sizes, times and font ([the list](DESIGN.md#tokens)); icons by name (`crates/azulejo/ui/icons.slint`) |

Motion is part of the components: what is tapped gives way, pages slide and turn, dialogs, menus and messages come from below. With `Theme.reduced-motion` they fade. In your own, use the times and curves in `Theme`, move only position, scale and opacity, and never wait for a motion before taking a touch.

## In Rust

| Type | What it does |
| --- | --- |
| `tr`, `lang` | A text in the phone's language; which language that is |
| `Tile` | `update(count, title, body)`, `clear()`: the app's live tile |
| `Storage` | `get(key)`, `set(key, value)`: text that stays between runs. `set` says whether it was saved |
| `Phone` | `start(simulated())`, `listen(…)` for changes; `dial`, `answer`, `decline`, `hangup`, `tones`, `set_muted`, `set_speaker`; `calls`, `muted`, `speaker`, `network`; `log`, `contacts`, `conversations`, `thread`, `send_text`, `reply`, `mark_read` |

`listen` calls you from another thread. Use `upgrade_in_event_loop` on a weak handle of the window, as [`apps/phone`](../apps/phone/src/lib.rs) does.

`Phone` refuses emergency numbers, with a message, because the base can't place those calls. Don't remove that check until calls to them are proven to work.

## Permissions

An installed app runs in a sandbox. It has its own data, a window, the graphics chip, and nothing else until `azulejo.json` declares it: `"permissions": ["internet", "contacts"]`. `azulejo check` says what each one means, and refuses any that isn't here.

| Permission | What the app gets | Owner is asked |
| --- | --- | --- |
| `internet` | The network, the local one too | no |
| `notifications` | `broker::notify` | no |
| `contacts` | `broker::contacts`: names and numbers | at the first use |
| `calendar` | `broker::calendar`: the events | at the first use |
| `photos` | The folder Pictures, to read | before it starts |
| `files` | Documents, Downloads, Music, Pictures and Videos, to read and write | before it starts |
| `camera` | The cameras' devices | before it starts |
| `microphone` | The recording devices | before it starts |
| `calls`, `texts`, `position`, `alarms` | Nothing yet: refused | |
| `background` | Nothing yet: an app goes on until it is closed | |

The owner can take back each of them at any time, so an app must work without. Then a call gives an error, and an app that was built with the internet, files, pictures, camera or microphone is closed.

```rust
use azulejo::{broker, permissions::Permission};
std::thread::spawn(|| {                          // it waits for the owner
    if broker::ask(Permission::Contacts).unwrap_or(false) {
        for c in broker::contacts().unwrap_or_default() { println!("{}", c.name) }
    }
});
```

`Storage`, `Tile::update`, Start and Search work in the sandbox as outside. `Phone`, `open_app` and pictures on a tile don't yet. `azulejo run FOLDER` runs your own code as you, **without** the sandbox: install the package to try it closed in. `azulejo permissions ID [PERMISSION on|off]` shows and changes what an installed app may do.

## Signed packages

`azulejo key` makes your key, once. `azulejo package` signs with it, and `azulejo install` refuses a package that isn't signed, was changed, or has another key than the version installed before. Keep a copy of the key somewhere safe: without it you can't update your apps, and whoever has it can. `AZULEJO_KEY` names another file. Never put it in the project.

## Alarms

An alarm rings with the app closed, wakes a sleeping phone, and shows over everything, the lock too, with snooze and dismiss.

```rust
use azulejo::alarms::{local, Alarm, Alarms, Event};
let alarms = Alarms::open("org.example.tea", |event| match event {
    Event::Kept(wakes) => {}        // false: this phone can't wake up by itself
    Event::Failed => {}             // the service doesn't answer; it is tried again
    Event::Snoozed(which) => {}
});
let at = local(2027, 1, 1, 7, 30).unwrap();
alarms.set(vec![Alarm { id: "tea".into(), at, label: "Tea".into(), ..Default::default() }]);
```

`set` gives all the app's alarms at once, 128 at most: one that is left out is gone. `cancel(id)` also ends one that rings. With `repeat` it comes back on some days of the week. The answers come from another thread. On a PC nothing rings. An installed app can't set alarms yet: it gets `Event::Failed`.

## Notifications

On the panel, counted on the lock and on the app's tile, and kept after a restart. A tap opens the app.

```rust
use azulejo::notifications::{Kind, Notification, Notifications, Priority};
let news = Notifications::open("org.example.tea");
news.post(Notification { tag: "tea".into(), title: "Tea".into(), text: "It's ready".into(), ..Default::default() });
news.post(Notification { tag: "tea".into(), title: "Tea".into(), text: "It's getting cold".into(), ..Default::default() });   // takes its place
news.dismiss("tea");
```

`Kind` says what it is about; calls and alarms are told in quiet hours too. `Priority::Low` only goes on the panel, for example for how far something is. With `private`, the text is never on the lock. `clear()` takes all of the app's away. None of these waits: while the service isn't there, they are kept and sent later. On a PC they do nothing.

An app that sets no text on its tile gets the newest notification there.

An installed app needs the permission `notifications`. There only title and text go through, for now: each is one more, and the app can't take one away.

## Tests

With the `testing` feature, `azulejo::testing` runs an app with no screen, touches it and takes pictures. See [`apps/notes/tests/app.rs`](../apps/notes/tests/app.rs).

```sh
cargo test --workspace
AZULEJO_SHOTS=shots cargo test --workspace      # also writes pictures (PPM)
cargo test -p azulejo-cli -- --ignored          # builds and packages a new app; slow
```

## Not there yet

Background tasks, push messages, buttons and replies in notifications, a file picker and a store.

## Built-in app identifiers

Use an English folder name, a matching package and executable, and a stable
app ID. For example, `apps/phone` builds `azulejo-phone` with ID
`azulejo.phone`. Localize display names in the manifest and UI text in
the language catalogs.

The SDK resolves the six earlier Portuguese IDs for launch requests, saved
tiles and storage. Existing storage and tile files stay in place. If both
versions exist, the English file wins and the older file stays intact.
Start saves English IDs the next time the layout changes. The launcher
prefers a current package over an older alias, even for an older user copy.
External scripts that invoke binaries directly need the new executable names.

## Legacy app packages

Inspect an unencrypted XAP or APPX on a development computer with
`cargo run --locked --manifest-path tools/legacy/Cargo.toml -- path/to/app.xap`.
The tool reads a root WMAppManifest.xml or AppxManifest.xml (up to 512 KiB)
and prints the declared identity, version, architecture and capabilities as JSON.
These claims are unverified. The tool neither extracts files to disk nor grants
permissions, verifies signatures, installs packages or runs app code.

The first execution target is a small, locally built Silverlight XAP with a
single XAML page. It needs a managed runtime, a UI adapter and an isolated
app process behind the permission broker. Native libraries and APPX apps
need separate architecture and API checks. No legacy apps run yet.
