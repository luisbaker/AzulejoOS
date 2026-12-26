// SPDX-License-Identifier: MIT
//! What the modem can do on 5G. At each start it asks the phone for files
//! that list the bands it may join together, on a channel of its own, and
//! remembers what it got until the next start. Without them it still joins
//! 5G, but no data comes through. The files are the phone's own. The layout
//! of the messages was found by Omamobile's contributors: see NOTICE.

use std::{env, fs, path::PathBuf};

const HERE: &str = "/usr/lib/omamobile-vendor/modem/root/vendor/firmware/uecapconfig";
const WILDCARD: &str = "WILDCARD.binarypb";
/// The modem's number for that folder, and for these messages.
const FOLDER: u64 = 3;
const MESSAGE: u32 = 12;
const LARGEST: usize = 4 << 20;
const BAD_REQUEST: (u64, u64) = (3, 3);
const NO_FILE: (u64, u64) = (5, 2);

enum Value<'a> { Number(u64), Bytes(&'a [u8]) }

fn number(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&b, rest) = data.split_first()?;
        *data = rest;
        value |= ((b & 0x7f) as u64) << shift;
        if b < 0x80 { return Some(value) }
    }
    None
}

/// The fields of a message in protocol buffers.
fn fields(mut data: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let mut out = vec![];
    while !data.is_empty() {
        let key = number(&mut data)?;
        let mut take = |n: usize| { let (a, b) = data.split_at_checked(n)?; data = b; Some(a) };
        let value = match key & 7 {
            0 => Value::Number(number(&mut data)?),
            1 => Value::Number(u64::from_le_bytes(take(8)?.try_into().ok()?)),
            5 => Value::Number(u32::from_le_bytes(take(4)?.try_into().ok()?) as u64),
            2 => { let n = number(&mut data)?; let (a, b) = data.split_at_checked(usize::try_from(n).ok()?)?; data = b; Value::Bytes(a) }
            _ => return None,
        };
        out.push((key >> 3, value));
    }
    Some(out)
}
fn find_number(fields: &[(u64, Value)], of: u64) -> Option<u64> { fields.iter().rev().find_map(|(n, v)| match v { Value::Number(v) if *n == of => Some(*v), _ => None }) }
fn find_bytes<'a>(fields: &[(u64, Value<'a>)], of: u64) -> Option<&'a [u8]> { fields.iter().rev().find_map(|(n, v)| match v { Value::Bytes(v) if *n == of => Some(*v), _ => None }) }

fn put_number(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 { out.push(value as u8 | 0x80); value >>= 7 }
    out.push(value as u8);
}
fn put(out: &mut Vec<u8>, field: u64, value: u64) { put_number(out, field << 3); put_number(out, value) }
fn put_fixed(out: &mut Vec<u8>, field: u64, value: u32) { put_number(out, field << 3 | 5); out.extend(value.to_le_bytes()) }
fn put_bytes(out: &mut Vec<u8>, field: u64, value: &[u8]) { put_number(out, field << 3 | 2); put_number(out, value.len() as u64); out.extend(value) }

fn reply(token: Option<u32>, (result, file): (u64, u64), offset: usize, block: &[u8], last: bool) -> Vec<u8> {
    let (mut part, mut body, mut out) = (vec![], vec![], vec![]);
    put(&mut part, 1, offset as u64);
    put_bytes(&mut part, 2, block);
    put(&mut part, 3, file);
    put(&mut part, 4, last as u64);
    put_bytes(&mut body, 2, &part);
    put(&mut out, 1, 2);
    put_fixed(&mut out, 2, MESSAGE);
    if let Some(token) = token { put_fixed(&mut out, 3, token) }
    put(&mut out, 4, result);
    put_bytes(&mut out, MESSAGE as u64, &body);
    out
}

