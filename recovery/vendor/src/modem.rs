// SPDX-License-Identifier: MIT
//! Makes the small folder that the modem's two programs run in,
//! from the phone's own partitions: `cbd`, which starts the modem, `rfsd`,
//! which serves its files, a shell for `cbd`, and what those link to.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use crate::bytes::bad;
use crate::linux::{context, Mount};
use crate::{apex, elf, Super};

const RUNTIME: &str = "apex/com.android.runtime";
const LOADER: &str = "apex/com.android.runtime/bin/linker64";
/// Their own C library: always from the runtime.
const BIONIC: [&str; 4] = ["libc.so", "libm.so", "libdl.so", "libdl_android.so"];
pub(crate) const FROM_VENDOR: [&str; 3] = ["vendor/lib64", "vendor/lib64/hw", "system/lib64"];
pub(crate) const FROM_SYSTEM: [&str; 2] = ["system/lib64", "vendor/lib64"];
const FILES: [&str; 5] = [
    "vendor/build.prop",
    "system/build.prop",
    "vendor/etc/fstab.modem",
    "vendor/etc/init/cbd.rc",
    "vendor/etc/init/rfsd.rc",
];
/// How the networks want the modem set up; it reads these through `rfsd`.
const NETWORKS: &str = "vendor/firmware/carrierconfig";
/// What it can do on 5G; it asks our modem service for these.
const ABILITIES: &str = "vendor/firmware/uecapconfig";
/// What `cbd` runs through the shell.
const TOYBOX: [&str; 8] = ["tar", "timeout", "gunzip", "mkdir", "chmod", "rm", "cp", "mv"];
const MAX_FILE: u64 = 64 << 20;

/// The three partitions, unmounted in this order.
pub(crate) struct Original {
    runtime: Mount,
    system: Mount,
    vendor: Mount,
}

impl Original {
    /// Where a path of the folder is on this system, after its links.
    pub(crate) fn find(&self, path: &str) -> io::Result<PathBuf> {
        let mut path = PathBuf::from(path);
        for _ in 0..8 {
            let (root, rest) = if let Ok(rest) = path.strip_prefix(RUNTIME) {
                (self.runtime.root().to_path_buf(), rest)
            } else if let Ok(rest) = path.strip_prefix("vendor") {
                (self.vendor.root().to_path_buf(), rest)
            } else if let Ok(rest) = path.strip_prefix("system") {
                (self.system.root().join("system"), rest)
            } else {
                return Err(bad(format!("{} is in no partition", path.display())));
            };
            let real = root.join(rest);
            if !fs::symlink_metadata(&real)?.is_symlink() {
                if !real.canonicalize()?.starts_with(root.canonicalize()?) {
                    return Err(bad("a link leaves the partition"));
                }
                return Ok(real);
            }
            path = plain(&path.parent().unwrap_or(Path::new("")).join(fs::read_link(&real)?))?;
        }
        Err(bad("too many links"))
    }

    pub(crate) fn read(&self, path: &str) -> io::Result<(Vec<u8>, bool)> {
        let get = || {
            let real = self.find(path)?;
            let about = fs::metadata(&real)?;
            if !about.is_file() || about.len() > MAX_FILE {
                return Err(bad("not a file of a usual size"));
            }
            Ok((fs::read(&real)?, about.permissions().mode() & 0o111 != 0))
        };
        get().map_err(|e| context(path, e))
    }
}

/// Without a leading slash or "..".
fn plain(path: &Path) -> io::Result<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::RootDir => out.clear(),
            Component::ParentDir if !out.pop() => return Err(bad("a link leaves the partition")),
            Component::Normal(name) => out.push(name),
            _ => {}
        }
    }
    Ok(out)
}

/// The folder's files: path, content, and whether it is a program.
pub(crate) type Files = BTreeMap<String, (Vec<u8>, bool)>;

/// A program and every library that it needs, and those need, but for the
/// ones that we have a stand-in for.
pub(crate) fn program(original: &Original, path: &str, places: &[&str], ours: &[&str], files: &mut Files) -> io::Result<()> {
    let (mut todo, mut seen) = (vec![path.to_string()], BTreeSet::new());
    while let Some(path) = todo.pop() {
        let (data, run) = original.read(&path)?;
        for name in elf::needs(&data).map_err(|e| context(&path, e))?.libraries {
            if !seen.insert(name.clone()) || BIONIC.contains(&name.as_str()) || ours.contains(&name.as_str()) {
                continue;
            }
            if name.contains('/') {
                return Err(bad(format!("{path} needs {name:?}")));
            }
            let place = places.iter().map(|p| format!("{p}/{name}")).find(|p| original.find(p).is_ok());
            todo.push(place.ok_or_else(|| bad(format!("{path} needs {name}, which isn't there")))?);
        }
        files.insert(path, (data, run));
    }
    Ok(())
}

