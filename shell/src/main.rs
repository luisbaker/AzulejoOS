// SPDX-License-Identifier: MIT
//! `azulejo-shell` is the start screen; `azulejo-shell home`, `lock`, `panel`
//! and `search` tell the running one what to show, and `open <app> <what>` opens
//! an app with something to show.
use slint::ComponentHandle;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let said: Vec<String> = std::env::args().skip(1).collect();
    match &said.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {}
        ["home" | "lock" | "search" | "panel" | "sim-pin" | "power-menu"] | ["open", _, _] => return Ok(azulejo_shell::tell(&said.join("\0"))?),
        _ => return Err("usage: azulejo-shell [home|lock|search|panel|sim-pin|power-menu|open <app> <what>]".into()),
    }
    if let Some(l) = azulejo_shell::chosen_language() {
        std::env::set_var("LANG", l); // before anything reads it, and for the apps
    }
    azulejo::set_app_id(azulejo_shell::ID);
    let ui = azulejo_shell::open()?;
    azulejo_shell::hear(&ui)?;
    Ok(ui.run()?)
}
