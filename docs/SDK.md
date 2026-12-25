# The app SDK

An app is a folder with an `azulejo.json`, an icon and QML files. It runs the same on the phone and in the PC simulator.

```sh
azulejo new my-app org.example.myapp "My app"
azulejo run my-app            # on a PC, with a pretend modem; --sim does that on the phone
azulejo check my-app
azulejo package my-app        # org.example.myapp-0.1.0.azl
azulejo install org.example.myapp-0.1.0.azl
azulejo list
azulejo remove org.example.myapp
```

From a checkout, use `bin/azulejo`, or on Windows `python -m azulejo` inside `sdk/`.

> [!CAUTION]
> Apps aren't sandboxed. One runs with all of your access, including your messages and calls. Install only what you trust.

## `azulejo.json`

```json
{ "id": "org.example.myapp", "name": "My app", "version": "0.1.0", "main": "Main.qml", "icon": "icon.svg" }
```

## A small app

```qml
import QtQuick
import Azulejo

App {
  start: Component {
    Page {
      appTitle: "my app"
      Pivot {
        anchors.fill: parent
        PivotItem { header: "one"; Label { x: Theme.margin; text: "Hello" } }
        PivotItem { header: "two"; MetroButton { x: Theme.margin; text: "tile"; onTapped: tile.update(1, "Hello", "From my app") } }
      }
      appBar: AppBarButton { glyph: "add"; text: "new" }
    }
  }
}
```

## Components

| Component | What it is |
| --- | --- |
| `App` | The root. `start`, `navigate(component, properties)`, `back()`, `say(text)` |
| `Page` | `appTitle`, `title`, content, `appBar`. Define `back()` returning `true` to handle Back yourself |
| `Pivot`, `PivotItem` | Pages side by side, with a `header` each |
| `AppBarButton`, `MetroButton` | `glyph`, `text`, `tapped()` |
| `ListRow` | `title`, `subtitle`, `detail`, `tapped()`, `held()` |
| `TextBox` | `text`, `placeholder`, `multiline`, `accepted()` |
| `Label`, `Glyph`, `Theme` | Text, icons by name (`sdk/qml/Azulejo/glyphs.js`), colours and font |

## Objects

| Object | What it does |
| --- | --- |
| `tile` | `update(count, title, body)`, `clear()`: the app's live tile |
| `storage` | `get(key, default)`, `set(key, value)`: text that stays between runs |
| `phone` | `dial`, `answer`, `decline`, `hangup`, `tones`, `setMuted`, `setSpeaker`; `calls`, `muted`, `speaker`, `network`; `log()`, `contacts()`, `conversations()`, `thread(id)`, `sendText(number, text)`, `replyTo(id, text)`, `markRead(id)`; signals `dataChanged()` and `failed(text)` |

`phone` refuses emergency numbers, with a message, because the base can't place those calls. Don't remove that check until calls to them are proven to work.

## Not there yet

Background tasks, permissions, push notifications, signed packages and a store. Old Windows Phone apps (`.xap`) can't run: they need Microsoft's system.
