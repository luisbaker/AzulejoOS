// SPDX-License-Identifier: MIT
//! Which carrier profile the modem must use. Until it's told, it sees networks
//! and joins none. The profiles and the database that chooses among them are
//! the phone's own files; only the four small tables needed are read, so no
//! database library is.

use std::{collections::HashMap, env, fs, path::PathBuf};

/// Where the modem itself finds them.
const FOLDER: &str = "/vendor/firmware/carrierconfig";
const HERE: &str = "/usr/lib/omamobile-vendor/modem/root/vendor/firmware/carrierconfig";
/// Writable carrierconfig overlay shared with the modem's file server.
const OVERLAY_HOST: &str = "/var/lib/omamobile-vendor/modem/data/vendor/carrierconfig";
const OVERLAY_MODEM: &str = "/data/vendor/carrierconfig";
const SIZE: usize = 520;
/// For a carrier that the database doesn't know.
const EVERYBODY: &str = "0";
/// Hashed NV items that gate 5G SA per SIM slot:
/// - 0x27d28f4e / 0x6ef0974d (SIM1) and 0x95ef1f72 / 0x4d219997 (SIM2): 0x01 = NSA only, 0x11 = NSA + SA
/// - 0x5d4f1ee5 (SIM1) / 0x4560b819 (SIM2): 0x0a on NSA-only carriers, empty (0) on SA carriers
/// - 0xc0b0140e (SIM1) / 0x118773c3 (SIM2): 0x01 on SA carriers (wildcard-5gsa / voda_de)
const SA_SIM1_MODE_ITEMS: [u32; 2] = [0x27d2_8f4e, 0x6ef0_974d];
const SA_SIM2_MODE_ITEMS: [u32; 2] = [0x95ef_1f72, 0x4d21_9997];
const SA_SIM1_CLEAR_ITEM: u32 = 0x5d4f_1ee5;
const SA_SIM2_CLEAR_ITEM: u32 = 0x4560_b819;
const SA_SIM1_FLAG_ITEM: u32 = 0xc0b0_140e;
const SA_SIM2_FLAG_ITEM: u32 = 0x1187_73c3;
const SA_SIM1_ID: Id = *b"azulejo-5g-sa-sim1\0\0";
const SA_SIM2_ID: Id = *b"azulejo-5g-sa-sim2\0\0";
const SA_MODE_BOTH: u64 = 0x11;

pub type Id = [u8; 20];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub folder: String,
    pub id: Id,
}

impl Choice {
    pub fn stock(id: Id) -> Self { Choice { folder: FOLDER.into(), id } }
}

#[cfg(test)]
pub fn request(id: &Id) -> Vec<u8> { request_in(FOLDER, id) }

pub fn request_in(folder: &str, id: &Id) -> Vec<u8> {
    let mut out = vec![0; SIZE];
    let bytes = folder.as_bytes();
    let len = bytes.len().min(0x100);
    out[..4].copy_from_slice(&(len as u32).to_le_bytes());
    out[4..4 + len].copy_from_slice(&bytes[..len]);
    out[0x104..0x108].copy_from_slice(&(id.len() as u32).to_le_bytes());
    out[0x108..0x108 + id.len()].copy_from_slice(id);
    out
}

fn safe_folder(folder: &str) -> bool {
    !folder.is_empty()
        && folder.len() <= 0x100
        && folder.starts_with('/')
        && folder.ends_with("/carrierconfig")
        && !folder.contains("..")
        && folder.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_.-".contains(&b))
}

/// Exactly a carrier-profile request to a safe carrierconfig folder.
pub fn may_send(data: &[u8]) -> bool {
    if data.len() != SIZE { return false }
    let len = u32::from_le_bytes(data[..4].try_into().unwrap_or([0; 4])) as usize;
    let Some(folder) = data.get(4..4 + len).and_then(|b| std::str::from_utf8(b).ok()).filter(|f| safe_folder(f)) else { return false };
    data.get(0x108..0x11c).and_then(|id| id.try_into().ok()).is_some_and(|id| data == request_in(folder, id))
}