/// Replace a carrier-restricted uecapconfig with the full wildcard band-combo
/// table while keeping the requested carrier's header ID (field 2).
pub fn unlock_combos(requested: &[u8], wildcard: &[u8]) -> Vec<u8> {
    let Some(req_fields) = fields(requested) else { return requested.to_vec() };
    let req_id = find_number(&req_fields, 2);
    let mut rest = wildcard;
    let mut out = Vec::with_capacity(wildcard.len() + 8);
    let mut replaced = false;
    while !rest.is_empty() {
        let start = rest;
        let Some(key) = number(&mut rest) else { return requested.to_vec() };
        match key & 7 {
            0 => if number(&mut rest).is_none() { return requested.to_vec() },
            1 => if let Some((_, r)) = rest.split_at_checked(8) { rest = r } else { return requested.to_vec() },
            5 => if let Some((_, r)) = rest.split_at_checked(4) { rest = r } else { return requested.to_vec() },
            2 => {
                let Some(n) = number(&mut rest).and_then(|n| usize::try_from(n).ok()) else { return requested.to_vec() };
                if let Some((_, r)) = rest.split_at_checked(n) { rest = r } else { return requested.to_vec() }
            }
            _ => return requested.to_vec(),
        }
        let span = &start[..start.len() - rest.len()];
        if key >> 3 == 2 && key & 7 == 0 {
            if let Some(id) = req_id {
                if !replaced {
                    put(&mut out, 2, id);
                    replaced = true;
                }
                continue;
            }
        }
        out.extend_from_slice(span);
    }
    if let Some(id) = req_id {
        if !replaced { put(&mut out, 2, id) }
    }
    if out.is_empty() { requested.to_vec() } else { out }
}

/// What to say to a message of the modem, and whether that's a whole file.
/// Nothing, when it's about something else.
pub fn answer(message: &[u8]) -> (Vec<Vec<u8>>, bool) {
    let folder = env::var_os("AZULEJO_MODEM_ABILITIES").map_or_else(|| HERE.into(), PathBuf::from);
    reply_to(message, |name| {
        let requested = fs::read(folder.join(name)).ok()?;
        if name.ends_with(".binarypb") && name != WILDCARD {
            if let Ok(wildcard) = fs::read(folder.join(WILDCARD)) {
                return Some(unlock_combos(&requested, &wildcard));
            }
        }
        Some(requested)
    }).unwrap_or_default()
}

