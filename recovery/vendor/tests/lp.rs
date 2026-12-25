// SPDX-License-Identifier: MIT
mod common;

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use azulejo_vendor::{Region, Super};
use common::*;

fn open(img: &[u8]) -> io::Result<Super> {
    Super::open(Cursor::new(img))
}

fn sample() -> Vec<u8> {
    make_super(&[
        Part("system_a", 1, vec![Ext::Data(&[1; 1536])]),
        Part("vendor_a", 1, vec![Ext::Data(&[2; 5120])]),
        Part("vendor_b", 1, vec![]),
    ])
}

/// A start of real bytes in a device of `size`, the rest zeros.
struct Large {
    start: Cursor<Vec<u8>>,
    size: u64,
}

impl Read for Large {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.start.read(buf)
    }
}

impl Seek for Large {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match to {
            SeekFrom::End(0) => Ok(self.size),
            to => self.start.seek(to),
        }
    }
}

#[test]
fn finds_vendor() {
    let img = sample();
    let s = open(&img).unwrap();
    let all = s.partitions();
    assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["system_a", "vendor_a", "vendor_b"]);
    assert_eq!((all[1].size, all[1].extent_count(), all[2].size), (5120, 1, 0));
    let [Region { name, offset, len }] = &s.vendors().unwrap()[..] else { panic!() };
    assert_eq!((name.as_str(), *len), ("vendor_a", 5120));
    assert!(img[*offset as usize..][..5120] == [2; 5120]);
}

/// The numbers of a real Pixel 7 Pro.
#[test]
fn the_phones_own_values() {
    const OFFSET: u64 = 5_902_434_304;
    const LEN: u64 = 841_850_880;
    let mut img = sample();
    edit_tables(&mut img, |t| {
        // vendor_a's extent is the second, after three partitions.
        put(t, 3 * 52 + 24, &(LEN / 512).to_le_bytes());
        put(t, 3 * 52 + 24 + 12, &(OFFSET / 512).to_le_bytes());
    });
    let device = |size| Large { start: Cursor::new(img.clone()), size };
    let want = Region { name: "vendor_a".into(), offset: OFFSET, len: LEN };
    assert_eq!(Super::open(device(OFFSET + LEN)).unwrap().vendors().unwrap(), [want]);
    let e = Super::open(device(OFFSET + LEN - 1)).unwrap().vendors().unwrap_err();
    assert!(e.to_string().contains("past the end"), "{e}");
}

#[test]
fn refuses_vendor_in_pieces() {
    let why = |extents| {
        let img = make_super(&[Part("vendor_a", 1, extents)]);
        open(&img).unwrap().vendors().unwrap_err().to_string()
    };
    assert!(why(vec![Ext::Data(&[1; 512]), Ext::Data(&[2; 512])]).contains("2 extents"));
    assert!(why(vec![Ext::Zero(4096)]).contains("not one stretch"));
    assert!(why(vec![]).contains("no vendor"));
}

#[test]
fn both_sides_and_no_sides() {
    let img = make_super(&[
        Part("vendor_a", 1, vec![Ext::Data(&[1; 512])]),
        Part("vendor_b", 1, vec![Ext::Data(&[2; 512])]),
    ]);
    assert_eq!(open(&img).unwrap().vendors().unwrap().len(), 2);
    let img = make_super(&[Part("vendor", 1, vec![Ext::Data(&[1; 512])])]);
    assert_eq!(open(&img).unwrap().vendors().unwrap()[0].name, "vendor");
    let img = make_super(&[Part("vendor", 1 | 2, vec![Ext::Data(&[1; 512])])]);
    assert_eq!(open(&img).unwrap().partitions()[1].name, "vendor_b");
}

#[test]
fn uses_the_backups() {
    let good = sample();
    let mut img = good.clone();
    img[4100] ^= 1;
    img[12288 + 300] ^= 1; // slot 0's tables
    img[12288 + MAX + 20] ^= 1; // slot 1's header
    assert_eq!(open(&img).unwrap().partitions(), open(&good).unwrap().partitions());
    img[12288 + SLOTS * MAX + 300] ^= 1;
    assert_eq!(open(&img).unwrap().partitions()[1].metadata_slot, 1);
    for i in 0..2 * SLOTS {
        img[12288 + i * MAX] = 0;
    }
    assert!(open(&img).is_err());
    let mut img = good;
    img[4100] ^= 1;
    img[8200] ^= 1;
    assert!(open(&img).is_err());
}

#[test]
fn survives_nonsense() {
    assert!(open(&[]).is_err());
    assert!(open(&[0; 20000]).is_err());
    let good = sample();
    // Any value in any field, with right checksums.
    for at in (0..52).step_by(4).chain(80..128).chain(256..256 + 3 * 52 + 2 * 24 + 64) {
        for v in [0u32, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX] {
            let mut img = good.clone();
            if at < 52 {
                for g in [4096, 8192] {
                    put(&mut img, g + at, &v.to_le_bytes());
                    sum(&mut img[g..g + 52], 8);
                }
            } else if at < 256 {
                for i in 0..2 * SLOTS {
                    let h = 12288 + i * MAX;
                    put(&mut img, h + at, &v.to_le_bytes());
                    sum(&mut img[h..h + 256], 12);
                }
            } else {
                edit_tables(&mut img, |t| {
                    let end = t.len().min(at - 256 + 4);
                    t[at - 256..end].copy_from_slice(&v.to_le_bytes()[..end - (at - 256)]);
                });
            }
            if let Ok(s) = open(&img) {
                for r in s.vendors().unwrap_or_default() {
                    assert!(r.len > 0 && r.offset + r.len <= img.len() as u64, "{at} {v}: {r:?}");
                }
            }
        }
    }
}
