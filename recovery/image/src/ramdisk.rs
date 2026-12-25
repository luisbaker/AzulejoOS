// SPDX-License-Identifier: MIT
//! Unpacks a ramdisk: lz4 legacy, gzip or plain cpio, possibly several
//! streams one after the other.

use std::io::Read;

use crate::{cpio, lz4, Result};

/// Refuse to unpack more than this: a bad file must not eat all memory.
pub const MAX_UNPACKED: usize = 512 << 20;

pub fn unpack(data: &[u8]) -> Result<Vec<cpio::Entry>> {
    let mut entries = Vec::new();
    let mut rest = data;
    let mut budget = MAX_UNPACKED;
    loop {
        // Zero padding between streams
        let start = rest.iter().position(|&b| b != 0).unwrap_or(rest.len());
        rest = &rest[start..];
        if rest.is_empty() {
            return Ok(entries);
        }
        let unpacked;
        if rest.starts_with(&lz4::MAGIC) {
            (unpacked, rest) = lz4::decompress(rest, budget)?;
        } else if rest.starts_with(&[0x1f, 0x8b]) {
            (unpacked, rest) = gunzip(rest, budget)?;
        } else if rest.starts_with(b"07070") {
            // Plain cpio: the reader follows concatenated archives itself
            entries.extend(cpio::read(rest)?);
            return Ok(entries);
        } else {
            return Err(format!(
                "unknown ramdisk compression (starts with {:02x?})",
                &rest[..rest.len().min(4)]
            ));
        }
        budget -= unpacked.len();
        entries.extend(cpio::read(&unpacked)?);
    }
}

fn gunzip(data: &[u8], budget: usize) -> Result<(Vec<u8>, &[u8])> {
    let mut decoder = flate2::bufread::GzDecoder::new(data);
    let mut out = Vec::new();
    decoder
        .by_ref()
        .take(budget as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("gzip ramdisk is damaged: {e}"))?;
    if out.len() > budget {
        return Err("the ramdisk unpacks to more than 512 MiB".into());
    }
    Ok((out, decoder.into_inner()))
}
