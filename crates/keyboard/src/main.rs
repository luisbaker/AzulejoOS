// SPDX-License-Identifier: MIT
//! Entry point for `azulejo-keyboard`.
//!
//! Run `azulejo-keyboard` under a Wayland compositor that supports
//! `zwp_input_method_v2`, or `azulejo-keyboard --preview` to test the UI
//! standalone on any desktop.

fn main() -> Result<(), slint::PlatformError> {
    let preview = std::env::args().any(|arg| arg == "--preview");
    azulejo_keyboard::run(preview)
}