fn hex_id(id: &Id) -> String { id.iter().map(|b| format!("{b:02x}")).collect() }

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 { out.push(value as u8 | 0x80); value >>= 7 }
    out.push(value as u8);
}

fn put_pb_varint(out: &mut Vec<u8>, field: u64, value: u64) {
    put_varint(out, field << 3);
    put_varint(out, value);
}

fn put_pb_bytes(out: &mut Vec<u8>, field: u64, data: &[u8]) {
    put_varint(out, field << 3 | 2);
    put_varint(out, data.len() as u64);
    out.extend_from_slice(data);
}

/// Build a minimal carrierconfig confseq protobuf enabling 5G SA + NSA.
pub fn sa_confseq(name: &str, mode_items: &[u32], clear_item: u32, flag_item: u32) -> Vec<u8> {
    let mut out = vec![];
    put_pb_bytes(&mut out, 1, b"v1.0");
    put_pb_bytes(&mut out, 2, name.as_bytes());
    let mut both = vec![];
    put_pb_varint(&mut both, 3, SA_MODE_BOTH);
    for &nv_id in mode_items {
        let mut entry = vec![];
        put_pb_varint(&mut entry, 1, nv_id as u64);
        put_pb_bytes(&mut entry, 2, &both);
        put_pb_bytes(&mut out, 4, &entry);
    }
    let mut clear = vec![];
    put_pb_varint(&mut clear, 1, clear_item as u64);
    put_pb_bytes(&mut clear, 2, &[]);
    put_pb_bytes(&mut out, 4, &clear);
    let mut one = vec![];
    put_pb_varint(&mut one, 3, 1);
    let mut flag = vec![];
    put_pb_varint(&mut flag, 1, flag_item as u64);
    put_pb_bytes(&mut flag, 2, &one);
    put_pb_bytes(&mut out, 4, &flag);
    out
}

/// Append SIM1 and SIM2 5G SA confseq entries to a carrier manifest.
pub fn unlock_manifest(manifest: &[u8], sim1: &Id, sim2: &Id) -> Vec<u8> {
    let mut out = manifest.to_vec();
    for (slot, id) in [(1u64, sim1), (2u64, sim2)] {
        let mut entry = vec![];
        put_pb_varint(&mut entry, 1, slot);
        put_pb_bytes(&mut entry, 2, id);
        put_pb_varint(&mut entry, 8, 4);
        put_pb_bytes(&mut out, 5, &entry);
    }
    out
}

/// Derive a distinct manifest ID so the modem applies the SA-unlocked overlay.
pub fn unlocked_id(id: &Id) -> Id {
    let mut out = *id;
    for (b, mask) in out[16..20].iter_mut().zip(*b"AZ5G") { *b ^= mask }
    out
}

fn read_varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&b, rest) = data.split_first()?;
        *data = rest;
        value |= ((b & 0x7f) as u64) << shift;
        if b < 0x80 { return Some(value) }
    }
    None
}

/// Extract all 20-byte confseq IDs referenced by a carrier manifest.
pub fn manifest_confseqs(mut data: &[u8]) -> Vec<Id> {
    let mut out = vec![];
    while !data.is_empty() {
        let Some(key) = read_varint(&mut data) else { break };
        match key & 7 {
            0 => if read_varint(&mut data).is_none() { break },
            1 => if let Some((_, rest)) = data.split_at_checked(8) { data = rest } else { break },
            5 => if let Some((_, rest)) = data.split_at_checked(4) { data = rest } else { break },
            2 => {
                let Some(len) = read_varint(&mut data).and_then(|n| usize::try_from(n).ok()) else { break };
                let Some((mut body, rest)) = data.split_at_checked(len) else { break };
                data = rest;
                if key >> 3 != 5 { continue }
                while !body.is_empty() {
                    let Some(skey) = read_varint(&mut body) else { break };
                    match skey & 7 {
                        0 => if read_varint(&mut body).is_none() { break },
                        1 => if let Some((_, r)) = body.split_at_checked(8) { body = r } else { break },
                        5 => if let Some((_, r)) = body.split_at_checked(4) { body = r } else { break },
                        2 => {
                            let Some(slen) = read_varint(&mut body).and_then(|n| usize::try_from(n).ok()) else { break };
                            let Some((val, r)) = body.split_at_checked(slen) else { break };
                            body = r;
                            if skey >> 3 == 2 {
                                if let Ok(id) = val.try_into() { out.push(id) }
                            }
                        }
                        _ => break,
                    }
                }
            }
            _ => break,
        }
    }
    out
}

