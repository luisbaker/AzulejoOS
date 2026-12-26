// SPDX-License-Identifier: MIT
//! The app's side of the web engine: starts `azulejo-web`, tells it what the
//! owner does and shows what it draws.

use std::{
    io::{BufRead, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
};

use azulejo_web::{Ask, Tell, ENGINE, SLOT, SLOTS};
use slint::{Rgba8Pixel, SharedPixelBuffer};

pub struct Web { lines: Mutex<ChildStdin>, child: Mutex<Child> }

/// What reaches the interface: a picture already copied, or anything else.
pub enum Heard { Picture { tab: u64, slot: usize, picture: SharedPixelBuffer<Rgba8Pixel> }, Said(Tell), Gone }

/// Two characters the box under a page always holds, so that a deletion shows.
pub const REST: &str = "  ";

/// What a change of that box means: how many characters went, what came.
pub fn typed(now: &str) -> (usize, &str) {
    let kept = now.chars().zip(REST.chars()).take_while(|(a, b)| a == b).count();
    (REST.len() - kept, &now[kept..])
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
        let started = Command::new("azulejo-web").arg(&file).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
        let mut child = match started {
            Ok(c) => c,
            Err(e) => { eprintln!("azulejo-browser: no web engine: {e}"); let _ = std::fs::remove_file(&file); return None }
        };
        let (lines, said) = (child.stdin.take()?, child.stdout.take()?);
        std::thread::spawn(move || {
            let mut named = true;
            for line in std::io::BufReader::new(said).lines().map_while(Result::ok) {
                if std::mem::take(&mut named) { let _ = std::fs::remove_file(&file); }
                match serde_json::from_str(&line) {
                    Ok(Tell::Frame { tab, slot, width, height }) => {
                        let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
                        let bytes = picture.make_mut_bytes();
                        if slot < SLOTS && bytes.len() <= SLOT && read(&pictures, bytes, (slot * SLOT) as u64) { heard(Heard::Picture { tab, slot, picture }) }
                    }
                    Ok(t) => heard(Heard::Said(t)),
                    Err(e) => eprintln!("azulejo-browser: the engine said something else: {e}"),
                }
            }
            let _ = std::fs::remove_file(&file);
            heard(Heard::Gone)
        });
        Some(Arc::new(Web { lines: Mutex::new(lines), child: Mutex::new(child) }))
    }

    pub fn ask(&self, what: Ask) {
        let Ok(mut line) = serde_json::to_vec(&what) else { return };
        line.push(b'\n');
        let mut lines = self.lines.lock().unwrap();
        let _ = lines.write_all(&line).and_then(|()| lines.flush());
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
}
