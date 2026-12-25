// SPDX-License-Identifier: MIT
//! Files that go beside the recovery program, under `/azulejo/`.

use std::collections::BTreeSet;

use crate::{cpio::Entry, Result, RECOVERY_PATH};

/// Turns (path from the folder, content) into ramdisk entries, with their
/// folders. Programs and scripts are made executable by what they contain:
/// Windows has no such mode, and the image must be the same from there.
pub fn entries(files: Vec<(String, Vec<u8>)>) -> Result<Vec<Entry>> {
    let mut out = Vec::new();
    let (mut seen, mut dirs) = (BTreeSet::new(), BTreeSet::new());
    for (path, data) in files {
        let safe = path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-+,".contains(&b))
        });
        if !safe {
            return Err(format!("cannot add {path:?}: only plain relative paths of letters, digits and ._-+, that start with no dot"));
        }
        let name = format!("azulejo/{path}");
        if name == RECOVERY_PATH {
            return Err("cannot add \"recovery\": that is the recovery program's place".into());
        }
        for (at, _) in name.match_indices('/').skip(1) {
            dirs.insert(name[..at].to_string());
        }
        if data.starts_with(b"#!") && data.contains(&b'\r') {
            return Err(format!(
                "{path} has Windows line endings, so it cannot run on the phone"
            ));
        }
        let program = data.starts_with(b"#!") || is_program(&data);
        let mut entry = Entry::file(&name, &data);
        if !program {
            entry.mode = 0o100644;
        }
        if !seen.insert(name) {
            return Err(format!("{path} is there twice"));
        }
        out.push(entry);
    }
    if let Some(both) = dirs
        .iter()
        .find(|d| seen.contains(*d) || *d == RECOVERY_PATH)
    {
        return Err(format!("{both} is both a file and a folder"));
    }
    out.extend(dirs.iter().map(|d| Entry::dir(d)));
    Ok(out)
}

/// An ELF file to start; kernel modules are ELF too, but of another type.
fn is_program(data: &[u8]) -> bool {
    data.starts_with(b"\x7fELF") && matches!(data.get(16), Some(2 | 3))
}
