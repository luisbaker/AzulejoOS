# Browser Engine Architecture

`azulejo-browser` separates the shell-native Slint UI and tab/history state from
page fetching and rendering through the `WebEngine` trait in `src/html.rs`.

## Current backends

- **`CurlEngine`**: fetches HTTPS/HTTP pages via `curl` with strict TLS
  certificate verification, a 15-second timeout, and a 2 MiB size cap, then
  renders the document through the pure-Rust HTML-to-blocks parser (`parse_html`).
  This keeps build times small and works cleanly on both x86_64 and ARM64 with
  zero heavy C/C++ browser runtime dependencies.
- **`MockEngine`**: deterministic in-memory engine used by unit tests and
  headless Slint UI tests.

## Plugging in Servo or Gecko later

Both Servo (pure-Rust layout/WebRender engine) and Gecko (open-source
layout/JS engine) can be integrated behind the same `WebEngine` boundary
without rewriting the bottom address bar, tab switcher, private mode, or Hub
(favourites, reading list, history):

1. **Content & navigation**: implement `WebEngine` for an embedded Servo
   webview or a Gecko session process, forwarding navigation requests,
   redirects, TLS security state, and load errors into `BrowserState`.
2. **Surface compositing**: present the engine's RGBA texture or Wayland
   subsurface in the page viewport slot above the bottom address bar while
   keeping the Reader-mode block view as a lightweight fallback.
3. **Process isolation**: run the full JS/CSS engine in a sandboxed content
   process brokered by `azulejo-system`, with private tabs using an ephemeral
   in-memory profile directory that is discarded on tab close.
