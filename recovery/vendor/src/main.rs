// SPDX-License-Identifier: MIT
//! azulejo-vendor PATH_TO_SUPER [OUT_DIR]
//! azulejo-vendor --modem PATH_TO_SUPER OUT_DIR
//! azulejo-vendor --position PATH_TO_SUPER OUT_DIR
//! azulejo-vendor --speakers PATH_TO_SUPER OUT_DIR
//!
//! Lists the partitions in `super` and the Wi-Fi firmware in the vendor
//! one. Writes the files only when given a directory for them. With
//! `--modem`, makes the folder that the modem's programs run in.

use std::fs::File;
use std::io;
use std::path::Path;
use std::process::ExitCode;

use azulejo_vendor::Super;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (path, out) = match args.as_slice() {
        [what, path, out] if what == "--modem" => return end(modem(Path::new(path), Path::new(out))),
        [what, path, out] if what == "--position" => return end(position(Path::new(path), Path::new(out))),
        [what, path, out] if what == "--speakers" => return end(speakers(Path::new(path), Path::new(out))),
        [what, ..] if what == "--speakers" => {
            eprintln!("usage: azulejo-vendor --speakers PATH_TO_SUPER OUT_DIR");
            return ExitCode::from(2);
        }
        [path] => (Path::new(path), None),
        [path, out] => (Path::new(path), Some(Path::new(out))),
        _ => {
            eprintln!("usage: azulejo-vendor PATH_TO_SUPER [OUT_DIR]\n       azulejo-vendor --modem PATH_TO_SUPER OUT_DIR\n       azulejo-vendor --position PATH_TO_SUPER OUT_DIR\n       azulejo-vendor --speakers PATH_TO_SUPER OUT_DIR");
            return ExitCode::from(2);
        }
    };
    end(run(path, out))
}

#[cfg(target_os = "linux")]
fn speakers(path: &Path, out: &Path) -> io::Result<()> {
    azulejo_vendor::speakers(path, out)
}

#[cfg(not(target_os = "linux"))]
fn speakers(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "reading the files needs Linux"))
}

fn end(done: io::Result<()>) -> ExitCode {
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("azulejo-vendor: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &Path, out: Option<&Path>) -> io::Result<()> {
    let sup = Super::open(File::open(path)?)?;
    for p in sup.partitions() {
        println!("{:24} {:>12} bytes, {} extents", p.name, p.size, p.extent_count());
    }
    for r in sup.vendors()? {
        println!("{} is at {}, {} bytes", r.name, r.offset, r.len);
    }
    files(path, out)
}

#[cfg(target_os = "linux")]
fn files(path: &Path, out: Option<&Path>) -> io::Result<()> {
    use azulejo_vendor::{collect, inspect, Check};
    let found = match out {
        Some(out) => collect(path, out)?,
        None => inspect(path)?,
    };
    for f in found {
        let note = match f.check {
            Check::Known => "a known build",
            Check::Different => "NOT a known build",
            Check::NoReference => "no known hash to compare",
        };
        println!("{}  {} -> {} ({} bytes, {note})", f.sha256, f.source, f.name, f.size);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn modem(path: &Path, out: &Path) -> io::Result<()> {
    println!("{} files", azulejo_vendor::modem(path, out)?);
    Ok(())
}

#[cfg(target_os = "linux")]
fn position(path: &Path, out: &Path) -> io::Result<()> {
    println!("{} files", azulejo_vendor::position(path, out)?);
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn position(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "reading the files needs Linux"))
}

#[cfg(not(target_os = "linux"))]
fn modem(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "reading the files needs Linux"))
}

#[cfg(not(target_os = "linux"))]
fn files(_: &Path, _: Option<&Path>) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "reading the files needs Linux"))
}
