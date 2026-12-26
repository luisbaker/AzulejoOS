# How the browser draws pages

The app (`azulejo-browser`) has the address bar, tabs, favourites, reading list
and history. The pages are drawn by another program, `azulejo-web`
(`crates/web`), which loads the system's web engine, WPE WebKit: scripts,
styles, video, forms, sign-ins.

```
azulejo-browser ──lines of JSON──▶ azulejo-web ──▶ WebKit's own programs
      ▲                                │             (page, network, graphics)
      └──── pictures, in shared memory ┘
```

- **Two programs.** A page that breaks the engine doesn't take the browser with
  it, and all of the engine's memory goes when the browser closes.
- **What they say** is in `crates/web/src/lib.rs`: `Ask` one way, `Tell` the
  other. A page's picture is copied to one of two places in memory; the engine
  writes there again once the app has taken it.
- **Fingers and keyboard.** The app sends each touch, and the engine decides
  what is a tap or a scroll. When something to write in gets the focus, the
  engine says so and the app opens our keyboard, if a finger just asked for it.
- **Private tabs** have a session in memory, shared by them alone and gone with
  the last of them. The others keep cookies in the app's own folder;
  "Clear browsing data" empties it.
- **Certificates** are the engine's strict check: a site that fails it isn't
  opened, and there is no way past.
- **Loaded while running.** Nothing links with WebKit when we build. Where it
  isn't installed, the browser reads pages as text (`CurlEngine` in
  `src/html.rs`), as reader mode does everywhere.

## Not yet

Zoom with two fingers, choosing files to send, a page's dialogs and
permissions (camera, position), and pictures handed over without a copy.
