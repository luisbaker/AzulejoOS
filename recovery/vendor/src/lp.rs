// SPDX-License-Identifier: MIT
//! Android's logical partitions, after AOSP's liblp metadata_format.h.
//!
//! `super` holds: 4096 reserved bytes, the geometry and its backup (4096
//! each), one metadata copy per slot, then the backups of all of those.

use std::io::{self, Error, ErrorKind, Read, Seek, SeekFrom};

use sha2::{Digest, Sha256};

use crate::bytes::{add, bad, le16, le32, le64, mul, slice, unsupported, Dev};
const SECTOR: u64 = 512;
const GEOMETRY: [u64; 2] = [4096, 8192];
const GEOMETRY_MAGIC: u32 = 0x616c_4467;
const GEOMETRY_SIZE: usize = 52;
const METADATA: u64 = 12288;
const HEADER_MAGIC: u32 = 0x414c_5030;
const HEADER_MIN: usize = 128;
const HEADER_MAX: usize = 4096;
/// Far more than any phone uses (64 KiB and 3 slots).
const MAX_METADATA: u32 = 1 << 20;
const MAX_SLOTS: u32 = 8;
const PARTITION_SIZE: usize = 52;
const EXTENT_SIZE: usize = 24;
const DEVICE_SIZE: usize = 64;
const SLOT_SUFFIXED: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Extent {
    len: u64,
    /// Where in `super`; `None` reads as zeros.
    at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitionInfo {
    pub name: String,
    /// Bytes; 0 for a partition with nothing in it.
    pub size: u64,
    /// Which of the metadata's slots this was first seen in.
    pub metadata_slot: usize,
    extents: Vec<Extent>,
}

impl PartitionInfo {
    pub fn extent_count(&self) -> usize {
        self.extents.len()
    }
}

/// Android's `super` partition.
pub struct Super {
    size: u64,
    /// One table for each metadata slot, or why it can't be read.
    slots: Vec<Result<Vec<PartitionInfo>, String>>,
}

impl Super {
    /// Reads the metadata; never writes.
    pub fn open(mut dev: impl Read + Seek) -> io::Result<Self> {
        let size = dev.seek(SeekFrom::End(0))?;
        let (max_size, count) = match geometry(&mut dev, GEOMETRY[0]) {
            Ok(g) => g,
            Err(first) => geometry(&mut dev, GEOMETRY[1])
                .map_err(|e| Error::new(e.kind(), format!("no logical partitions: {first}; backup: {e}")))?,
        };
        let mut slots = Vec::new();
        for slot in 0..count {
            let table = metadata(&mut dev, max_size, slot, slot).or_else(|first| {
                metadata(&mut dev, max_size, count + slot, slot).map_err(|e| format!("{first}; backup: {e}"))
            });
            slots.push(table);
        }
        if let Some(Err(e)) = slots.iter().find(|_| slots.iter().all(|s| s.is_err())) {
            return Err(bad(format!("no usable partition table: {e}")));
        }
        Ok(Super { size, slots })
    }

    /// Every partition of every metadata slot; equal entries once.
    pub fn partitions(&self) -> Vec<PartitionInfo> {
        let mut all: Vec<PartitionInfo> = Vec::new();
        for p in self.slots.iter().flatten().flatten() {
            if !all.iter().any(|q| q.name == p.name && q.extents == p.extents) {
                all.push(p.clone());
            }
        }
        all
    }

    /// Where the vendor partition is: `vendor_a`, `vendor_b` or `vendor`,
    /// whichever have content. More than one when both sides do, or when
    /// the metadata's slots disagree: then the wrong one may hold garbage.
    pub fn vendors(&self) -> io::Result<Vec<Region>> {
        let (mut found, mut error) = (Vec::new(), None);
        for p in self.partitions() {
            if !["vendor_a", "vendor_b", "vendor"].contains(&p.name.as_str()) || p.size == 0 {
                continue;
            }
            match self.region(&p) {
                Ok(r) => found.push(r),
                Err(e) => error = Some(e),
            }
        }
        if found.is_empty() {
            return Err(error.unwrap_or_else(|| Error::new(ErrorKind::NotFound, "super has no vendor partition")));
        }
        Ok(found)
    }

    /// The one stretch of `super` that a partition takes.
    pub fn region(&self, p: &PartitionInfo) -> io::Result<Region> {
        let [Extent { len, at: Some(offset) }] = p.extents[..] else {
            return Err(unsupported(format!("{} is not one stretch: {} extents", p.name, p.extents.len())));
        };
        if len == 0 || add(offset, len)? > self.size {
            return Err(bad(format!("{} is empty or goes past the end of super", p.name)));
        }
        Ok(Region { name: p.name.clone(), offset, len })
    }
}

/// A stretch of `super`, in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    pub offset: u64,
    pub len: u64,
}