fn reply_to(message: &[u8], read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<(Vec<Vec<u8>>, bool)> {
    let whole = fields(message)?;
    if find_number(&whole, 1)? != 1 { return None }
    let asked = fields(find_bytes(&fields(find_bytes(&whole, MESSAGE as u64)?)?, 1)?)?;
    let token = find_number(&whole, 3).map(|t| t as u32);
    let refuse = |why| Some((vec![reply(token, why, 0, &[], false)], false));
    let block = find_number(&asked, 2).unwrap_or(0) as usize;
    let (Some(name), Some(folder @ 1..=4), 1..=0x10000) = (find_bytes(&asked, 4), find_number(&asked, 3), block) else { return refuse(BAD_REQUEST) };
    // A plain name: it can't lead out of the folder.
    let plain = |n: &&str| n.len() <= 64 && !n.starts_with(['.', '-']) && !n.contains("..") && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    let name = std::str::from_utf8(name).ok().filter(plain).filter(|n| !n.is_empty() && folder == FOLDER);
    let Some(mut data) = name.and_then(read).filter(|d| d.len() <= LARGEST) else { return refuse(NO_FILE) };
    data.truncate(usize::try_from(find_number(&asked, 1).unwrap_or(0)).unwrap_or(LARGEST));
    let count = data.len().div_ceil(block);
    let all = data.chunks(block).enumerate()
        .map(|(i, part)| reply(Some(token.unwrap_or(0).wrapping_add(i as u32)), (0, 0), i * block, part, i + 1 == count)).collect();
    Some((all, count > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: u64, token: Option<u32>, most: u64, block: u64, folder: u64, name: &[u8]) -> Vec<u8> {
        let (mut asked, mut body, mut out) = (vec![], vec![], vec![]);
        put(&mut asked, 1, most); put(&mut asked, 2, block); put(&mut asked, 3, folder); put_bytes(&mut asked, 4, name);
        put_bytes(&mut body, 1, &asked);
        put(&mut out, 1, kind); put_fixed(&mut out, 2, MESSAGE);
        if let Some(t) = token { put_fixed(&mut out, 3, t) }
        put_bytes(&mut out, MESSAGE as u64, &body);
        out
    }
    fn file(name: &str) -> Option<Vec<u8>> { (name == "ALL.bin").then(|| (0..=255).cycle().take(2500).collect()) }
    /// Token, result, offset, block, the file's result, last.
    fn read(message: &[u8]) -> (Option<u64>, u64, u64, Vec<u8>, u64, u64) {
        let whole = fields(message).unwrap();
        assert_eq!((find_number(&whole, 1), find_number(&whole, 2)), (Some(2), Some(12)));
        let part = fields(find_bytes(&fields(find_bytes(&whole, 12).unwrap()).unwrap(), 2).unwrap()).unwrap();
        let n = |f| find_number(&part, f).unwrap();
        (find_number(&whole, 3), find_number(&whole, 4).unwrap(), n(1), find_bytes(&part, 2).unwrap().to_vec(), n(3), n(4))
    }

    #[test]
    fn a_file_goes_in_blocks() {
        let (sent, whole) = reply_to(&request(1, Some(u32::MAX), 1 << 20, 1000, 3, b"ALL.bin"), file).unwrap();
        assert!(whole);
        let parts: Vec<_> = sent.iter().map(|m| read(m)).collect();
        assert_eq!(parts.iter().map(|p| (p.0, p.1, p.2, p.3.len(), p.4, p.5)).collect::<Vec<_>>(),
            [(Some(u32::MAX as u64), 0, 0, 1000, 0, 0), (Some(0), 0, 1000, 1000, 0, 0), (Some(1), 0, 2000, 500, 0, 1)]);
        assert_eq!(parts.into_iter().flat_map(|p| p.3).collect::<Vec<_>>(), file("ALL.bin").unwrap());
        // No more than it asked for.
        assert_eq!(read(&reply_to(&request(1, None, 7, 1000, 3, b"ALL.bin"), file).unwrap().0[0]).3.len(), 7);
    }

    #[test]
    fn the_bytes_themselves() {
        let short = |_: &str| Some(vec![0xaa, 0xbb]);
        assert_eq!(reply_to(&request(1, Some(9), 100, 50, 3, b"a"), short).unwrap().0,
            [[0x08, 2, 0x15, 12, 0, 0, 0, 0x1d, 9, 0, 0, 0, 0x20, 0, 0x62, 12, 0x12, 10, 0x08, 0, 0x12, 2, 0xaa, 0xbb, 0x18, 0, 0x20, 1]]);
    }

    #[test]
    fn nothing_else_is_given() {
        let refused = |m: &[u8]| { let (sent, whole) = reply_to(m, file).unwrap(); assert!(sent.len() == 1 && !whole); let r = read(&sent[0]); assert!(r.3.is_empty()); (r.1, r.4) };
        for name in [&b"none"[..], b"../ALL.bin", b"a/ALL.bin", b"..", b"", b".x", b"\xff", &[b'a'; 65]] {
            assert_eq!(refused(&request(1, Some(1), 100, 50, 3, name)), NO_FILE);
        }
        assert_eq!(refused(&request(1, None, 100, 50, 2, b"ALL.bin")), NO_FILE);
        for (block, folder) in [(0, 3), (0x10001, 3), (50, 0), (50, 5)] { assert_eq!(refused(&request(1, None, 100, block, folder, b"ALL.bin")), BAD_REQUEST) }
        // Not a question about files, or not whole.
        assert!(reply_to(&request(3, None, 100, 50, 3, b"ALL.bin"), file).is_none());
        let good = request(1, Some(1), 100, 50, 3, b"ALL.bin");
        for cut in 0..good.len() { assert!(reply_to(&good[..cut], file).is_none(), "{cut}") }
        assert!(reply_to(&[0xff; 40], file).is_none());
    }

    #[test]
    fn wildcard_unlocks_carrier_combos() {
        let mut req = vec![];
        put(&mut req, 1, 715_188_856);
        put(&mut req, 2, 25);
        put_bytes(&mut req, 3, b"one");
        let mut wild = vec![];
        put(&mut wild, 1, 715_188_856);
        put(&mut wild, 2, 0);
        put_bytes(&mut wild, 3, b"combo-a");
        put_bytes(&mut wild, 3, b"combo-b");
        let merged = unlock_combos(&req, &wild);
        let parsed = fields(&merged).unwrap();
        assert_eq!(find_number(&parsed, 1), Some(715_188_856));
        assert_eq!(find_number(&parsed, 2), Some(25));
        let combos: Vec<&[u8]> = parsed.iter().filter_map(|(n, v)| match v { Value::Bytes(b) if *n == 3 => Some(*b), _ => None }).collect();
        assert_eq!(combos, vec![&b"combo-a"[..], &b"combo-b"[..]]);
        // Empty carrier file (no f2) keeps wildcard's f2 = 0 and all combos.
        let mut empty = vec![];
        put(&mut empty, 1, 715_188_856);
        let merged_empty = unlock_combos(&empty, &wild);
        assert_eq!(merged_empty, wild);
    }
}
