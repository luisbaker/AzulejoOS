// SPDX-License-Identifier: MIT
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use azulejo_image::{add, avb, conf, info, make, Result, MAX_INPUT};

const USAGE: &str = "\
Usage:
  azulejo-image make --ramdisk-from VENDOR.img --recovery PROGRAM --device-conf device.conf --out init_boot.img [--add DIR] [--key KEY.pem]
  azulejo-image info IMAGE

make   puts the recovery and a hooked copy of the base's /init in an init_boot
       image. VENDOR.img is the base's vendor_kernel_boot.img, or vendor_boot.img
       on phones that keep the initramfs there. DIR's files go to /azulejo/
       in the ramdisk. It never talks to a phone.
info   shows what is inside a boot or vendor boot image.";

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1).collect()) {
        Ok(text) => {
            // A closed pipe is no reason to panic
            let _ = std::io::stdout().write_all(text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("azulejo-image: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<OsString>) -> Result<String> {
    match args.first().and_then(|a| a.to_str()) {
        Some("make") => run_make(&args[1..]),
        Some("info") if args.len() == 2 => info::describe(&read(Path::new(&args[1]))?),
        Some("help" | "--help" | "-h") => Ok(format!("{USAGE}\n")),
        _ => Err(USAGE.into()),
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let fail = |e| format!("cannot read {}: {e}", path.display());
    if fs::metadata(path).map_err(fail)?.len() > MAX_INPUT {
        return Err(format!("{} is too large to be right", path.display()));
    }
    fs::read(path).map_err(fail)
}

fn run_make(args: &[OsString]) -> Result<String> {
    const NAMES: [&str; 6] = [
        "--ramdisk-from",
        "--recovery",
        "--device-conf",
        "--out",
        "--key",
        "--add",
    ];
    let mut values: [Option<PathBuf>; 6] = Default::default();
    for pair in args.chunks(2) {
        let name = pair[0].to_string_lossy();
        let slot = NAMES
            .iter()
            .position(|n| *n == name)
            .ok_or_else(|| format!("unknown option {name}\n{USAGE}"))?;
        let value = pair.get(1).ok_or_else(|| format!("{name} needs a value"))?;
        if values[slot].replace(value.into()).is_some() {
            return Err(format!("{name} is given twice"));
        }
    }
    let [vendor, program, device, out, key, dir] = values;
    let need = |value: Option<PathBuf>, n: usize| {
        value.ok_or_else(|| format!("{} is missing\n{USAGE}", NAMES[n]))
    };
    let (vendor, program) = (need(vendor, 0)?, need(program, 1)?);
    let (device, out) = (need(device, 2)?, need(out, 3)?);
    if let Ok(target) = out.canonicalize() {
        let inputs = [Some(&vendor), Some(&program), Some(&device), key.as_ref()];
        if inputs
            .into_iter()
            .flatten()
            .any(|i| i.canonicalize().is_ok_and(|i| i == target))
        {
            return Err("--out would overwrite one of the inputs".into());
        }
    }

    let text = String::from_utf8(read(&device)?)
        .map_err(|_| "device.conf is not UTF-8 text".to_string())?;
    let conf = conf::Conf::parse(&text)?;
    let mut notes = String::new();
    let mut files = Vec::new();
    if let Some(dir) = &dir {
        walk(dir, "", &mut files)?;
        if files.is_empty() {
            return Err(format!("--add: no files in {}", dir.display()));
        }
        notes.push_str(&format!("{} files added\n", files.len()));
    }
    let added = add::entries(files)?;
    let made = make(&read(&vendor)?, &read(&program)?, added, &conf, || {
        load_key(key.as_deref(), &out, &mut notes)
    })?;

    // Write beside, then rename: a full disk must not leave half an image
    let part = beside(&out, ".part");
    fs::write(&part, &made.image)
        .and_then(|()| fs::rename(&part, &out))
        .map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("cannot write {}: {e}", out.display())
        })?;
    let free = match made.free {
        Some(free) => format!("{free} bytes still free in the partition"),
        None => {
            "no AVB footer asked for in device.conf, so the partition's size is not known: check it"
                .into()
        }
    };
    Ok(format!(
        "{notes}{}: recovery init_boot for {}, {} bytes of content, {free}\n",
        out.display(),
        conf.codename,
        made.content
    ))
}

/// Every file under `dir`, with its path from there. No links: what one
/// points to may be anywhere on this computer.
fn walk(dir: &Path, prefix: &str, files: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
    let fail = |e| format!("cannot read {}: {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        let (path, kind) = (entry.path(), entry.file_type().map_err(fail)?);
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("{}: not a usable name", path.display()))?;
        let name = format!("{prefix}{name}");
        if kind.is_dir() {
            walk(&path, &format!("{name}/"), files)?;
        } else if kind.is_file() {
            files.push((name, read(&path)?));
        } else {
            return Err(format!("{}: not a plain file or folder", path.display()));
        }
    }
    Ok(())
}

fn beside(out: &Path, suffix: &str) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The key given, or the one saved beside the output, or a new one.
fn load_key(given: Option<&Path>, out: &Path, notes: &mut String) -> Result<avb::Key> {
    let saved = beside(out, ".key.pem");
    let path = given.unwrap_or(&saved);
    if given.is_some() || path.exists() {
        let pem = String::from_utf8(read(path)?)
            .map_err(|_| format!("{} is not a PEM file", path.display()))?;
        if given.is_none() {
            notes.push_str(&format!(
                "signing with the key saved earlier: {}\n",
                path.display()
            ));
        }
        return avb::Key::from_pem(&pem).map_err(|e| format!("{}: {e}", path.display()));
    }
    let key = avb::Key::generate()?;
    let pem = key.to_pem()?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut file| file.write_all(pem.as_bytes()))
        .map_err(|e| format!("cannot save the key as {}: {e}", path.display()))?;
    notes.push_str(&format!(
        "made a new signing key: {}\n  Keep it to get the same bytes again. It protects nothing: an unlocked phone takes any key.\n",
        path.display()
    ));
    Ok(key)
}
