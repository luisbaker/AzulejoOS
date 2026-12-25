// SPDX-License-Identifier: MIT
//! Checks that the recovery program can run in the initramfs at all.

use crate::bytes::slice;
use crate::Result;

const AARCH64: u16 = 183;
const PT_INTERP: u32 = 3;

pub fn check(program: &[u8]) -> Result<()> {
    let bad = |why: &str| {
        format!("the recovery program must be a static 64-bit ARM Linux program: {why}")
    };
    // 64-bit, little endian
    if !program.starts_with(b"\x7fELF\x02\x01") {
        return Err(bad("this is not a 64-bit ELF file"));
    }
    let header = slice(program, 0, 64, "ELF header")?;
    let half = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
    if half(18) != AARCH64 {
        return Err(bad(&format!("this one is for machine {}", half(18))));
    }
    let table = crate::bytes::index(crate::bytes::le64(header, 32, "ELF header")?, "ELF header")?;
    let (size, count) = (usize::from(half(54)), usize::from(half(56)));
    if size < 56 || count == 0 {
        return Err(bad("it has no program headers"));
    }
    let headers = slice(program, table, size * count, "ELF program headers")?;
    if headers
        .chunks(size)
        .any(|h| h[..4] == PT_INTERP.to_le_bytes())
    {
        return Err(bad("this one needs a dynamic loader"));
    }
    Ok(())
}
