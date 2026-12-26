// SPDX-License-Identifier: MIT
//! What an installed app sees. The kernel keeps it to that: bubblewrap builds
//! a file system of its own in new namespaces, and what isn't named here isn't
//! there. docs/SECURITY.md says why it is done this way.

use std::{ffi::OsString, fs, path::PathBuf};

use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
pub mod filter;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
mod screen;

/// The app's home inside. The owner's name isn't in it.
pub const HOME: &str = "/home/app";
const RUNTIME: &str = "/run/user/app";
/// Where the app finds the broker: a socket of its own.
pub const BROKER: &str = "/run/azulejo-system/socket";
const FOLDERS: [&str; 5] = ["Documents", "Downloads", "Music", "Pictures", "Videos"];

/// The permissions that shape the sandbox.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Allowed { pub internet: bool, pub photos: bool, pub files: bool, pub camera: bool, pub microphone: bool }

/// What the broker says about an app that starts.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Start {
    pub id: String,
    /// The app's folder, with its program under `bin`.
    pub folder: PathBuf,
    pub exec: String,
    /// What it stored.
    pub data: PathBuf,
    /// The owner's home.
    pub home: PathBuf,
    /// A folder of this run, with the broker's `socket` for it.
    pub run: PathBuf,
    pub allowed: Allowed,
}

/// Files that are made for the app, by the number they are open at.
pub struct Made { pub look: i32, pub people: i32, pub groups: i32, pub filters: Vec<i32>, pub alive: i32 }

/// The system as it is outside.
pub struct Host { pub root: PathBuf }
impl Host {
    fn at(&self, path: &str) -> PathBuf { self.root.join(path.trim_start_matches('/')) }
    fn list(&self, dir: &str, wanted: impl Fn(&str) -> bool) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(self.at(dir)).into_iter().flatten().flatten()
            .filter_map(|e| e.file_name().into_string().ok()).filter(|n| wanted(n)).map(|n| format!("{dir}/{n}")).collect();
        found.sort();
        found
    }
}

fn numbered(name: &str, start: &str) -> bool { name.strip_prefix(start).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) }