/// SHA-256 with the checksum's own field as zeros.
fn check(data: &[u8], field: usize) -> io::Result<()> {
    let mut copy = data.to_vec();
    let sum = slice(data, field, 32)?;
    copy[field..field + 32].fill(0);
    if Sha256::digest(&copy)[..] != *sum {
        return Err(bad("wrong checksum"));
    }
    Ok(())
}

/// The largest size of one metadata copy and the number of slots.
fn geometry(dev: &mut dyn Dev, at: u64) -> io::Result<(u32, u32)> {
    let g = dev.get(at, GEOMETRY_SIZE)?;
    if le32(&g, 0)? != GEOMETRY_MAGIC || le32(&g, 4)? as usize != GEOMETRY_SIZE {
        return Err(bad("no geometry"));
    }
    check(&g, 8)?;
    let (max, slots) = (le32(&g, 40)?, le32(&g, 44)?);
    if max == 0 || max > MAX_METADATA || u64::from(max) % SECTOR != 0 || slots == 0 || slots > MAX_SLOTS {
        return Err(bad("strange geometry"));
    }
    Ok((max, slots))
}

/// The table in the metadata's copy number `copy`, which is for `slot`.
fn metadata(dev: &mut dyn Dev, max: u32, copy: u32, slot: u32) -> Result<Vec<PartitionInfo>, String> {
    let at = METADATA + u64::from(copy) * u64::from(max);
    let raw = dev.get(at, max as usize).map_err(|e| e.to_string())?;
    parse(&raw, slot as usize).map_err(|e| e.to_string())
}

/// The entries of the table whose descriptor is at `at`.
fn table<'a>(h: &[u8], at: usize, tables: &'a [u8], entry: usize) -> io::Result<Vec<&'a [u8]>> {
    let (offset, count) = (le32(h, at)? as usize, le32(h, at + 4)? as usize);
    if le32(h, at + 8)? as usize != entry {
        return Err(bad("unknown size of a table entry"));
    }
    let len = count.checked_mul(entry).ok_or_else(|| bad("a table is too long"))?;
    Ok(slice(tables, offset, len)?.chunks_exact(entry).collect())
}

fn parse(raw: &[u8], slot: usize) -> io::Result<Vec<PartitionInfo>> {
    if le32(raw, 0)? != HEADER_MAGIC {
        return Err(bad("no metadata"));
    }
    if le16(raw, 4)? != 10 {
        return Err(unsupported(format!("metadata version {}", le16(raw, 4)?)));
    }
    let size = le32(raw, 8)? as usize;
    if !(HEADER_MIN..=HEADER_MAX).contains(&size) {
        return Err(bad("strange metadata header"));
    }
    let h = slice(raw, 0, size)?;
    check(h, 12)?;
    let tables = slice(raw, size, le32(h, 44)? as usize)?;
    if Sha256::digest(tables)[..] != *slice(h, 48, 32)? {
        return Err(bad("wrong checksum of the tables"));
    }
    let extents = table(h, 92, tables, EXTENT_SIZE)?;
    let devices = table(h, 116, tables, DEVICE_SIZE)?;
    let first_sector = le64(devices.first().ok_or_else(|| bad("no block device"))?, 0)?;

    let mut all = Vec::new();
    let mut used = 0;
    for p in table(h, 80, tables, PARTITION_SIZE)? {
        let mut name = text(&p[..36]);
        if le32(p, 36)? & SLOT_SUFFIXED != 0 {
            name += ["_a", "_b"].get(slot).copied().unwrap_or("_?");
        }
        let (first, count) = (le32(p, 40)? as usize, le32(p, 44)? as usize);
        let own = first.checked_add(count).and_then(|end| extents.get(first..end));
        let own = own.ok_or_else(|| bad(format!("{name} has extents that don't exist")))?;
        // Extents are never shared, so more uses than extents is nonsense.
        used += count;
        if used > extents.len() {
            return Err(bad("partitions share extents"));
        }
        let mut info = PartitionInfo { name, size: 0, metadata_slot: slot, extents: Vec::new() };
        for e in own {
            let len = mul(le64(e, 0)?, SECTOR)?;
            let at = match le32(e, 8)? {
                0 if le32(e, 20)? != 0 => return Err(unsupported("super on more than one block device")),
                0 if le64(e, 12)? < first_sector => return Err(bad("an extent overlaps the metadata")),
                0 => Some(mul(le64(e, 12)?, SECTOR)?),
                1 => None,
                t => return Err(unsupported(format!("extent type {t}"))),
            };
            info.size = add(info.size, len)?;
            info.extents.push(Extent { len, at });
        }
        all.push(info);
    }
    Ok(all)
}

/// A name up to its NUL, with anything unprintable replaced.
fn text(b: &[u8]) -> String {
    let b = b.split(|c| *c == 0).next().unwrap_or_default();
    b.iter().map(|c| if c.is_ascii_graphic() { *c as char } else { '?' }).collect()
}
