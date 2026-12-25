// SPDX-License-Identifier: MIT
//! Finds the filesystem in an APEX: a zip with an uncompressed image.

use std::io;

use crate::bytes::{add, bad, le16, le32, unsupported, Dev};
use crate::Region;

const PAYLOAD: &[u8] = b"apex_payload.img";
const END: usize = 22;

pub fn payload(apex: &mut dyn Dev, size: u64) -> io::Result<Region> {
    // The end record is last, but for a comment of up to 64 KiB.
    let len = size.min((END + 0xffff) as u64);
    let tail = apex.get(size - len, len as usize)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(|| bad("not a zip"))?;
    let (count, mut at) = (le16(&tail, end + 10)?, u64::from(le32(&tail, end + 16)?));
    for _ in 0..count {
        let h = apex.get(at, 46)?;
        if !h.starts_with(b"PK\x01\x02") {
            return Err(bad("the zip's list is broken"));
        }
        let name = apex.get(at + 46, le16(&h, 28)?.into())?;
        if name != PAYLOAD {
            at += 46 + u64::from(le16(&h, 28)?) + u64::from(le16(&h, 30)?) + u64::from(le16(&h, 32)?);
            continue;
        }
        if le16(&h, 10)? != 0 {
            return Err(unsupported("the APEX's filesystem is compressed"));
        }
        let (len, local) = (u64::from(le32(&h, 24)?), u64::from(le32(&h, 42)?));
        let l = apex.get(local, 30)?;
        if !l.starts_with(b"PK\x03\x04") {
            return Err(bad("the zip's entry is broken"));
        }
        let offset = local + 30 + u64::from(le16(&l, 26)?) + u64::from(le16(&l, 28)?);
        if len == 0 || add(offset, len)? > size {
            return Err(bad("the APEX is cut short"));
        }
        return Ok(Region { name: "apex".into(), offset, len });
    }
    Err(bad("the APEX has no filesystem"))
}
