// SPDX-License-Identifier: MIT
//! The "legacy" lz4 container the kernel reads: a magic number, then blocks
//! of up to 8 MiB, each with its compressed size in front.
//!
//! The compressor searches for the cheapest encoding of each block instead
//! of a quick one: init_boot is a small partition and the image is made once.

use crate::bytes::{le32, slice};
use crate::Result;

pub const MAGIC: [u8; 4] = 0x184C_2102u32.to_le_bytes();
const BLOCK: usize = 8 << 20;
/// The most a block of 8 MiB can take when it does not compress.
const MAX_PACKED: usize = BLOCK + BLOCK / 255 + 16;

/// Unpacks one stream (or several lz4 ones back to back) and returns what
/// follows it.
pub fn decompress(data: &[u8], budget: usize) -> Result<(Vec<u8>, &[u8])> {
    let mut out: Vec<u8> = Vec::new();
    let mut at = MAGIC.len();
    while at < data.len() {
        if data[at..].len() < 4 && data[at..].iter().all(|&b| b == 0) {
            break;
        }
        let size = le32(data, at, "lz4 block size")? as usize;
        if data[at..].starts_with(&MAGIC) {
            at += 4;
            continue;
        }
        // Padding, or an uncompressed archive after this stream
        if size == 0 || data[at..].starts_with(b"0707") {
            break;
        }
        if size > MAX_PACKED {
            return Err(format!(
                "lz4 block at offset {at} claims {size} bytes, more than a block can have"
            ));
        }
        let packed = slice(data, at + 4, size, "lz4 block")?;
        let block = lz4_flex::block::decompress(packed, BLOCK)
            .map_err(|e| format!("lz4 block at offset {at} is damaged: {e}"))?;
        if out.len() + block.len() > budget {
            return Err("the ramdisk unpacks to more than 512 MiB".into());
        }
        out.extend_from_slice(&block);
        at += 4 + size;
    }
    Ok((out, &data[at..]))
}

pub fn compress(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    for block in data.chunks(BLOCK) {
        let packed = compress_block(block);
        // A phone that cannot unpack its ramdisk does not boot: check the
        // encoder against an independent decoder every time.
        if lz4_flex::block::decompress(&packed, block.len())
            .ok()
            .as_deref()
            != Some(block)
        {
            return Err("internal error: the lz4 encoder wrote a bad block".into());
        }
        out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        out.extend_from_slice(&packed);
    }
    Ok(out)
}

const MIN_MATCH: usize = 4;
/// Format rules: the last 5 bytes are literals, and no match starts in the
/// last 12.
const END_LITERALS: usize = 5;
const END_NO_MATCH: usize = 12;
const WINDOW: usize = 65535;
const MAX_TRIES: usize = 4096;
/// A match this long is good enough to stop searching.
const NICE: usize = 512;

#[derive(Clone, Copy, Default)]
struct Match {
    len: u32,
    distance: u16,
}

fn common(data: &[u8], a: usize, b: usize, end: usize) -> usize {
    data[a..]
        .iter()
        .zip(&data[b..end])
        .take_while(|(x, y)| x == y)
        .count()
}

/// The longest match at every position.
fn find_matches(data: &[u8]) -> Vec<Match> {
    let n = data.len();
    let mut found = vec![Match::default(); n];
    if n <= END_NO_MATCH {
        return found;
    }
    const NONE: u32 = u32::MAX;
    const HASH_BITS: u32 = 17;
    let mut head = vec![NONE; 1 << HASH_BITS];
    let mut previous = vec![NONE; n];
    let end = n - END_LITERALS;
    for i in 0..=n - END_NO_MATCH {
        let word = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
        let hash = (word.wrapping_mul(2_654_435_761) >> (32 - HASH_BITS)) as usize;
        let first = head[hash];
        previous[i] = first;
        head[hash] = i as u32;

        // Inside a long match the rest of it is still a match
        if i > 0 && found[i - 1].len as usize > NICE {
            found[i] = Match {
                len: found[i - 1].len - 1,
                distance: found[i - 1].distance,
            };
            continue;
        }
        let (mut best, mut distance) = (MIN_MATCH - 1, 0);
        let mut candidate = first;
        for _ in 0..MAX_TRIES {
            if candidate == NONE || i - candidate as usize > WINDOW || i + best >= end {
                break;
            }
            let c = candidate as usize;
            if data[c + best] == data[i + best] {
                let len = common(data, c, i, end);
                if len > best {
                    (best, distance) = (len, i - c);
                    if len >= NICE {
                        break;
                    }
                }
            }
            candidate = previous[c];
        }
        if distance > 0 {
            found[i] = Match {
                len: best as u32,
                distance: distance as u16,
            };
        }
    }
    found
}

/// Extra bytes that a length takes beyond the 4 bits in the token.
fn extra(length: usize) -> u32 {
    if length < 15 {
        0
    } else {
        ((length - 15) / 255 + 1) as u32
    }
}

fn compress_block(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    let mut choice = find_matches(data);

    // From the end back: the cheapest encoding of data[i..]. A length of 0
    // in `choice` means a literal.
    let mut cost = vec![0u32; n + 1];
    let mut literals = 0usize; // length of the literal run that starts at i + 1
    for i in (0..n).rev() {
        let run = literals + 1;
        let mut best = cost[i + 1] + 1 + extra(run) - extra(literals);
        let longest = choice[i].len as usize;
        let mut taken = 0;
        let mut consider = |len: usize| {
            let c = 3 + extra(len - MIN_MATCH) + cost[i + len];
            if c <= best {
                (best, taken) = (c, len);
            }
        };
        if longest >= MIN_MATCH {
            (MIN_MATCH..=longest.min(NICE)).for_each(&mut consider);
            consider(longest);
        }
        cost[i] = best;
        choice[i].len = taken as u32;
        literals = if taken == 0 { run } else { 0 };
    }

    let mut out = Vec::with_capacity(cost[0] as usize + 1);
    let mut start = 0;
    let mut i = 0;
    while i < n {
        let m = choice[i];
        if m.len == 0 {
            i += 1;
            continue;
        }
        put_sequence(&mut out, &data[start..i], Some(m));
        i += m.len as usize;
        start = i;
    }
    put_sequence(&mut out, &data[start..], None);
    out
}

fn put_sequence(out: &mut Vec<u8>, literals: &[u8], m: Option<Match>) {
    let match_code = m.map_or(0, |m| m.len as usize - MIN_MATCH);
    out.push(((literals.len().min(15) << 4) | match_code.min(15)) as u8);
    put_length(out, literals.len());
    out.extend_from_slice(literals);
    if let Some(m) = m {
        out.extend_from_slice(&m.distance.to_le_bytes());
        put_length(out, match_code);
    }
}

fn put_length(out: &mut Vec<u8>, length: usize) {
    if length >= 15 {
        let rest = length - 15;
        out.resize(out.len() + rest / 255, 255);
        out.push((rest % 255) as u8);
    }
}
