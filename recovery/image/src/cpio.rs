// SPDX-License-Identifier: MIT
//! The "newc" cpio format of an initramfs.

use crate::bytes::slice;
use crate::Result;

const HEADER: usize = 110;
const TRAILER: &str = "TRAILER!!!";
const TYPE_MASK: u32 = 0o170000;
const REGULAR: u32 = 0o100000;
const DIRECTORY: u32 = 0o040000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub mode: u32,
    pub data: Vec<u8>,
}

impl Entry {
    /// An executable file.
    pub fn file(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.into(),
            mode: REGULAR | 0o755,
            data: data.into(),
        }
    }

    pub fn dir(name: &str) -> Self {
        Self {
            name: name.into(),
            mode: DIRECTORY | 0o755,
            data: Vec::new(),
        }
    }

    pub fn is_file(&self) -> bool {
        self.mode & TYPE_MASK == REGULAR
    }
}

/// Reads one or more archives, one after the other, zero padding between.
pub fn read(data: &[u8]) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut at = 0;
    let mut open = false;
    loop {
        if !open {
            while data.get(at) == Some(&0) {
                at += 1;
            }
            if at == data.len() {
                return Ok(entries);
            }
        }
        let header = slice(data, at, HEADER, "cpio header")?;
        if !matches!(&header[..6], b"070701" | b"070702") {
            return Err(format!("not a newc cpio header at offset {at}"));
        }
        let field = |n: usize| -> Result<u32> {
            let hex = &header[6 + n * 8..14 + n * 8];
            // from_str_radix alone would take a sign
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return Err(format!("cpio header at offset {at}: bad number"));
            }
            u32::from_str_radix(&String::from_utf8_lossy(hex), 16).map_err(|e| e.to_string())
        };
        let (mode, size, name_size) = (field(1)?, field(6)? as usize, field(11)? as usize);
        // Offsets are padded to 4 from the start of the archive, and every
        // archive here starts on a multiple of 4, as the kernel requires.
        if at % 4 != 0 {
            return Err(format!(
                "cpio archive at offset {at} is not aligned to 4 bytes"
            ));
        }
        let name = slice(data, at + HEADER, name_size, "cpio name")?;
        let Some((0, name)) = name.split_last() else {
            return Err(format!(
                "cpio header at offset {at}: the name does not end in NUL"
            ));
        };
        let name = String::from_utf8_lossy(name).into_owned();
        let body = (at + HEADER + name_size).next_multiple_of(4);
        let content = slice(data, body, size, &format!("cpio entry {name:?}"))?;
        // The last entry's padding may be cut off
        at = (body + size).next_multiple_of(4).min(data.len());
        open = name != TRAILER;
        if open {
            entries.push(Entry {
                name: normal(&name),
                mode,
                data: content.to_vec(),
            });
        }
    }
}

/// "./init", "/init" and "init" are one file to the kernel.
fn normal(name: &str) -> String {
    let parts: Vec<_> = name
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// The content of the regular file `name`: the last one wins, as in the kernel.
pub fn last_file<'a>(entries: &'a [Entry], name: &str) -> Result<&'a [u8]> {
    match entries.iter().rev().find(|e| e.name == name) {
        None => Err(format!(
            "the vendor ramdisk has no /{name}: is this the base's initramfs?"
        )),
        Some(e) if !e.is_file() || e.data.is_empty() => Err(format!(
            "/{name} in the vendor ramdisk is not a regular file with content"
        )),
        Some(e) => Ok(&e.data),
    }
}

/// Writes one archive: sorted, owned by root, times 0, so that the same
/// files always give the same bytes.
pub fn write(entries: &[Entry]) -> Result<Vec<u8>> {
    let mut sorted: Vec<_> = entries.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out = Vec::new();
    for (n, e) in sorted.iter().enumerate() {
        let links = if e.is_file() { 1 } else { 2 };
        put(&mut out, n + 1, e.mode, links, &e.name, &e.data)?;
    }
    put(&mut out, 0, 0, 1, TRAILER, &[])?;
    crate::bytes::pad(&mut out, 512);
    Ok(out)
}

fn put(
    out: &mut Vec<u8>,
    ino: usize,
    mode: u32,
    links: u32,
    name: &str,
    data: &[u8],
) -> Result<()> {
    let size = u32::try_from(data.len()).map_err(|_| format!("{name} is too large"))?;
    let name_size = name.len() + 1;
    // ino mode uid gid nlink mtime size dev(2) rdev(2) namesize check
    out.extend_from_slice(
        format!(
            "070701{ino:08x}{mode:08x}{0:08x}{0:08x}{links:08x}{0:08x}{size:08x}\
             {0:08x}{0:08x}{0:08x}{0:08x}{name_size:08x}{0:08x}",
            0
        )
        .as_bytes(),
    );
    out.extend_from_slice(name.as_bytes());
    out.push(0);
    crate::bytes::pad(out, 4);
    out.extend_from_slice(data);
    crate::bytes::pad(out, 4);
    Ok(())
}
