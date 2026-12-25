// SPDX-License-Identifier: MIT
//! Where things live (XDG, so the same code runs on a PC).

use std::{env, fs, io, path::{Path, PathBuf}};

fn xdg(var: &str, default: &str) -> PathBuf {
    env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).unwrap_or_else(|| ".".into());
        PathBuf::from(home).join(default)
    })
}

pub fn data() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share") }
/// The start screen's settings, with the accent colour.
pub fn start_settings() -> PathBuf { xdg("XDG_CONFIG_HOME", ".config").join("azulejo/start.json") }
/// Apps the user installed.
pub fn apps() -> PathBuf { data().join("azulejo/apps") }
/// What apps store.
pub fn app_data() -> PathBuf { data().join("azulejo/data") }
/// Live tiles, read by the start screen.
pub fn tiles() -> PathBuf { xdg("XDG_STATE_HOME", ".local/state").join("azulejo/tiles") }
/// Apps that come with the system.
pub fn system_apps() -> PathBuf { xdg("AZULEJO_SYSTEM_APPS", "/usr/lib/azulejo/apps") }

/// Replaces a file whole, so a reader never sees half of it.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    io::Write::write_all(&mut tmp, text.as_bytes())?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