#[cfg(unix)]
fn stage_overlay(orig_manifest: &[u8], id: &Id, host_dir: &std::path::Path, modem_dir: &str) -> Option<Choice> {
    if !safe_folder(modem_dir) { return None }
    let manifests_dir = host_dir.join("manifests");
    let confseqs_dir = host_dir.join("confseqs");
    fs::create_dir_all(&manifests_dir).ok()?;
    fs::create_dir_all(&confseqs_dir).ok()?;
    fs::write(confseqs_dir.join(hex_id(&SA_SIM1_ID)), sa_confseq("azulejo_sa.sim1", &SA_SIM1_MODE_ITEMS, SA_SIM1_CLEAR_ITEM, SA_SIM1_FLAG_ITEM)).ok()?;
    fs::write(confseqs_dir.join(hex_id(&SA_SIM2_ID)), sa_confseq("azulejo_sa.sim2", &SA_SIM2_MODE_ITEMS, SA_SIM2_CLEAR_ITEM, SA_SIM2_FLAG_ITEM)).ok()?;
    for cid in manifest_confseqs(orig_manifest) {
        let name = hex_id(&cid);
        let link = confseqs_dir.join(&name);
        if fs::symlink_metadata(&link).is_err() {
            let target = format!("{FOLDER}/confseqs/{name}");
            let _ = std::os::unix::fs::symlink(target, link);
        }
    }
    let new_id = unlocked_id(id);
    let patched = unlock_manifest(orig_manifest, &SA_SIM1_ID, &SA_SIM2_ID);
    fs::write(manifests_dir.join(hex_id(&new_id)), patched).ok()?;
    Some(Choice { folder: modem_dir.into(), id: new_id })
}

#[cfg(not(unix))]
fn stage_overlay(_: &[u8], _: &Id, _: &std::path::Path, _: &str) -> Option<Choice> { None }

/// By the start of the subscriber's number, which isn't kept.
pub fn find(imsi: &str) -> Option<Choice> {
    let folder = env::var_os("AZULEJO_MODEM_PROFILES").map_or_else(|| HERE.into(), PathBuf::from);
    let id = choose(&File(fs::read(folder.join("cfg.db")).ok()?), imsi)?;
    let orig = fs::read(folder.join("manifests").join(hex_id(&id))).ok()?;
    let host_overlay = env::var_os("AZULEJO_MODEM_PROFILES_OVERLAY").map_or_else(|| OVERLAY_HOST.into(), PathBuf::from);
    let modem_overlay = env::var("AZULEJO_MODEM_PROFILES_MODEM").unwrap_or_else(|_| OVERLAY_MODEM.into());
    Some(stage_overlay(&orig, &id, &host_overlay, &modem_overlay).unwrap_or_else(|| Choice::stock(id)))
}

fn choose(file: &File, imsi: &str) -> Option<Id> {
    let profiles: HashMap<String, String> = file.table("confmap")?.into_iter().filter_map(|r| Some((r.first()?.clone(), r.get(2)?.clone()))).collect();
    let parents: HashMap<String, String> = file.table("carrier_parent")?.into_iter().filter_map(|r| Some((r.first()?.clone(), r.get(1)?.clone()))).collect();
    let mut found: Vec<(usize, String)> = file.table("carrier_info")?.into_iter().filter_map(|r| {
        let [carrier, network, who, spn, _, gid1, gid2, _, iccid, ..] = &r[..] else { return None };
        // The rest is on the SIM, and isn't read.
        let everybody = [spn, gid1, gid2].iter().all(|p| matches!(p.as_str(), "%" | "")) && iccid.is_empty();
        (everybody && imsi.starts_with(network.as_str()) && matches(who, imsi)).then(|| (network.len() * 100 + who.len(), carrier.clone()))
    }).collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    let of = |carrier: &String| profiles.get(carrier).or_else(|| profiles.get(parents.get(carrier)?));
    let text = found.iter().find_map(|(_, c)| of(c)).or_else(|| profiles.get(EVERYBODY))?;
    let mut id = [0; 20];
    if text.len() != 40 || !text.is_ascii() { return None }
    for (i, b) in id.iter_mut().enumerate() { *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()? }
    Some(id)
}

