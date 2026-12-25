// SPDX-License-Identifier: MIT
//! AzulejoOS's own partitions: a plain GPT inside the one big partition the
//! phone gives us, so nothing here depends on Android's formats and the
//! phone's own table, which also lists the radio's calibration, is never
//! written.

use std::io::{self, Read, Seek, SeekFrom, Write};

pub const SECTOR: u64 = 4096;
const ENTRIES: usize = 128;
const ENTRY: usize = 128;
const TABLE: u64 = (ENTRIES * ENTRY) as u64 / SECTOR; // 4 sectors
/// Linux file system data, 0FC63DAF-8483-4772-8E79-3D69D8477DE4.
const LINUX: [u8; 16] = [0xAF, 0x3D, 0xC6, 0x0F, 0x83, 0x84, 0x72, 0x47, 0x8E, 0x79, 0x3D, 0x69, 0xD8, 0x47, 0x7D, 0xE4];
/// The slot the phone starts: bit 48, as ChromeOS keeps its priority there.
const ACTIVE: u64 = 1 << 48;
const GIB: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot { A, B }
impl Slot {
    pub fn other(self) -> Self { if self == Slot::A { Slot::B } else { Slot::A } }
    pub fn partition(self) -> &'static str { if self == Slot::A { "system_a" } else { "system_b" } }
    pub fn letter(self) -> char { if self == Slot::A { 'A' } else { 'B' } }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part { pub name: String, pub first: u64, pub last: u64, pub attributes: u64, id: [u8; 16] }
impl Part {
    pub fn offset(&self) -> u64 { self.first * SECTOR }
    pub fn bytes(&self) -> u64 { (self.last - self.first + 1) * SECTOR }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table { pub parts: Vec<Part>, sectors: u64, id: [u8; 16] }

fn bad(why: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, why.to_string()) }
fn u32_at(b: &[u8], i: usize) -> u32 { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) }
fn u64_at(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }
/// A random id, marked as a version 4 UUID.
fn uuid(random: &mut impl Read) -> io::Result<[u8; 16]> {
    let mut id = [0; 16];
    random.read_exact(&mut id)?;
    id[7] = id[7] & 0x0f | 0x40;
    id[8] = id[8] & 0x3f | 0x80;
    Ok(id)
}

impl Table {
    /// system_a, system_b and data, for a space of `bytes`.
    pub fn new(bytes: u64, random: &mut impl Read) -> io::Result<Self> {
        let sectors = bytes / SECTOR;
        if bytes < 24 * GIB {
            return Err(bad("the space is smaller than 24 GiB"));
        }
        // Two equal systems, up to 16 GiB each; the rest is the owner's.
        let system = (bytes / 5).min(16 * GIB) / (1 << 20) * (1 << 20) / SECTOR;
        let start = (1 << 20) / SECTOR;
        let last = sectors - TABLE - 2;
        let mut part = |name: &str, first, last| Ok::<_, io::Error>(Part { name: name.into(), first, last, attributes: 0, id: uuid(random)? });
        let parts = vec![
            part("system_a", start, start + system - 1)?,
            part("system_b", start + system, start + 2 * system - 1)?,
            part("data", start + 2 * system, last)?,
        ];
        Ok(Table { parts, sectors, id: uuid(random)? })
    }

    pub fn part(&self, name: &str) -> Option<&Part> { self.parts.iter().find(|p| p.name == name) }
    /// The slot to start; none when nothing was installed.
    pub fn active(&self) -> Option<Slot> {
        [Slot::A, Slot::B].into_iter().find(|s| self.part(s.partition()).is_some_and(|p| p.attributes & ACTIVE != 0))
    }
    pub fn set_active(&mut self, slot: Option<Slot>) {
        for p in &mut self.parts {
            p.attributes = if slot.is_some_and(|s| s.partition() == p.name) { p.attributes | ACTIVE } else { p.attributes & !ACTIVE };
        }
    }

