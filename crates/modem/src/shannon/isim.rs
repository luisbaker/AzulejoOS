// SPDX-License-Identifier: MIT
//! The one file of a SIM that is read: where its network's calls server is,
//! for networks that don't say it when the connection starts.

use std::net::Ipv6Addr;

use super::sit::u16_at;

const SIZE: usize = 560;
const FILE: [u8; 2] = 0x6f09u16.to_le_bytes();
const FOLDER: [u8; 4] = [0x00, 0x3f, 0xff, 0x7f];
/// How the application for the network's calls starts.
const NAME: [u8; 7] = [0xa0, 0, 0, 0, 0x87, 0x10, 0x04];
const ABOUT: u8 = 0xc0;
const RECORD: u8 = 0xb2;

fn request(command: u8, app: &[u8], p: [u8; 3]) -> Vec<u8> {
    let mut out = vec![0; SIZE];
    out[..2].copy_from_slice(&[command, 5]);
    out[2..4].copy_from_slice(&FILE);
    out[4] = FOLDER.len() as u8;
    out[5..9].copy_from_slice(&FOLDER);
    out[17..20].copy_from_slice(&p);
    out[543] = app.len() as u8;
    out[544..544 + app.len()].copy_from_slice(app);
    out
}
pub fn about(app: &[u8]) -> Vec<u8> { request(ABOUT, app, [0, 0, 15]) }
pub fn record(app: &[u8], number: u8, size: u8) -> Vec<u8> { request(RECORD, app, [number, 4, size]) }

/// Exactly the two requests above, byte for byte.
pub fn may_read(data: &[u8]) -> bool {
    let app = || data.get(544..544 + *data.get(543)? as usize).filter(|a| a.starts_with(&NAME) && a.len() <= 16);
    data.len() == SIZE && app().is_some_and(|app| {
        data == about(app) || data[17] != 0 && data[17] != 255 && data[19] != 0 && data == record(app, data[17], data[19])
    })
}

/// The application, among a SIM's.
pub fn app(apps: &[&[u8]]) -> Option<Vec<u8>> {
    apps.iter().filter(|a| a[0] == 5 && a[1] == 5 && a[3] <= 16).map(|a| a[4..4 + a[3] as usize].to_vec()).find(|a| a.starts_with(&NAME))
}

/// The SIM's answer, when it's a good one.
pub fn content(data: &[u8]) -> Option<&[u8]> {
    matches!(data.first(), Some(0x90 | 0x91)).then_some(())?;
    data.get(4..4 + u16_at(data, 2)? as usize)
}

/// A tag's content, and what follows it.
fn tag(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (at, length) = match *data.get(1)? { 0x81 => (3, *data.get(2)?), n if n < 0x80 => (2, n), _ => return None };
    let end = at + length as usize;
    Some((data[0], data.get(at..end)?, &data[end..]))
}

/// How long the file's records are, and how many.
pub fn records(data: &[u8]) -> Option<(u8, u8)> {
    if data.first() == Some(&0x62) {
        let mut rest = tag(data)?.1;
        while !rest.is_empty() {
            let (name, value, after) = tag(rest)?;
            if name == 0x82 && value.len() >= 5 {
                let size = u16::from_be_bytes([value[2], value[3]]);
                return u8::try_from(size).ok().filter(|s| *s > 0 && value[4] > 0).map(|s| (s, value[4]));
            }
            rest = after;
        }
        return None;
    }
    let size = *data.get(14).filter(|s| **s > 0)?;
    let count = u16::from_be_bytes([data[2], data[3]]) / size as u16;
    (count > 0).then_some((size, count.min(255) as u8))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Server { Address(Ipv6Addr), Name(String) }

pub fn server(record: &[u8]) -> Option<Server> {
    let (0x80, value, _) = tag(record)? else { return None };
    let (kind, address) = value.split_first()?;
    let text = std::str::from_utf8(address).unwrap_or("").trim_end_matches(['\0', '.']);
    match kind {
        2 => <[u8; 16]>::try_from(address).ok().map(Ipv6Addr::from).or_else(|| text.parse().ok()).map(Server::Address),
        0 if (1..=253).contains(&text.len()) && text.split('.').all(|l| (1..=63).contains(&l.len()) && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) => Some(Server::Name(text.to_lowercase())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: [u8; 9] = [0xa0, 0, 0, 0, 0x87, 0x10, 0x04, 1, 2];

    #[test]
    fn only_this_file_can_be_read() {
        assert!(may_read(&about(&APP)) && may_read(&record(&APP, 3, 80)));
        for at in 0..SIZE {
            let mut other = about(&APP);
            other[at] ^= 0x40;
            // Another subscriber's end of the name is still the same file.
            assert_eq!(may_read(&other), (551..553).contains(&at), "byte {at}");
        }
        assert!(!may_read(&record(&APP, 0, 80)) && !may_read(&about(&[0xa0, 0, 0, 0, 0x87, 0x10, 0x02])) && !may_read(&[]));
    }

    #[test]
    fn what_the_file_says() {
        assert_eq!(records(&[0x62, 7, 0x82, 5, 0x42, 0x21, 0, 80, 3]), Some((80, 3)));
        assert_eq!(records(&[0, 0, 0, 160, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 80]), Some((80, 2)));
        assert_eq!((records(&[]), records(&[0x62, 9, 1]), records(&[0x62, 2, 0x82, 0])), (None, None, None));
        assert_eq!(server(b"\x80\x20\x00PCSCF.example"), None, "cut");
        assert_eq!(server(b"\x80\x0e\x00PCSCF.example\xff\xff"), Some(Server::Name("pcscf.example".into())));
        assert_eq!(server(b"\x80\x0c\x022001:db8::1"), Some(Server::Address("2001:db8::1".parse().unwrap())));
        for junk in [&b""[..], &[255; 8], &[0x80, 1, 0], b"\x80\x04\x00a b", &[0x80, 0x82, 1]] { assert_eq!(server(junk), None) }
        assert_eq!(content(&[0x90, 0, 2, 0, 7, 8]), Some(&[7, 8][..]));
        assert_eq!((content(&[0x6a, 0x82, 0, 0]), content(&[0x90, 0, 9, 0, 1])), (None, None));
    }
}
