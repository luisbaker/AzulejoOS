// SPDX-License-Identifier: MIT
//! Bounds-checked little endian reads.

use std::io::{self, Error, ErrorKind, Read, Seek, SeekFrom};

pub fn bad(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, what.into())
}

pub fn unsupported(what: impl Into<String>) -> Error {
    Error::new(ErrorKind::Unsupported, what.into())
}

pub fn slice(b: &[u8], at: usize, len: usize) -> io::Result<&[u8]> {
    at.checked_add(len).and_then(|end| b.get(at..end)).ok_or_else(|| bad("a structure is cut short"))
}

fn array<const N: usize>(b: &[u8], at: usize) -> io::Result<[u8; N]> {
    let mut a = [0; N];
    a.copy_from_slice(slice(b, at, N)?);
    Ok(a)
}

pub fn le16(b: &[u8], at: usize) -> io::Result<u16> {
    Ok(u16::from_le_bytes(array(b, at)?))
}

pub fn le32(b: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(array(b, at)?))
}

pub fn le64(b: &[u8], at: usize) -> io::Result<u64> {
    Ok(u64::from_le_bytes(array(b, at)?))
}

pub fn add(a: u64, b: u64) -> io::Result<u64> {
    a.checked_add(b).ok_or_else(|| bad("an address is too large"))
}

pub fn mul(a: u64, b: u64) -> io::Result<u64> {
    a.checked_mul(b).ok_or_else(|| bad("an address is too large"))
}

/// Reads at a position.
pub trait Dev {
    fn fill(&mut self, at: u64, buf: &mut [u8]) -> io::Result<()>;

    fn get(&mut self, at: u64, len: usize) -> io::Result<Vec<u8>> {
        let mut buf = vec![0; len];
        self.fill(at, &mut buf)?;
        Ok(buf)
    }
}

impl<T: Read + Seek> Dev for T {
    fn fill(&mut self, at: u64, buf: &mut [u8]) -> io::Result<()> {
        self.seek(SeekFrom::Start(at))?;
        self.read_exact(buf)
    }
}