/// bubblewrap's arguments. `keep` are the variables that go along.
pub fn arguments(s: &Start, host: &Host, made: &Made, keep: &[(String, OsString)], what: Option<&str>) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    macro_rules! add { ($($x:expr),+ $(,)?) => { { $( a.push(OsString::from($x)); )+ } } }

    // Its own of everything, and no way to more of it.
    add!["--unshare-user", "--disable-userns", "--unshare-pid", "--unshare-ipc", "--unshare-uts", "--unshare-cgroup"];
    if !s.allowed.internet { add!["--unshare-net"] }
    add!["--hostname", "azulejo", "--die-with-parent", "--new-session", "--cap-drop", "ALL", "--clearenv"];

    // The system, read only.
    add!["--ro-bind", "/usr", "/usr"];
    for dir in ["/bin", "/sbin", "/lib", "/lib64"] {
        match fs::read_link(host.at(dir)) {
            Ok(to) => add!["--symlink", to, dir],
            Err(_) if host.at(dir).is_dir() => add!["--ro-bind", dir, dir],
            Err(_) => {}
        }
    }
    // The modem's and the chips' files are no app's business.
    for dir in ["/usr/lib/omamobile-vendor", "/usr/lib/firmware"] { if host.at(dir).is_dir() { add!["--tmpfs", dir, "--remount-ro", dir] } }
    for f in ["/etc/fonts", "/etc/ssl", "/etc/ca-certificates", "/etc/ld.so.cache", "/etc/localtime"] {
        if host.at(f).exists() { add!["--ro-bind", f, f] }
    }
    if s.allowed.internet {
        for f in ["/etc/resolv.conf", "/etc/hosts", "/etc/nsswitch.conf"] { if host.at(f).exists() { add!["--ro-bind", f, f] } }
    }
    add!["--ro-bind-data", made.people.to_string(), "/etc/passwd", "--ro-bind-data", made.groups.to_string(), "/etc/group"];

    // Only its own processes, and not what names this phone.
    add!["--proc", "/proc"];
    for f in ["/proc/cmdline", "/proc/bootconfig"] { if host.at(f).exists() { add!["--ro-bind", "/dev/null", f] } }
    add!["--dev", "/dev"];
    let mut devices = host.list("/dev/dri", |n| numbered(n, "renderD")); // draws, but can't take the screen
    if s.allowed.camera { devices.extend(host.list("/dev", |n| numbered(n, "video") || numbered(n, "media"))) }
    // Only what records: the amplifiers aren't an app's to drive.
    if s.allowed.microphone { devices.extend(host.list("/dev/snd", |n| n.starts_with("pcmC") && n.ends_with('c'))) }
    for d in &devices { add!["--dev-bind", d, d] }
    // Mesa looks up which chip a device is.
    for d in devices.iter().filter_map(|d| d.strip_prefix("/dev/dri/")) {
        let class = format!("/sys/class/drm/{d}");
        let (Ok(node), Ok(chip), Ok(number)) = (fs::canonicalize(host.at(&class)), fs::canonicalize(host.at(&class).join("device")), fs::read_to_string(host.at(&class).join("dev"))) else { continue };
        add!["--ro-bind", &chip, &chip, "--symlink", node, format!("/sys/dev/char/{}", number.trim())];
    }

    add!["--perms", "1777", "--tmpfs", "/tmp", "--perms", "0700", "--tmpfs", HOME, "--perms", "0700", "--tmpfs", RUNTIME];
    add!["--ro-bind", &s.folder, "/app"];
    add!["--bind", &s.data, format!("{HOME}/.local/share/azulejo/data/{}", s.id)];
    add!["--ro-bind-data", made.look.to_string(), format!("{HOME}/.config/azulejo/start.json")];
    if s.allowed.files {
        for f in FOLDERS { if s.home.join(f).is_dir() { add!["--bind", s.home.join(f), format!("{HOME}/{f}")] } }
    } else if s.allowed.photos && s.home.join("Pictures").is_dir() {
        add!["--ro-bind", s.home.join("Pictures"), format!("{HOME}/Pictures")]
    }
    // The two doors: the screen, as an app without rights there, and the broker.
    add!["--ro-bind", s.run.join("wayland"), format!("{RUNTIME}/wayland-0"), "--ro-bind", s.run.join("socket"), BROKER];
    add!["--remount-ro", "/"];

    for (k, v) in [("HOME", HOME), ("USER", "app"), ("PATH", "/usr/bin"), ("XDG_RUNTIME_DIR", RUNTIME), ("WAYLAND_DISPLAY", "wayland-0"), ("XDG_SESSION_TYPE", "wayland"), ("AZULEJO_SANDBOX", "1")] { add!["--setenv", k, v] }
    for (k, v) in keep { add!["--setenv", k, v] }
    add!["--chdir", HOME];
    for f in &made.filters { add!["--add-seccomp-fd", f.to_string()] }
    add!["--sync-fd", made.alive.to_string(), "--", format!("/app/bin/{}", s.exec)];
    if let Some(w) = what { add![w] }
    a
}

/// How screens look, out of the start screen's settings. The rest of that file
/// (pinned apps, pictures) stays outside.
pub fn look(settings: &str) -> String {
    let all: serde_json::Value = serde_json::from_str(settings).unwrap_or_default();
    let some: serde_json::Map<_, _> = ["accent", "light", "highContrast", "reducedMotion", "textScale"].into_iter()
        .filter_map(|k| all.get(k).map(|v| (k.to_string(), v.clone()))).collect();
    serde_json::Value::Object(some).to_string()
}

