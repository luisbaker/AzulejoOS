// SPDX-License-Identifier: MIT
//! Bounds-checked reads. Every read of an input file goes through here.

use crate::Result;

pub fn slice<'a>(data: &'a [u8], at: usize, len: usize, what: &str) -> Result<&'a [u8]> {
    at.checked_add(len)
        .and_then(|end| data.get(at..end))
        .ok_or_else(|| {
            format!(
                "{what}: needs {len} bytes at offset {at}, but there are only {} in all",
                data.len()
            )
        })
}

fn array<const N: usize>(data: &[u8], at: usize, what: &str) -> Result<[u8; N]> {
    let mut out = [0; N];
    out.copy_from_slice(slice(data, at, N, what)?);
    Ok(out)
}

pub fn le32(data: &[u8], at: usize, what: &str) -> Result<u32> {
    Ok(u32::from_le_bytes(array(data, at, what)?))
}

pub fn le64(data: &[u8], at: usize, what: &str) -> Result<u64> {
    Ok(u64::from_le_bytes(array(data, at, what)?))
}

pub fn be32(data: &[u8], at: usize, what: &str) -> Result<u32> {
    Ok(u32::from_be_bytes(array(data, at, what)?))
}

pub fn be64(data: &[u8], at: usize, what: &str) -> Result<u64> {
    Ok(u64::from_be_bytes(array(data, at, what)?))
}

/// A header size or offset as an index.
pub fn index(value: u64, what: &str) -> Result<usize> {
    usize::try_from(value).map_err(|_| format!("{what}: {value} is too large"))
}

pub fn round_up(value: usize, multiple: usize, what: &str) -> Result<usize> {
    value
        .checked_next_multiple_of(multiple)
        .ok_or_else(|| format!("{what}: {value} is too large"))
}

/// Text up to the first NUL, safe to print.
pub fn text(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end])
        .escape_debug()
        .to_string()
}

pub fn pad(data: &mut Vec<u8>, multiple: usize) {
    data.resize(data.len().next_multiple_of(multiple), 0);
}
