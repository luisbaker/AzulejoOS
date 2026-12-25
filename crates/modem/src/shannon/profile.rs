// SPDX-License-Identifier: MIT
//! Which carrier profile the modem must use. Until it's told, it sees networks
//! and joins none. The profiles and the database that chooses among them are
//! the phone's own files; only the four small tables needed are read, so no
//! database library is.

use std::{collections::HashMap, env, fs, path::PathBuf};

/// Where the modem itself finds them.
const FOLDER: &str = "/vendor/firmware/carrierconfig";
const HERE: &str = "/usr/lib/omamobile-vendor/modem/root/vendor/firmware/carrierconfig";
const SIZE: usize = 520;
/// For a carrier that the database doesn't know.
const EVERYBODY: &str = "0";

pub type Id = [u8; 20];

pub fn request(id: &Id) -> Vec<u8> {
    let mut out = vec![0; SIZE];
    out[..4].copy_from_slice(&(FOLDER.len() as u32).to_le_bytes());
    out[4..4 + FOLDER.len()].copy_from_slice(FOLDER.as_bytes());
    out[0x104..0x108].copy_from_slice(&(id.len() as u32).to_le_bytes());
    out[0x108..0x108 + id.len()].copy_from_slice(id);
    out
}
/// Exactly the request above.
pub fn may_send(data: &[u8]) -> bool {
    data.len() == SIZE && data.get(0x108..0x11c).and_then(|id| id.try_into().ok()).is_some_and(|id| data == request(id))
}

/// By the start of the subscriber's number, which isn't kept.
pub fn find(imsi: &str) -> Option<Id> {
    let folder = env::var_os("AZULEJO_MODEM_PROFILES").map_or_else(|| HERE.into(), PathBuf::from);
    let id = choose(&File(fs::read(folder.join("cfg.db")).ok()?), imsi)?;
    let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
    folder.join("manifests").join(name).is_file().then_some(id)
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
        for at in [0, 4, 40, 0x104, 0x11c, 519] { let mut bad = good.clone(); bad[at] ^= 1; assert!(!may_send(&bad), "{at}") }
        assert!(!may_send(&[]) && !may_send(&good[1..]));
    }

    #[test]
    fn patterns() {
        assert!(matches("%", "20801") && matches("20801_5%", "2080175") && matches("20801", "20801"));
        assert!(!matches("20801_5%", "2080176") && !matches("20801", "208011") && !matches("208011%", "20801"));
    }
}
