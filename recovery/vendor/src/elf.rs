// SPDX-License-Identifier: MIT
//! What a 64-bit program or library asks for: its loader and libraries.

use std::io;

use crate::bytes::{add, bad, le16, le32, le64, slice};

const LOAD: u32 = 1;
const DYNAMIC: u32 = 2;
const INTERPRETER: u32 = 3;
const NEEDED: u64 = 1;
const STRINGS: u64 = 5;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Needs {
    pub loader: Option<String>,
    pub libraries: Vec<String>,
}

fn text(b: &[u8], at: u64) -> io::Result<String> {
    let rest = usize::try_from(at).ok().and_then(|at| b.get(at..)).ok_or_else(|| bad("a name is outside the file"))?;
    let end = rest.iter().take(4096).position(|c| *c == 0).ok_or_else(|| bad("a name has no end"))?;
    String::from_utf8(rest[..end].to_vec()).map_err(|_| bad("a name isn't text"))
}

/// Nothing for a file that isn't ELF, such as a script.
pub fn needs(b: &[u8]) -> io::Result<Needs> {
    if !b.starts_with(b"\x7fELF") {
        return Ok(Needs::default());
    }
    if slice(b, 4, 2)? != [2, 1] {
        return Err(bad("not a 64-bit little endian ELF file"));
    }
    let (table, size, count) = (le64(b, 32)? as usize, le16(b, 54)? as usize, le16(b, 56)? as usize);
    if size < 56 {
        return Err(bad("strange program headers"));
    }
    // (type, offset, address, size in the file)
    let mut parts = Vec::new();
    for i in 0..count {
        let at = table.checked_add(i * size).ok_or_else(|| bad("an address is too large"))?;
        let h = slice(b, at, 56)?;
        parts.push((le32(h, 0)?, le64(h, 8)?, le64(h, 16)?, le64(h, 32)?));
    }
    let mut needs = Needs::default();
    if let Some(&(_, offset, ..)) = parts.iter().find(|p| p.0 == INTERPRETER) {
        needs.loader = Some(text(b, offset)?);
    }
    let Some(&(_, offset, _, len)) = parts.iter().find(|p| p.0 == DYNAMIC) else { return Ok(needs) };
    let (mut names, mut strings) = (Vec::new(), None);
    for entry in slice(b, offset as usize, len as usize)?.as_chunks::<16>().0 {
        match (le64(entry, 0)?, le64(entry, 8)?) {
            (0, _) => break,
            (NEEDED, name) => names.push(name),
            (STRINGS, address) => strings = Some(address),
            _ => {}
        }
    }
    if names.is_empty() {
        return Ok(needs);
    }
    let address = strings.ok_or_else(|| bad("libraries without names"))?;
    let start = parts
        .iter()
        .find(|p| p.0 == LOAD && address >= p.2 && address - p.2 < p.3)
        .map(|p| add(p.1, address - p.2))
        .ok_or_else(|| bad("the names aren't in the file"))??;
    for name in names {
        needs.libraries.push(text(b, add(start, name)?)?);
    }
    Ok(needs)
}
