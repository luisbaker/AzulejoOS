// SPDX-License-Identifier: MIT
//! Which bars the window in front lacks. The start screen draws both by
//! itself, and an app made with the SDK its navigation bar: neither may have
//! one twice.

use std::{fs, path::{Path, PathBuf}};

/// The start screen, with the lock and Settings.
pub const START: &str = "azulejo.start";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bars {
    pub status: bool,
    pub navigation: bool,
}

/// `installed`: whether that is an app of the phone, from a package.
pub fn bars(front: Option<&str>, installed: impl Fn(&str) -> bool) -> Bars {
    match front {
        None | Some("") | Some(START) => Bars::default(),
        Some(id) if installed(id) => Bars { status: true, navigation: false },
        // Others of ours, such as the picture while the phone starts.
        Some(id) if id.starts_with("azulejo.") => Bars::default(),
        Some(_) => Bars { status: true, navigation: true },
    }
}

/// Where packages are: the system's and the owner's.
pub fn app_folders() -> [PathBuf; 2] {
    let of = |var: &str| std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    let data = of("XDG_DATA_HOME").unwrap_or_else(|| of("HOME").unwrap_or_default().join(".local/share"));
    [of("AZULEJO_SYSTEM_APPS").unwrap_or_else(|| "/usr/lib/azulejo/apps".into()), data.join("azulejo/apps")]
}

pub fn is_installed(folders: &[PathBuf], id: &str) -> bool {
    let says = |dir: &Path| {
        let manifest = fs::read_to_string(dir.join("azulejo.json")).ok()?;
        Some(serde_json::from_str::<serde_json::Value>(&manifest).ok()?["id"] == id)
    };
    folders.iter().flat_map(|f| fs::read_dir(f).into_iter().flatten().flatten()).any(|d| says(&d.path()) == Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_bar_twice() {
        let installed = |id: &str| id == "azulejo.notes" || id == "org.example.tea";
        let shown = |id| { let b = bars(id, installed); (b.status, b.navigation) };
        assert_eq!(shown(Some(START)), (false, false), "it draws both");
        assert_eq!(shown(Some("azulejo.notes")), (true, false), "it draws the lower one");
        assert_eq!(shown(Some("org.example.tea")), (true, false), "and so does anyone's app");
        assert_eq!(shown(Some("some.program")), (true, true));
        assert_eq!(shown(Some("azulejo.splash")), (false, false));
        assert_eq!((shown(None), shown(Some(""))), ((false, false), (false, false)));
    }

    #[test]
    fn packages_are_found() {
        let dir = std::env::temp_dir().join(format!("azulejo-chrome-apps-{}", std::process::id()));
        fs::create_dir_all(dir.join("tea")).unwrap();
        fs::create_dir_all(dir.join("broken")).unwrap();
        fs::write(dir.join("tea/azulejo.json"), r#"{"id":"org.example.tea"}"#).unwrap();
        fs::write(dir.join("broken/azulejo.json"), "?").unwrap();
        let folders = [dir.clone(), dir.join("none")];
        assert!(is_installed(&folders, "org.example.tea") && !is_installed(&folders, "org.example"));
        fs::remove_dir_all(dir).unwrap();
    }
}