/// `_` is any digit, and `%`, at the end, any number of them.
fn matches(pattern: &str, imsi: &str) -> bool {
    let start = pattern.trim_end_matches('%');
    let long = if pattern.ends_with('%') { imsi.len() >= start.len() } else { imsi.len() == start.len() };
    long && start.bytes().zip(imsi.bytes()).all(|(p, i)| p == b'_' || p == i)
}

/// A SQLite database, to read whole tables of. What it can't follow, such as
/// a row longer than a page, is left out.
struct File(Vec<u8>);

fn number(data: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0;
    for i in 0..9 {
        let b = *data.get(*at)?;
        *at += 1;
        if i == 8 { return Some(value << 8 | b as u64) }
        value = value << 7 | (b & 0x7f) as u64;
        if b < 0x80 { break }
    }
    Some(value)
}

fn row(data: &[u8]) -> Option<Vec<String>> {
    let mut at = 0;
    let mut body = number(data, &mut at)? as usize;
    let (end, mut out) = (body, vec![]);
    while at < end {
        let kind = number(data, &mut at)?;
        let size = match kind { 0 | 8 | 9 => 0, 1..=4 => kind as usize, 5 => 6, 6 | 7 => 8, 10 | 11 => return None, n => (n as usize - 12) / 2 };
        let value = data.get(body..body.checked_add(size)?)?;
        body += size;
        out.push(match kind {
            0 => String::new(),
            8 | 9 => (kind - 8).to_string(),
            1..=6 => value.iter().skip(1).fold(value[0] as i8 as i64, |n, b| n << 8 | *b as i64).to_string(),
            n if n >= 13 && n % 2 == 1 => String::from_utf8_lossy(value).into_owned(),
            _ => String::new(),
        });
    }
    Some(out)
}

impl File {
    fn page(&self) -> usize { match self.0.get(16..18) { Some([0, 1]) => 65536, Some(s) => u16::from_be_bytes([s[0], s[1]]) as usize, None => 0 } }

    fn rows(&self, number_of: usize, depth: u8, out: &mut Vec<Vec<String>>) -> Option<()> {
        let size = self.page();
        if size < 512 || depth > 12 { return None }
        let start = number_of.checked_sub(1)?.checked_mul(size)?;
        let page = self.0.get(start..start + size)?;
        let head = if number_of == 1 { 100 } else { 0 };
        let two = |at: usize| Some(u16::from_be_bytes(page.get(at..at + 2)?.try_into().ok()?) as usize);
        let four = |at: usize| Some(u32::from_be_bytes(page.get(at..at + 4)?.try_into().ok()?) as usize);
        let kind = page[head];
        let cells = head + match kind { 5 => 12, 13 => 8, _ => return None };
        for i in 0..two(head + 3)? {
            let mut at = two(cells + 2 * i)?;
            if kind == 5 { self.rows(four(at)?, depth + 1, out)?; continue }
            let length = number(page, &mut at)? as usize;
            number(page, &mut at)?;
            if let Some(row) = at.checked_add(length).and_then(|end| page.get(at..end)).and_then(row) { out.push(row) }
        }
        if kind == 5 { self.rows(four(head + 8)?, depth + 1, out)? }
        Some(())
    }

