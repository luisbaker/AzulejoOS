// SPDX-License-Identifier: MIT
//! Entry point for `azulejo-btd`.

use std::io;

#[cfg(target_os = "linux")]
fn main() -> io::Result<()> {
    use azulejo_bluetooth::daemon::{run, DaemonConfig};
    use azulejo_bluetooth::linux::LinuxBluezBackend;

    let config = DaemonConfig::from_env();
    let backend = Box::new(LinuxBluezBackend::from_env());
    run(config, backend)
}

#[cfg(not(target_os = "linux"))]
fn main() -> io::Result<()> {
    Err(io::Error::other("azulejo-btd requires Linux"))
}