    fn entries(&self) -> Vec<u8> {
        let mut out = vec![0; ENTRIES * ENTRY];
        for (p, e) in self.parts.iter().zip(out.chunks_mut(ENTRY)) {
            e[..16].copy_from_slice(&LINUX);
            e[16..32].copy_from_slice(&p.id);
            e[32..40].copy_from_slice(&p.first.to_le_bytes());
            e[40..48].copy_from_slice(&p.last.to_le_bytes());
            e[48..56].copy_from_slice(&p.attributes.to_le_bytes());
            for (i, c) in p.name.encode_utf16().take(36).enumerate() { e[56 + 2 * i..58 + 2 * i].copy_from_slice(&c.to_le_bytes()) }
        }
        out
    }
    fn header(&self, entries: &[u8], backup: bool) -> Vec<u8> {
        let end = self.sectors - 1;
        let (here, there, table) = if backup { (end, 1, end - TABLE) } else { (1, end, 2) };
        let mut h = vec![0; SECTOR as usize];
        h[..8].copy_from_slice(b"EFI PART");
        h[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
        h[12..16].copy_from_slice(&92u32.to_le_bytes());
        for (at, v) in [(24, here), (32, there), (40, 2 + TABLE), (48, end - TABLE - 1), (72, table)] { h[at..at + 8].copy_from_slice(&v.to_le_bytes()) }
        h[56..72].copy_from_slice(&self.id);
        h[80..84].copy_from_slice(&(ENTRIES as u32).to_le_bytes());
        h[84..88].copy_from_slice(&(ENTRY as u32).to_le_bytes());
        h[88..92].copy_from_slice(&crc32fast::hash(entries).to_le_bytes());
        let crc = crc32fast::hash(&h[..92]);
        h[16..20].copy_from_slice(&crc.to_le_bytes());
        h
    }

    /// Writes both copies, the spare first: one of them is always whole.
    pub fn write(&self, dev: &mut (impl Write + Seek)) -> io::Result<()> {
        let entries = self.entries();
        dev.seek(SeekFrom::Start((self.sectors - 1 - TABLE) * SECTOR))?;
        dev.write_all(&entries)?;
        dev.write_all(&self.header(&entries, true))?;
        dev.flush()?;
        // A protective MBR, so other tools don't take the space for empty.
        let mut mbr = vec![0; SECTOR as usize];
        mbr[446..462].copy_from_slice(&[0, 0, 2, 0, 0xee, 0xff, 0xff, 0xff, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]);
        mbr[458..462].copy_from_slice(&u32::try_from(self.sectors - 1).unwrap_or(u32::MAX).to_le_bytes());
        mbr[510..512].copy_from_slice(&[0x55, 0xaa]);
        dev.seek(SeekFrom::Start(0))?;
        dev.write_all(&mbr)?;
        dev.write_all(&self.header(&entries, false))?;
        dev.write_all(&entries)?;
        dev.flush()
    }

    /// The table on a space of `bytes`: the first good copy, or none.
    pub fn read(dev: &mut (impl Read + Seek), bytes: u64) -> io::Result<Option<Self>> {
        let sectors = bytes / SECTOR;
        if sectors < 16 {
            return Ok(None);
        }
        for at in [1, sectors - 1] {
            if let Some(t) = Self::read_copy(dev, sectors, at)? { return Ok(Some(t)) }
        }
        Ok(None)
    }
    fn read_copy(dev: &mut (impl Read + Seek), sectors: u64, at: u64) -> io::Result<Option<Self>> {
        let mut h = vec![0; SECTOR as usize];
        dev.seek(SeekFrom::Start(at * SECTOR))?;
        dev.read_exact(&mut h)?;
        let crc = u32_at(&h, 16);
        h[16..20].fill(0);
        let table = u64_at(&h, 72);
        if &h[..8] != b"EFI PART" || crc != crc32fast::hash(&h[..92]) || u64_at(&h, 24) != at
            || (u32_at(&h, 80), u32_at(&h, 84)) != (ENTRIES as u32, ENTRY as u32) || table > sectors - TABLE {
            return Ok(None);
        }
        let mut entries = vec![0; ENTRIES * ENTRY];
        dev.seek(SeekFrom::Start(table * SECTOR))?;
        dev.read_exact(&mut entries)?;
        if crc32fast::hash(&entries) != u32_at(&h, 88) {
            return Ok(None);
        }
        let mut parts = Vec::new();
        for e in entries.chunks(ENTRY).filter(|e| e[..16] != [0; 16]) {
            let name: Vec<u16> = e[56..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
            let p = Part { name: String::from_utf16_lossy(&name), first: u64_at(e, 32), last: u64_at(e, 40), attributes: u64_at(e, 48), id: e[16..32].try_into().unwrap() };
            if p.first < 2 + TABLE || p.last < p.first || p.last >= sectors - 1 - TABLE {
                return Ok(None);
            }
            parts.push(p);
        }
        // Ours has exactly these; any other table isn't ours to touch.
        let names: Vec<_> = parts.iter().map(|p| p.name.as_str()).collect();
        Ok((names == ["system_a", "system_b", "data"]).then_some(Table { parts, sectors, id: h[56..72].try_into().unwrap() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn random() -> impl Read { io::repeat(0x5a) }

    /// A space of 110 GiB, of which only the ends are kept.
    struct Sparse { at: u64, head: Vec<u8>, tail: Vec<u8>, size: u64 }
    impl Sparse {
        fn new(size: u64) -> Self { Sparse { at: 0, head: vec![0; 1 << 20], tail: vec![0; 1 << 20], size } }
        fn place(&mut self) -> &mut [u8] {
            let tail = self.size - self.tail.len() as u64;
            if self.at >= tail { &mut self.tail[(self.at - tail) as usize..] } else { &mut self.head[self.at as usize..] }
        }
    }
    impl Read for Sparse { fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { let n = b.len().min(self.place().len()); b[..n].copy_from_slice(&self.place()[..n]); self.at += n as u64; Ok(n) } }
    impl Write for Sparse { fn write(&mut self, b: &[u8]) -> io::Result<usize> { let n = b.len().min(self.place().len()); self.place()[..n].copy_from_slice(&b[..n]); self.at += n as u64; Ok(n) } fn flush(&mut self) -> io::Result<()> { Ok(()) } }
    impl Seek for Sparse { fn seek(&mut self, s: SeekFrom) -> io::Result<u64> { if let SeekFrom::Start(n) = s { self.at = n } Ok(self.at) } }

    #[test]
    fn layout_round_trip_and_damage() {
        let size = 110 * GIB + 12345;
        let mut d = Sparse::new(size);
        assert_eq!(Table::read(&mut d, size).unwrap(), None);
        let mut t = Table::new(size, &mut random()).unwrap();
        assert_eq!(t.active(), None);
        assert_eq!(t.part("system_a").unwrap().bytes(), 16 * GIB);
        assert!(t.part("data").unwrap().bytes() > 77 * GIB);
        for w in t.parts.windows(2) { assert_eq!(w[0].last + 1, w[1].first) }
        t.set_active(Some(Slot::B));
        t.write(&mut d).unwrap();
        assert_eq!(Table::read(&mut d, size).unwrap(), Some(t.clone()));
        assert_eq!(t.active(), Some(Slot::B));
        d.head[4096 + 60] ^= 1;
        assert_eq!(Table::read(&mut d, size).unwrap(), Some(t.clone()), "the spare copy is used");
        d.tail.fill(0);
        assert_eq!(Table::read(&mut d, size).unwrap(), None);
    }

    #[test]
    fn small_spaces() {
        assert!(Table::new(10 * GIB, &mut random()).is_err());
        assert_eq!(Table::read(&mut Cursor::new(vec![0; 100]), 100).unwrap(), None);
    }
}
