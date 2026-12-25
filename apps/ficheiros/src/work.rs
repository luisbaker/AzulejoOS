// SPDX-License-Identifier: MIT
//! What is done to files. Nothing here overwrites a file, and a copy that is
//! cut short leaves nothing behind.

use std::{
    fs, io::{self, Read, Write}, path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task { Copy, Move, Delete }

/// Why it stopped, and at which file.
#[derive(Debug)]
pub struct Stopped { pub name: String, pub why: io::Error }

fn name(path: &Path) -> String { path.file_name().unwrap_or_default().to_string_lossy().into_owned() }

/// A name that is free in the folder: "a.txt", then "a (2).txt".
pub fn free(folder: &Path, name: &str) -> PathBuf {
    let there = |p: &Path| fs::symlink_metadata(p).is_ok();
    let first = folder.join(name);
    if !there(&first) { return first }
    let (stem, end) = match name.rfind('.') { Some(i) if i > 0 => name.split_at(i), _ => (name, "") };
    (2..).map(|n| folder.join(format!("{stem} ({n}){end}"))).find(|p| !there(p)).unwrap()
}

/// Whether a file or folder may be called that; the reason when not.
pub fn check(folder: &Path, new: &str, old: Option<&str>) -> Result<(), &'static str> {
    if new.is_empty() { return Err("empty") }
    if new.starts_with('.') || new.contains(['/', '\\', '\0']) || new.chars().any(char::is_control) || new.len() > 200 { return Err("bad") }
    if Some(new) != old && fs::symlink_metadata(folder.join(new)).is_ok() { return Err("taken") }
    Ok(())
}

/// Bytes in it, and in all that is in it.
pub fn size(path: &Path) -> u64 {
    let Ok(m) = fs::symlink_metadata(path) else { return 0 };
    if !m.is_dir() { return m.len() }
    fs::read_dir(path).into_iter().flatten().flatten().map(|e| size(&e.path())).sum()
}

struct Copying<'a> { stop: &'a AtomicBool, done: u64, all: u64, told: Instant, tell: &'a dyn Fn(f32) }
impl Copying<'_> {
    fn go_on(&self) -> io::Result<()> { if self.stop.load(Ordering::Relaxed) { Err(io::ErrorKind::Interrupted.into()) } else { Ok(()) } }
    fn copy(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        self.go_on()?;
        let m = fs::symlink_metadata(from)?;
        if m.is_symlink() { return link(&fs::read_link(from)?, to) }
        if m.is_dir() {
            fs::create_dir(to)?;
            for e in fs::read_dir(from)? {
                let e = e?;
                self.copy(&e.path(), &to.join(e.file_name()))?;
            }
            return Ok(());
        }
        let (mut a, mut b) = (fs::File::open(from)?, fs::File::create_new(to)?);
        let mut part = vec![0; 1 << 20];
        loop {
            self.go_on()?;
            let n = match a.read(&mut part) { Err(e) if e.kind() == io::ErrorKind::Interrupted => continue, n => n? };
            if n == 0 { break }
            b.write_all(&part[..n])?;
            self.done += n as u64;
            if self.told.elapsed() > Duration::from_millis(100) {
                self.told = Instant::now();
                (self.tell)(self.done as f32 / self.all.max(1) as f32);
            }
        }
        if let Ok(t) = m.modified() { let _ = b.set_modified(t); }
        // Full storage may only be told now.
        b.sync_all()?;
        fs::set_permissions(to, m.permissions())
    }
}

#[cfg(unix)]
fn link(what: &Path, at: &Path) -> io::Result<()> { std::os::unix::fs::symlink(what, at) }
#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> io::Result<()> { Ok(()) }

pub fn delete(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}

/// Does it to each, in order. `tell` hears how far it is, from 0 to 1.
pub fn run(task: Task, items: &[PathBuf], to: &Path, stop: &AtomicBool, tell: &dyn Fn(f32)) -> Result<(), Stopped> {
    let all = if task == Task::Copy { items.iter().map(|p| size(p)).sum() } else { 0 };
    let mut work = Copying { stop, done: 0, all, told: Instant::now(), tell };
    for (i, from) in items.iter().enumerate() {
        one(task, from, to, &mut work).map_err(|why| Stopped { name: name(from), why })?;
        if task != Task::Copy { tell((i + 1) as f32 / items.len() as f32) }
    }
    Ok(())
}