fn folder(original: &Original, path: &str, files: &mut Files) -> io::Result<()> {
    for entry in fs::read_dir(original.find(path)?)? {
        let entry = entry?;
        let name = entry.file_name().into_string().map_err(|_| bad("a name isn't text"))?;
        let path = format!("{path}/{name}");
        if entry.file_type()?.is_dir() {
            folder(original, &path, files)?;
        } else {
            let data = original.read(&path)?;
            files.insert(path, data);
        }
    }
    Ok(())
}

fn gather(original: &Original) -> io::Result<Files> {
    let mut files = Files::new();
    for path in ["vendor/bin/cbd", "vendor/bin/rfsd"] {
        program(original, path, &FROM_VENDOR, &[], &mut files)?;
    }
    for path in ["system/bin/sh", "system/bin/toybox"] {
        program(original, path, &FROM_SYSTEM, &[], &mut files)?;
    }
    let has = |path: &str, what: &[u8]| files[path].0.windows(what.len()).any(|w| w == what);
    if !has("vendor/bin/cbd", b"CP Boot Daemon") || !has("vendor/bin/rfsd", b"/dev/umts_rfs0") {
        return Err(bad("these aren't the modem's programs"));
    }
    for path in FILES {
        files.insert(path.into(), original.read(path)?);
    }
    folder(original, NETWORKS, &mut files)?;
    // A modem without 5G has none.
    if original.find(ABILITIES).is_ok() {
        folder(original, ABILITIES, &mut files)?;
    }
    runtime(original, &mut files)?;
    Ok(files)
}

/// What every program of theirs starts with.
pub(crate) fn runtime(original: &Original, files: &mut Files) -> io::Result<()> {
    files.insert(LOADER.into(), original.read(LOADER)?);
    for name in BIONIC {
        let path = format!("{RUNTIME}/lib64/bionic/{name}");
        let data = original.read(&path)?;
        files.insert(path, data);
    }
    Ok(())
}

pub(crate) fn write(files: &Files, out: &Path) -> io::Result<()> {
    for (path, (data, run)) in files {
        let to = out.join(path);
        fs::create_dir_all(to.parent().unwrap_or(out))?;
        fs::write(&to, data)?;
        fs::set_permissions(&to, fs::Permissions::from_mode(if *run { 0o755 } else { 0o644 }))?;
    }
    fs::create_dir_all(out.join("system/bin/bootstrap"))?;
    fs::create_dir_all(out.join("system/lib64"))?;
    let loader = format!("/{LOADER}");
    symlink(&loader, out.join("system/bin/linker64"))?;
    symlink(&loader, out.join("system/bin/bootstrap/linker64"))?;
    for name in BIONIC {
        symlink(format!("/{RUNTIME}/lib64/bionic/{name}"), out.join("system/lib64").join(name))?;
    }
    Ok(())
}

fn finish(out: &Path) -> io::Result<()> {
    // There even when empty: it says that they were looked for.
    fs::create_dir_all(out.join(ABILITIES))?;
    for name in TOYBOX {
        symlink("toybox", out.join("system/bin").join(name))?;
    }
    symlink("/system/bin/toybox", out.join("vendor/bin/tar"))
}

/// Makes the folder at `out`, whole or not at all, and says how many files
/// it has. Needs root. `super` is only read.
pub fn modem(super_path: &Path, out: &Path) -> io::Result<usize> {
    make(super_path, out, gather, finish)
}

/// A folder of `gather`'s files, from the first side of `super` that has them.
pub(crate) fn make(super_path: &Path, out: &Path, gather: fn(&Original) -> io::Result<Files>, finish: fn(&Path) -> io::Result<()>) -> io::Result<usize> {
    let back = File::open(super_path).map_err(|e| context("super", e))?;
    let sup = Super::open(&back)?;
    let mut errors = Vec::new();
    for vendor in sup.vendors()? {
        // The two sides of the same system belong together.
        let name = vendor.name.replace("vendor", "system");
        let of = sup.partitions().into_iter().filter(|p| p.name == name && p.size > 0);
        for system in of.map(|p| sup.region(&p)) {
            let get = || {
                let vendor = Mount::new(&back, &vendor)?;
                let system = Mount::new(&back, &system?)?;
                let apex = File::open(system.root().join("system").join(format!("{RUNTIME}.apex")))?;
                let size = apex.metadata()?.len();
                let runtime = Mount::new(&apex, &apex::payload(&mut apex.try_clone()?, size)?)?;
                gather(&Original { runtime, system, vendor })
            };
            match get() {
                Ok(files) => {
                    let part = out.with_extension("part");
                    let _ = fs::remove_dir_all(&part);
                    write(&files, &part)?;
                    finish(&part)?;
                    if out.exists() {
                        fs::remove_dir_all(out)?;
                    }
                    fs::rename(&part, out)?;
                    return Ok(files.len());
                }
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, format!("the programs aren't there: {}", errors.join("; "))))
}
