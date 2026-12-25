// SPDX-License-Identifier: MIT
//! Builds a small `super` like the phone's: three slots of 64 KiB.
#![allow(dead_code)]

use sha2::{Digest, Sha256};

pub const MAX: usize = 65536;
pub const SLOTS: usize = 3;
const DATA: usize = 1 << 20;

/// (name, attributes, extents); an extent is its bytes, or a length of zeros.
pub struct Part<'a>(pub &'a str, pub u32, pub Vec<Ext<'a>>);

pub enum Ext<'a> {
    Data(&'a [u8]),
    Zero(usize),
}

pub fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

pub fn sum(b: &mut [u8], at: usize) {
    b[at..at + 32].fill(0);
    let d = Sha256::digest(&*b);
    put(b, at, &d);
}

pub fn make_super(parts: &[Part]) -> Vec<u8> {
    let mut img = vec![0; DATA];
    let (mut ptab, mut etab, mut n) = (Vec::new(), Vec::new(), 0u32);
    for Part(name, attributes, extents) in parts {
        let mut p = [0; 52];
        put(&mut p, 0, name.as_bytes());
        put(&mut p, 36, &attributes.to_le_bytes());
        put(&mut p, 40, &n.to_le_bytes());
        put(&mut p, 44, &(extents.len() as u32).to_le_bytes());
        ptab.extend(p);
        // Stored back to front, so that wrong order shows.
        let mut own = Vec::new();
        for e in extents.iter().rev() {
            let (len, kind, at) = match e {
                Ext::Zero(len) => (*len, 1u32, 0),
                Ext::Data(d) => {
                    let at = img.len();
                    img.extend_from_slice(d);
                    img.resize(img.len().next_multiple_of(512) + 512, 0xee);
                    (d.len(), 0, at / 512)
                }
            };
            let mut x = [0; 24];
            put(&mut x, 0, &(len.div_ceil(512) as u64).to_le_bytes());
            put(&mut x, 8, &kind.to_le_bytes());
            put(&mut x, 12, &(at as u64).to_le_bytes());
            own.push(x);
            n += 1;
        }
        etab.extend(own.into_iter().rev().flatten());
    }
    let mut dev = [0; 64];
    put(&mut dev, 0, &(DATA as u64 / 512).to_le_bytes());
    put(&mut dev, 16, &(img.len() as u64).to_le_bytes());
    put(&mut dev, 24, b"super");
    let tables = [&ptab[..], &etab, &dev].concat();

    let mut h = vec![0; 256];
    put(&mut h, 0, &0x414c_5030u32.to_le_bytes());
    put(&mut h, 4, &10u16.to_le_bytes());
    put(&mut h, 6, &2u16.to_le_bytes());
    put(&mut h, 8, &256u32.to_le_bytes());
    put(&mut h, 44, &(tables.len() as u32).to_le_bytes());
    put(&mut h, 48, &Sha256::digest(&tables));
    let (p, e) = (ptab.len() as u32, etab.len() as u32);
    for (i, d) in [[0, p / 52, 52], [p, e / 24, 24], [p + e, 0, 48], [p + e, 1, 64]].iter().enumerate() {
        for (j, v) in d.iter().enumerate() {
            put(&mut h, 80 + i * 12 + j * 4, &u32::to_le_bytes(*v));
        }
    }
    sum(&mut h, 12);
    h.extend(tables);
    assert!(h.len() <= MAX);

    let mut g = vec![0; 52];
    for (i, v) in [0x616c_4467, 52].iter().enumerate() {
        put(&mut g, i * 4, &u32::to_le_bytes(*v));
    }
    for (i, v) in [MAX as u32, SLOTS as u32, 4096].iter().enumerate() {
        put(&mut g, 40 + i * 4, &v.to_le_bytes());
    }
    sum(&mut g, 8);
    put(&mut img, 4096, &g);
    put(&mut img, 8192, &g);
    for i in 0..SLOTS * 2 {
        put(&mut img, 12288 + i * MAX, &h);
    }
    img
}

/// Changes the tables of every metadata copy and makes the checksums right.
pub fn edit_tables(img: &mut [u8], change: impl Fn(&mut [u8])) {
    for i in 0..2 * SLOTS {
        let (h, tables) = img[12288 + i * MAX..][..MAX].split_at_mut(256);
        let len = u32::from_le_bytes(h[44..48].try_into().unwrap()) as usize;
        change(&mut tables[..len]);
        put(h, 48, &Sha256::digest(&tables[..len]));
        sum(h, 12);
    }
}
