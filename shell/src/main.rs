// SPDX-License-Identifier: MIT
//! `azulejo-shell` is the start screen; `azulejo-shell home`,
//! `lock` and `search` tell the running one what to show.
use slint::ComponentHandle;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(word) = std::env::args().nth(1) {
        if !["home", "lock", "search"].contains(&word.as_str()) {
            return Err("usage: azulejo-shell [home|lock|search]".into());
        }
        return Ok(azulejo_shell::tell(&word)?);
    }
    if let Some(l) = azulejo_shell::chosen_language() {
        std::env::set_var("LANG", l); // before anything reads it, and for the apps
    }
    azulejo::set_app_id(azulejo_shell::ID);
    let ui = azulejo_shell::open()?;
    azulejo_shell::hear(&ui)?;
    Ok(ui.run()?)
}
