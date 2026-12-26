// SPDX-License-Identifier: MIT
//! Entry point for `azulejo-notifyd`.

use std::io;

#[cfg(unix)]
fn main() -> io::Result<()> {
    use std::sync::Arc;
    use azulejo_notifications::daemon::{run, DaemonConfig};
    use azulejo_notifications::hooks::SocketAlertHook;

    let config = DaemonConfig::from_env();
    let hook = Arc::new(SocketAlertHook::from_env());
    run(config, hook)
}

#[cfg(not(unix))]
fn main() -> io::Result<()> {
    Err(io::Error::other("azulejo-notifyd requires a Unix system"))
}
