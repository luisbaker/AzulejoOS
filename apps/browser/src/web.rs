// SPDX-License-Identifier: MIT
//! The app's side of the web engine: starts `azulejo-web`, tells it what the
//! owner does and shows what it draws.

use std::{
    io::{BufRead, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use azulejo_web::{Ask, Tell, ENGINE, SLOT, SLOTS};
use slint::{Rgba8Pixel, SharedPixelBuffer};

pub struct Web {
    lines: Arc<Mutex<ChildStdin>>,
    child: Mutex<Child>,
    active_tab: Arc<AtomicU64>,
}

/// What reaches the interface: a picture already copied, or anything else.
pub enum Heard { Picture { tab: u64, slot: usize, picture: SharedPixelBuffer<Rgba8Pixel> }, Said(Tell), Gone }

/// Two characters the box under a page always holds, so that a deletion shows.
pub const REST: &str = "  ";

/// What a change of that box means: how many characters went, what came.
pub fn typed(now: &str) -> (usize, &str) {
    let kept = now.chars().zip(REST.chars()).take_while(|(a, b)| a == b).count();
    (REST.len() - kept, &now[kept..])
}

fn web_command(file: &Path, sandboxed: bool) -> Command {
    let mut cmd = Command::new("azulejo-web");
    cmd.arg(file).stdin(Stdio::piped()).stdout(Stdio::piped());
    // When running inside azulejo-sandbox, WPEWebProcess cannot create a nested user namespace.
    if sandboxed {
        cmd.env("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS", "1");
    }
    cmd
}

fn frame_byte_len(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    (len <= SLOT).then_some(len)
}

fn send(lines: &Mutex<ChildStdin>, what: &Ask) {
    let Ok(mut line) = serde_json::to_vec(what) else { return };
    line.push(b'\n');
    let mut lines = lines.lock().unwrap();
    let _ = lines.write_all(&line).and_then(|()| lines.flush());
}

impl Web {
    /// Starts the engine, if this system has one. `heard` runs on another thread.
    pub fn start(heard: impl Fn(Heard) + Send + 'static) -> Option<Arc<Web>> {
        if !Path::new(ENGINE).exists() { return None }
        // Memory with a name only while both sides open it.
        let file = Path::new("/dev/shm").join(format!("azulejo-web-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let pictures = options.open(&file).ok()?;
        pictures.set_len((SLOT * SLOTS) as u64).ok()?;
        let started = web_command(&file, azulejo::broker::sandboxed()).spawn();
        let mut child = match started {
            Ok(c) => c,
            Err(e) => { eprintln!("azulejo-browser: no web engine: {e}"); let _ = std::fs::remove_file(&file); return None }
        };
        let (lines, said) = (Arc::new(Mutex::new(child.stdin.take()?)), child.stdout.take()?);
        let active_tab = Arc::new(AtomicU64::new(0));
        let (lines_bg, active_bg) = (lines.clone(), active_tab.clone());
        std::thread::spawn(move || {
            let mut named = true;
            let mut reader = std::io::BufReader::new(said);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                if std::mem::take(&mut named) { let _ = std::fs::remove_file(&file); }
                match serde_json::from_str(&line) {
                    Ok(Tell::Frame { tab, slot, width, height }) => {
                        if slot >= SLOTS {
                            line.clear();
                            continue;
                        }
                        let active = active_bg.load(Ordering::Acquire);
                        if active == 0 || active != tab || frame_byte_len(width, height).is_none() {
                            send(&lines_bg, &Ask::Taken { slot });
                            line.clear();
                            continue;
                        }
                        let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
                        let bytes = picture.make_mut_bytes();
                        if read(&pictures, bytes, (slot * SLOT) as u64) {
                            heard(Heard::Picture { tab, slot, picture });
                        } else {
                            send(&lines_bg, &Ask::Taken { slot });
                        }
                    }
                    Ok(t) => heard(Heard::Said(t)),
                    Err(e) => eprintln!("azulejo-browser: the engine said something else: {e}"),
                }
                line.clear();
            }
            let _ = std::fs::remove_file(&file);
            heard(Heard::Gone)
        });
        Some(Arc::new(Web { lines, child: Mutex::new(child), active_tab }))
    }

    pub fn ask(&self, what: Ask) {
        if let Ask::Show { tab } = what {
            self.active_tab.store(tab, Ordering::Release);
        }
        send(&self.lines, &what);
    }

    pub fn active_tab(&self) -> u64 {
        self.active_tab.load(Ordering::Acquire)
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(unix)]
fn read(file: &std::fs::File, to: &mut [u8], at: u64) -> bool { std::os::unix::fs::FileExt::read_exact_at(file, to, at).is_ok() }
#[cfg(not(unix))]
fn read(_: &std::fs::File, _: &mut [u8], _: u64) -> bool { false }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_written_and_deleted() {
        assert_eq!(typed("  olá"), (0, "olá"));
        assert_eq!(typed("   "), (0, " "));
        assert_eq!(typed(" "), (1, ""));
        assert_eq!(typed(""), (2, ""));
        assert_eq!(typed(" é"), (1, "é"));
    }

    #[test]
    fn disables_webkit_nested_sandbox_only_when_sandboxed() {
        let has_env = |cmd: &Command| {
            cmd.get_envs().any(|(k, v)| {
                k == "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS" && v == Some("1".as_ref())
            })
        };
        assert!(has_env(&web_command(Path::new("/dev/shm/test"), true)));
        assert!(!has_env(&web_command(Path::new("/dev/shm/test"), false)));
    }

    #[test]
    fn frame_byte_len_rejects_zero_and_oversized_frames() {
        assert_eq!(frame_byte_len(0, 100), None);
        assert_eq!(frame_byte_len(100, 0), None);
        assert_eq!(frame_byte_len(u32::MAX, u32::MAX), None);
        assert_eq!(frame_byte_len(1440, 3120), Some(SLOT));
        assert_eq!(frame_byte_len(1441, 3120), None);
        assert_eq!(frame_byte_len(10, 20), Some(800));
    }
}
