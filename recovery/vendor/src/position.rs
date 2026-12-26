// SPDX-License-Identifier: MIT
//! Makes the small folder that the position chip's two programs run in, from
//! the phone's own partitions: `lhd`, which starts the chip, and `gpsd`,
//! which works out where the phone is.

use std::io;
use std::path::Path;

use crate::bytes::bad;
use crate::modem::{make, program, runtime, Files, Original, FROM_SYSTEM, FROM_VENDOR};

/// The image has a stand-in for this one: it belongs to a part of the
/// original system that isn't here.
pub const OURS: [&str; 1] = ["libcom.android.tethering.connectivity_native.so"];
const FILES: [&str; 6] = [
    "vendor/firmware/SensorHub.patch",
    "vendor/etc/gnss/lhd.conf",
    "vendor/etc/gnss/gps.xml",
    "vendor/build.prop",
    "system/build.prop",
    "system/etc/hosts",
];

fn gather(original: &Original) -> io::Result<Files> {
    let mut files = Files::new();
    for path in ["vendor/bin/hw/lhd", "vendor/bin/hw/gpsd"] {
        program(original, path, &FROM_VENDOR, &OURS, &mut files)?;
    }
    program(original, "system/bin/servicemanager", &FROM_SYSTEM, &OURS, &mut files)?;
    if !files["vendor/bin/hw/gpsd"].0.windows(7).any(|w| w == b"$pglirm") {
        return Err(bad("this isn't the position chip's program"));
    }
    for path in FILES {
        files.insert(path.into(), original.read(path)?);
    }
    runtime(original, &mut files)?;
    Ok(files)
}

/// Makes the folder at `out`, whole or not at all, and says how many files
/// it has. Beside it, `STUBS` names the libraries that are ours. Needs root;
/// `super` is only read.
pub fn position(super_path: &Path, out: &Path) -> io::Result<usize> {
    let count = make(super_path, out, gather, |_| Ok(()))?;
    std::fs::write(out.with_file_name("STUBS"), OURS.join("\n") + "\n")?;
    Ok(count)
}