    fn table(&self, name: &str) -> Option<Vec<Vec<String>>> {
        if !self.0.starts_with(b"SQLite format 3\0") { return None }
        let (mut all, mut out) = (vec![], vec![]);
        self.rows(1, 0, &mut all)?;
        let root = all.iter().find(|r| r.len() > 3 && r[0] == "table" && r[1] == name)?[3].parse().ok()?;
        self.rows(root, 0, &mut out)?;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made up, with SQLite itself: 900 carriers, so that a table has more
    /// than one page. See `profile.sql`.
    fn made_up() -> File { File(include_bytes!("../../tests/profile.db").to_vec()) }

    #[test]
    fn a_carrier_has_its_profile() {
        let file = made_up();
        assert_eq!(file.table("carrier_info").unwrap().len(), 906);
        let of = |imsi: &str| choose(&file, imsi).map(|id| id[0]);
        assert_eq!(of("001010000000001"), Some(0x11), "its own");
        assert_eq!(of("001015500000001"), Some(0x22), "that of some of its subscribers");
        assert_eq!(of("001020000000001"), Some(0x33), "that of the one it belongs to");
        assert_eq!(of("001030000000001"), Some(0xee), "not one that asks for more than the number");
        assert_eq!(of("999990000000001"), Some(0xee), "everybody's");
        assert_eq!(of("310899000000001"), Some(0xee), "one with none, from the last page");
    }

    #[test]
    fn a_broken_file_is_no_answer() {
        assert_eq!(choose(&File(vec![]), "001010000000001"), None);
        let whole = made_up().0;
        for cut in (0..whole.len()).step_by(997) { choose(&File(whole[..cut].to_vec()), "001010000000001"); }
        for at in (0..whole.len()).step_by(61) {
            let mut bad = whole.clone();
            bad[at] ^= 0xff;
            choose(&File(bad), "001010000000001");
        }
    }

    #[test]
    fn only_a_profile_is_sent() {
        let good = request(&[7; 20]);
        assert!(good.len() == 520 && may_send(&good));
        let overlay = request_in(OVERLAY_MODEM, &[7; 20]);
        assert!(overlay.len() == 520 && may_send(&overlay));
        assert!(!may_send(&request_in("/etc/passwd", &[7; 20])));
        assert!(!may_send(&request_in("/data/../carrierconfig", &[7; 20])));
        for at in [0, 4, 40, 0x104, 0x11c, 519] { let mut bad = good.clone(); bad[at] ^= 1; assert!(!may_send(&bad), "{at}") }
        assert!(!may_send(&[]) && !may_send(&good[1..]));
    }

    #[test]
    fn sa_confseq_and_manifest_unlock() {
        let sim1 = sa_confseq("azulejo_sa.sim1", &SA_SIM1_MODE_ITEMS, SA_SIM1_CLEAR_ITEM, SA_SIM1_FLAG_ITEM);
        let sim2 = sa_confseq("azulejo_sa.sim2", &SA_SIM2_MODE_ITEMS, SA_SIM2_CLEAR_ITEM, SA_SIM2_FLAG_ITEM);
        // Must contain both hashed NV items with 0x11 (NSA + SA) payload (18 11) and the SA flag (18 01).
        assert_eq!(sim1.windows(2).filter(|w| *w == [0x18, 0x11]).count(), 2);
        assert_eq!(sim2.windows(2).filter(|w| *w == [0x18, 0x11]).count(), 2);
        assert_eq!(sim1.windows(2).filter(|w| *w == [0x18, 0x01]).count(), 1);
        assert_eq!(sim2.windows(2).filter(|w| *w == [0x18, 0x01]).count(), 1);
        let orig = unlock_manifest(&[], &[0x11; 20], &[0x22; 20]);
        assert_eq!(manifest_confseqs(&orig), vec![[0x11; 20], [0x22; 20]]);
        let patched = unlock_manifest(&orig, &SA_SIM1_ID, &SA_SIM2_ID);
        assert_eq!(manifest_confseqs(&patched), vec![[0x11; 20], [0x22; 20], SA_SIM1_ID, SA_SIM2_ID]);
        let base_id = [0xaa; 20];
        assert_ne!(unlocked_id(&base_id), base_id);
        assert_eq!(unlocked_id(&unlocked_id(&base_id)), base_id);
    }

    #[test]
    fn patterns() {
        assert!(matches("%", "20801") && matches("20801_5%", "2080175") && matches("20801", "20801"));
        assert!(!matches("20801_5%", "2080176") && !matches("20801", "208011") && !matches("208011%", "20801"));
    }
}
