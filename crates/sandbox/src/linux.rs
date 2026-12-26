// SPDX-License-Identifier: MIT
//! Starts an app closed in. Every step that fails ends here, with nothing started.

use std::{env, ffi::{CString, OsString}, fs::{self, File}, io::{self, BufRead, BufReader, Read, Seek, Write}, os::{fd::{AsRawFd, FromRawFd, OwnedFd}, unix::{net::UnixStream, process::CommandExt}}, path::{Path, PathBuf}, process::Command, time::Duration};

use landlock::{CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetStatus, Scope};
use serde_json::{json, Value};

use crate::{arguments, filter, look, plain, screen, Host, Made, Start};

const BWRAP: &str = "/usr/bin/bwrap";
/// The owner may be asked a few things first, a minute for each.
const PATIENCE: Duration = Duration::from_secs(6 * 60);

fn check(result: libc::c_long) -> io::Result<libc::c_long> { if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) } }
fn bad<T>(why: impl Into<String>) -> io::Result<T> { Err(io::Error::other(why.into())) }

/// Asks the broker to let the app start. From here on it knows this process,
/// which becomes the sandbox, and answers only on a socket of this app.
fn ask(id: &str) -> io::Result<Start> {
    let dir = env::var_os("AZULEJO_SYSTEM_DIR").map(PathBuf::from)
        .or_else(|| env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("azulejo-system"))).ok_or_else(|| io::Error::other("no XDG_RUNTIME_DIR"))?;
    let mut s = UnixStream::connect(dir.join("owner")).map_err(|e| io::Error::other(format!("the permission service isn't there: {e}")))?;
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    s.set_read_timeout(Some(PATIENCE))?;
    s.write_all(format!("{}\n", json!({ "action": "start", "app": id })).as_bytes())?;
    let mut line = String::new();
    BufReader::new(s.take(1 << 20)).read_line(&mut line)?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| io::Error::other("the permission service gave no answer"))?;
    if reply["ok"] != true { return bad(reply["error"].as_str().unwrap_or("refused")) }
    let start: Start = serde_json::from_value(reply["result"].clone())?;
    if start.id != id || !plain(&start.id) || !plain(&start.exec) { return bad("the permission service answered about something else") }
    Ok(start)
}

/// A file in memory, which stays open for bubblewrap.
fn memory(bytes: &[u8]) -> io::Result<File> {
    // SAFETY: a new descriptor, owned by the file made from it.
    let mut f = unsafe { File::from_raw_fd(check(libc::memfd_create(c"azulejo".as_ptr(), 0) as libc::c_long)? as i32) };
    f.write_all(bytes)?;
    f.rewind()?;
    Ok(f)
}

/// No sockets by name of others (those are in no folder, so with the internet
/// allowed the app would see them) and no signals to them. For ever, also for
/// what this process starts.
fn scope() -> io::Result<()> {
    let status = Ruleset::default().set_compatibility(CompatLevel::HardRequirement)
        .scope(Scope::AbstractUnixSocket | Scope::Signal).and_then(|r| r.create()).and_then(|r| r.restrict_self())
        .map_err(|e| io::Error::other(format!("this kernel can't keep an app apart (Landlock): {e}")))?;
    if status.ruleset != RulesetStatus::FullyEnforced || !status.no_new_privs { return bad("this kernel can't keep an app apart (Landlock)") }
    Ok(())
}

/// Becomes the app, closed in. Comes back only with what went wrong.
pub fn run(id: &str, what: Option<&str>) -> io::Error { start(id, what, Path::new(BWRAP)).err().unwrap_or_else(|| io::ErrorKind::Other.into()) }

fn start(id: &str, what: Option<&str>, bwrap: &Path) -> io::Result<()> {
    if !plain(id) { return bad("not the id of an app") }
    // Nothing that is open here goes along by accident.
    // SAFETY: only sets a flag on descriptors.
    check(unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) })?;
    let s = ask(id)?;
    fs::create_dir_all(&s.data)?;
    if fs::symlink_metadata(&s.data)?.file_type().is_symlink() { return bad("the app's data folder leads elsewhere") }

    // The compositor stops listening when `alive` closes, with the app.
    let mut ends = [0; 2];
    // SAFETY: two new descriptors, owned from here on.
    let (closed, alive) = unsafe {
        check(libc::pipe2(ends.as_mut_ptr(), 0) as libc::c_long)?;
        (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1]))
    };
    check(unsafe { libc::fcntl(closed.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } as libc::c_long)?;
    let run = s.run.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
    screen::open(&s.run.join("wayland"), id, &run, closed)?;

    let settings = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map_or_else(|| s.home.join(".config"), PathBuf::from).join("azulejo/start.json");
    // SAFETY: these only read.
    let (user, group) = unsafe { (libc::getuid(), libc::getgid()) };
    let files = [
        memory(look(&fs::read_to_string(settings).unwrap_or_default()).as_bytes())?,
        memory(format!("app:x:{user}:{group}::{}:/usr/bin/nologin\n", crate::HOME).as_bytes())?,
        memory(format!("app:x:{group}:\n").as_bytes())?,
    ];
    let filters = filter::programs(s.allowed.internet)?.iter().map(|p| memory(p)).collect::<io::Result<Vec<_>>>()?;
    let made = Made { look: files[0].as_raw_fd(), people: files[1].as_raw_fd(), groups: files[2].as_raw_fd(), filters: filters.iter().map(AsRawFd::as_raw_fd).collect(), alive: alive.as_raw_fd() };
    let keep: Vec<(String, OsString)> = ["LANG", "LC_ALL", "LC_MESSAGES", "SLINT_BACKEND", "LIBGL_ALWAYS_SOFTWARE"].iter().filter_map(|k| Some((k.to_string(), env::var_os(k)?))).collect();
    let arguments = arguments(&s, &Host { root: "/".into() }, &made, &keep, what);
    if CString::new(id).is_err() || !bwrap.is_file() { return bad(format!("{} isn't there, and an app doesn't start without it", bwrap.display())) }
    scope()?;
    // From here this process is bubblewrap: the broker's and the start
    // screen's hold on it stays good.
    Err(Command::new(bwrap).args(arguments).env_clear().exec())
}
