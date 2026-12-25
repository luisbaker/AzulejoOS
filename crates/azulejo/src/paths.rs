// SPDX-License-Identifier: MIT
//! Where things live (XDG, so the same code runs on a PC).

use std::{env, fs, io, path::{Path, PathBuf}};

/// The user's own folder.
pub fn home() -> PathBuf {
    env::var_os("HOME").filter(|v| !v.is_empty()).or_else(|| env::var_os("USERPROFILE")).map_or_else(|| ".".into(), PathBuf::from)
}
fn xdg(var: &str, default: &str) -> PathBuf {
    env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(default))
}

/// The folders every phone has in `home`, by the names they have on the disk.
pub const FOLDERS: [&str; 5] = ["Documents", "Downloads", "Music", "Pictures", "Videos"];

pub fn data() -> PathBuf { xdg("XDG_DATA_HOME", ".local/share") }
/// What can be made again.
pub fn cache() -> PathBuf { xdg("XDG_CACHE_HOME", ".cache").join("azulejo") }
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
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> { write_bytes(path, text.as_bytes()) }
pub fn write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    io::Write::write_all(&mut tmp, bytes)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
