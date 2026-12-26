// SPDX-License-Identifier: MIT
//! `azulejo-sandbox ID [WHAT]` starts an installed app closed in. It asks the
//! broker what the app may have, and starts nothing if any step fails.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (id, what) = match &args[..] {
        [id] => (id, None),
        [id, what] => (id, Some(what.as_str())),
        _ => {
            eprintln!("usage: azulejo-sandbox ID [WHAT]");
            std::process::exit(2)
        }
    };
    #[cfg(target_os = "linux")]
    let why = azulejo_sandbox::linux::run(id, what);
    #[cfg(not(target_os = "linux"))]
    let why = { let _ = what; "only Linux can keep an app apart" };
    eprintln!("azulejo-sandbox: {id} was not started: {why}");
    std::process::exit(70) // packages::NOT_STARTED in the SDK
}