fn one(task: Task, from: &Path, to: &Path, work: &mut Copying) -> io::Result<()> {
    work.go_on()?;
    if task == Task::Delete { return delete(from) }
    if to.starts_with(from) { return Err(io::ErrorKind::InvalidInput.into()) }
    if task == Task::Move {
        if from.parent() == Some(to) { return Ok(()) }
        match fs::rename(from, free(to, &name(from))) {
            // Another disk: a copy, and then the first one goes.
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
            r => return r,
        }
    }
    // Under another name until it is whole.
    let part = to.join(format!(".copying-{}", std::process::id()));
    let _ = delete(&part);
    let done = work.copy(from, &part).and_then(|()| fs::rename(&part, free(to, &name(from))));
    if done.is_err() { let _ = delete(&part); }
    done?;
    if task == Task::Move { delete(from)? }
    Ok(())
}

/// Files and folders under `at` with this in their name, at most `most`.
pub fn search(at: &Path, text: &str, most: usize, stop: &dyn Fn() -> bool) -> Vec<PathBuf> {
    let text = text.trim().to_lowercase();
    let (mut found, mut left) = (Vec::new(), vec![at.to_path_buf()]);
    while let Some(dir) = left.pop() {
        if stop() { break }
        let mut here: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).collect();
        here.sort_by_key(|e| e.file_name());
        for e in here {
            if e.file_name().to_string_lossy().to_lowercase().contains(&text) { found.push(e.path()) }
            if e.file_type().is_ok_and(|t| t.is_dir()) { left.push(e.path()) }
            if found.len() >= most { return found }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_moves_and_deletes() {
        let home = tempfile::tempdir().unwrap();
        let (a, b) = (home.path().join("a"), home.path().join("b"));
        fs::create_dir_all(a.join("in")).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("x.txt"), "one").unwrap();
        fs::write(a.join("in/y"), "two").unwrap();
        fs::write(b.join("x.txt"), "other").unwrap();
        let (no, tell) = (AtomicBool::new(false), |_: f32| {});
        let read = |p: &Path| fs::read_to_string(p).unwrap();

        run(Task::Copy, &[a.join("x.txt"), a.join("in")], &b, &no, &tell).unwrap();
        assert_eq!((read(&b.join("x.txt")).as_str(), read(&b.join("x (2).txt")).as_str(), read(&b.join("in/y")).as_str()), ("other", "one", "two"));
        run(Task::Copy, &[a.join("x.txt")], &a, &no, &tell).unwrap();
        assert_eq!(read(&a.join("x (2).txt")), "one", "beside itself");
        run(Task::Move, &[a.join("x.txt")], &a, &no, &tell).unwrap();
        assert!(a.join("x.txt").exists(), "where it is, it stays");
        run(Task::Move, &[a.join("x.txt")], &b, &no, &tell).unwrap();
        assert!(!a.join("x.txt").exists() && b.join("x (3).txt").exists());
        for task in [Task::Copy, Task::Move] {
            let e = run(task, &[a.clone()], &a.join("in"), &no, &tell).unwrap_err();
            assert_eq!((e.name.as_str(), e.why.kind()), ("a", io::ErrorKind::InvalidInput), "not into itself");
        }
        let before = fs::read_dir(&b).unwrap().count();
        let e = run(Task::Copy, &[a.clone()], &b, &AtomicBool::new(true), &tell).unwrap_err();
        assert_eq!((e.why.kind(), fs::read_dir(&b).unwrap().count()), (io::ErrorKind::Interrupted, before), "nothing is left of it");
        run(Task::Delete, &[a.clone(), b.join("in")], &b, &no, &tell).unwrap();
        assert!(!a.exists() && !b.join("in").exists());
        assert_eq!(size(&b), 11);
        assert_eq!(search(home.path(), "X (", 9, &|| false).len(), 2);
        assert_eq!(search(home.path(), "x", 1, &|| false).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_goes_and_what_it_shows_stays() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join("kept")).unwrap();
        fs::write(home.path().join("kept/x"), "x").unwrap();
        link(&home.path().join("kept"), &home.path().join("link")).unwrap();
        run(Task::Delete, &[home.path().join("link")], home.path(), &AtomicBool::new(false), &|_| {}).unwrap();
        assert!(home.path().join("kept/x").exists() && fs::symlink_metadata(home.path().join("link")).is_err());
    }

    #[test]
    fn names() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("a.b.txt"), "").unwrap();
        fs::write(home.path().join("a"), "").unwrap();
        assert_eq!((free(home.path(), "a.b.txt"), free(home.path(), "a")), (home.path().join("a.b (2).txt"), home.path().join("a (2)")));
        let ask = |n, old| check(home.path(), n, old);
        assert_eq!([ask("", None), ask("x/y", None), ask(".x", None), ask("..", None), ask("a", None)], [Err("empty"), Err("bad"), Err("bad"), Err("bad"), Err("taken")]);
        assert_eq!([ask("a", Some("a")), ask("Férias 2026", None)], [Ok(()); 2]);
    }
}