/// A folder name that can't lead anywhere else.
pub fn plain(name: &str) -> bool { !name.is_empty() && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn line(home: &Path, allowed: Allowed) -> String {
        let s = Start { id: "org.example.a".into(), folder: "/h/apps/org.example.a".into(), exec: "a".into(), data: "/h/data/org.example.a".into(), home: home.into(), run: "/r/7".into(), allowed };
        let made = Made { look: 10, people: 11, groups: 12, filters: vec![13, 14], alive: 15 };
        let host = Host { root: home.join("root") };
        arguments(&s, &host, &made, &[("LANG".into(), "pt_PT.UTF-8".into())], Some("--what")).iter().map(|a| a.to_string_lossy().replace('\\', "/")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn nothing_more_than_was_allowed() {
        let t = tempfile::tempdir().unwrap();
        for d in FOLDERS.iter().map(|f| f.to_string()).chain(["dev/dri", "dev/snd", "usr/lib/firmware", "etc/fonts"].map(|d| format!("root/{d}"))) { fs::create_dir_all(t.path().join(d)).unwrap() }
        for f in ["dev/dri/card0", "dev/dri/renderD128", "dev/video0", "dev/video-other", "dev/snd/pcmC0D0c", "dev/snd/pcmC0D0p", "dev/snd/controlC0", "etc/resolv.conf"] { fs::write(t.path().join("root").join(f), "").unwrap() }
        let none = line(t.path(), Allowed::default());
        for has in ["--unshare-user --disable-userns", "--unshare-net", "--clearenv", "--cap-drop ALL", "--new-session", "--die-with-parent", "--ro-bind /usr /usr", "--dev-bind /dev/dri/renderD128",
            "--tmpfs /usr/lib/firmware --remount-ro /usr/lib/firmware", "--bind /h/data/org.example.a /home/app/.local/share/azulejo/data/org.example.a", "--remount-ro / ", "--add-seccomp-fd 13 --add-seccomp-fd 14", "--sync-fd 15 -- /app/bin/a --what"] {
            assert!(none.contains(has), "{has} in {none}");
        }
        for not in ["card0", "video", "snd", "resolv", "Pictures", "Documents", "/run/user/1", "bus"] { assert!(!none.contains(not), "{not} in {none}") }
        assert!(!line(t.path(), Allowed { internet: true, ..Default::default() }).contains("--unshare-net"));
        let photos = line(t.path(), Allowed { photos: true, ..Default::default() });
        assert!(photos.contains("Pictures /home/app/Pictures") && !photos.contains(" --bind ") | photos.contains("--ro-bind") && !photos.contains("Documents"));
        assert_eq!(line(t.path(), Allowed { files: true, ..Default::default() }).matches("/home/app/").count(), none.matches("/home/app/").count() + 5);
        let sound = line(t.path(), Allowed { microphone: true, ..Default::default() });
        assert!(sound.contains("pcmC0D0c") && !sound.contains("pcmC0D0p") && !sound.contains("controlC0"));
        let camera = line(t.path(), Allowed { camera: true, ..Default::default() });
        assert!(camera.contains("/dev/video0") && !camera.contains("video-other"));
    }

    #[test]
    fn only_the_look_goes_in() {
        assert_eq!(look(r##"{"accent":"#112233","light":true,"tiles":[{"app":"x"}],"lockPicture":"/home/ana/a.jpg"}"##), r##"{"accent":"#112233","light":true}"##);
        assert_eq!(look("broken"), "{}");
    }

    #[test]
    fn browser_sandbox_arguments() {
        let t = tempfile::tempdir().unwrap();
        for d in ["root/etc/ssl", "root/etc/fonts", "root/usr/lib/firmware", "Documents", "Pictures"] {
            fs::create_dir_all(t.path().join(d)).unwrap();
        }
        fs::write(t.path().join("root/etc/resolv.conf"), "nameserver 1.1.1.1\n").unwrap();
        let s = Start {
            id: "azulejo.browser".into(),
            folder: "/usr/lib/azulejo/apps/browser".into(),
            exec: "azulejo-browser".into(),
            data: "/h/data/azulejo.browser".into(),
            home: t.path().into(),
            run: "/r/9".into(),
            allowed: Allowed { internet: true, ..Default::default() },
        };
        let made = Made { look: 10, people: 11, groups: 12, filters: vec![13, 14], alive: 15 };
        let host = Host { root: t.path().join("root") };
        let cmd = arguments(&s, &host, &made, &[], Some("https://example.com"))
            .iter().map(|a| a.to_string_lossy().replace('\\', "/")).collect::<Vec<_>>().join(" ");
        for has in [
            "--unshare-user --disable-userns",
            "--ro-bind /usr/lib/azulejo/apps/browser /app",
            "--bind /h/data/azulejo.browser /home/app/.local/share/azulejo/data/azulejo.browser",
            "--ro-bind /etc/resolv.conf /etc/resolv.conf",
            "--setenv AZULEJO_SANDBOX 1",
            "-- /app/bin/azulejo-browser https://example.com",
        ] {
            assert!(cmd.contains(has), "{has} in {cmd}");
        }
        for not in ["--unshare-net", "azulejo-system/owner", "Documents", "Pictures"] {
            assert!(!cmd.contains(not), "{not} in {cmd}");
        }
    }

    #[test]
    fn names() {
        assert!(plain("org.example.a_b") && plain("a-b"));
        for n in ["", "..", ".a", "a/b", "a b", "a\0"] { assert!(!plain(n), "{n:?}") }
    }
}
