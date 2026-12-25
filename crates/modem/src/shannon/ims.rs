// SPDX-License-Identifier: MIT
//! Calls and texts over 4G: how the modem's own part for them is told of its
//! connection, and its calls.

use std::net::Ipv6Addr;

use super::sit::u16_at;
use crate::modem::CallState;

/// The connection for calls has this number, the internet's is 1.
pub const CONNECTION: u8 = 2;
pub const START: [u8; 2] = [1, 1];
pub const LEAVE: [u8; 3] = [1, CONNECTION, 0];

/// What the network is told of this phone, and how often it's asked again.
pub fn menu() -> Vec<u8> {
    let mut items = vec![];
    for tag in [523u16, 527, 529, 531, 533] {
        items.extend(tag.to_le_bytes());
        items.extend(30u32.to_le_bytes());
    }
    for (tag, value) in [(772u16, "Google"), (773, "Pixel 7 Pro"), (775, "AzulejoOS"), (776, "Linux"), (519, "Google Pixel 7 Pro / AzulejoOS")] {
        items.extend(tag.to_le_bytes());
        items.extend(value.as_bytes());
        items.extend(b"##");
    }
    [&[0][..], &(items.len() as u16).to_le_bytes(), &items].concat()
}

/// That the network's own settings are as the modem has them.
pub fn settings_menu() -> Vec<u8> { vec![0, 6, 0, 0x09, 0x03, 1, 0, 0, 0] }

/// The calls servers that a connection's answer names.
pub fn servers(answer: &[u8]) -> (Vec<[u8; 4]>, Vec<[u8; 16]>) {
    let (mut v4, mut v6) = (vec![], vec![]);
    let four = |at: usize| answer.get(at..at + 4).and_then(|a| <[u8; 4]>::try_from(a).ok());
    let six = |at: usize| answer.get(at..at + 16).and_then(|a| <[u8; 16]>::try_from(a).ok());
    if answer.len() >= 132 {
        if matches!(answer[0x42], 1 | 3) { v4.extend((0..3).filter_map(|i| four(0x43 + 4 * i))) }
        if matches!(answer[0x42], 2 | 3) { v6.extend((0..3).filter_map(|i| six(0x4f + 16 * i))) }
    }
    if answer.len() >= 0xea && answer[0x84] >= 2 {
        v4.extend((0..5).filter_map(|i| four(0x86 + 4 * i)));
        v6.extend((0..5).filter_map(|i| six(0x9a + 16 * i)));
    }
    fn tidy<const N: usize>(list: Vec<[u8; N]>) -> Vec<[u8; N]> {
        let mut out: Vec<[u8; N]> = vec![];
        for a in list { if a != [0; N] && !out.contains(&a) { out.push(a) } }
        out
    }
    (tidy(v4), tidy(v6))
}

/// Tells the modem's calls part to use this connection. `None` when there's
/// no address, or no server to go to.
pub fn join(answer: &[u8], others: &[Ipv6Addr]) -> Option<Vec<u8>> {
    if answer.len() < 132 || u16_at(answer, 0) != Some(0) || answer[2] != CONNECTION || !matches!(answer[3], 1 | 2) { return None }
    let has = |kind: u8, from: usize, to: usize| matches!(answer[4], k if k & kind != 0 && k < 4) && answer[from..to].iter().any(|b| *b != 0);
    let (four, six) = (has(1, 5, 9), has(2, 9, 25));
    let (mut v4, mut v6) = servers(answer);
    if !four { v4.clear() }
    if !six { v6.clear() }
    if v4.is_empty() && v6.is_empty() && six { v6.extend(others.iter().map(Ipv6Addr::octets)) }
    v4.truncate(3);
    v6.truncate(3);
    if v4.is_empty() && v6.is_empty() { return None }
    let part = |on: bool, from: usize, size: usize| if on { answer[from..from + size].to_vec() } else { vec![0; size] };
    let mut out = vec![2, four as u8 | (six as u8) << 1];
    out.extend(part(four, 5, 4));
    out.extend(part(six, 9, 16));
    out.extend([17, 0, 0, 1, 0, 0, 35, 0, 0, 0, 1]);
    out.extend([0; 6]);
    out.push(v4.len() as u8);
    out.extend(v4.concat());
    out.push(v6.len() as u8);
    out.extend(v6.concat());
    for (a, b) in [(0x1a, 0x1e), (0x2e, 0x32)] {
        out.extend(part(four, a, 4));
        out.extend(part(six, b, 16));
    }
    out.extend([0; 80]);
    out.extend([12, 0, 1, 0, 8, 0]);
    out.extend([0; 8 + 488]);
    Some(out)
}

pub fn dial(number: &str) -> Vec<u8> {
    let mut out = vec![0; 679];
    out[0] = 1;
    out[3..5].copy_from_slice(&(number.len() as u16).to_le_bytes());
    out[5..5 + number.len()].copy_from_slice(number.as_bytes());
    out
}

/// A voice call's number in the modem, and its state.
pub fn call(data: &[u8]) -> Option<(u8, CallState)> {
    if data.len() < 11 || u16_at(data, 0) != Some(1) { return None }
    let state = match data[3] {
        0 | 8 => CallState::Active, 1 | 7 => CallState::Held, 2 => CallState::Dialing, 3 => CallState::RingingOut,
        4 => CallState::RingingIn, 5 => CallState::Waiting, 6 => CallState::Ended { normally: data[7] == 16 }, _ => return None,
    };
    Some((data[2], state))
}

pub fn ring(data: &[u8]) -> Option<(u8, String)> {
    if u16_at(data, 0) != Some(1) { return None }
    let number = data.get(5..5 + u16_at(data, 3)? as usize)?;
    Some((data[2], String::from_utf8_lossy(number).chars().filter(|c| !c.is_control()).take(64).collect()))
}

/// Whether calls, and texts, can be made.
pub fn registered(data: &[u8]) -> Option<(bool, bool)> {
    let (state, can) = (*data.first()?, *data.get(1)?);
    Some((state == 2 && can & 1 != 0, state == 2 && can & 2 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> Vec<u8> {
        let mut a = vec![0; 292];
        (a[2], a[3], a[4], a[0x42]) = (2, 2, 2, 2);
        a[9..11].copy_from_slice(&[0x20, 1]);
        a[0x4f..0x51].copy_from_slice(&[0x20, 2]);
        a
    }

    #[test]
    fn joining() {
        let out = join(&answer(), &[]).unwrap();
        assert_eq!((&out[..2], &out[6..8], &out[22..33]), (&[2, 2][..], &[0x20, 1][..], &[17, 0, 0, 1, 0, 0, 35, 0, 0, 0, 1][..]));
        assert_eq!((out[39], out[40], &out[41..43]), (0, 1, &[0x20, 2][..]));
        // As long as the modem wants it: the fixed part, and one server here.
        assert_eq!(out.len(), 41 + 16 + 40 + 80 + 6 + 496);
        let mut none = answer();
        none[0x42] = 0;
        assert_eq!(join(&none, &[]), None);
        assert_eq!(join(&none, &["2002::".parse().unwrap()]), Some(out));
        for (at, value) in [(0, 1), (2, 1), (3, 0), (4, 5), (9, 0)] {
            let mut bad = answer();
            bad[at] = value;
            if at == 9 { bad[10] = 0 }
            assert_eq!(join(&bad, &[]), None, "{at}");
        }
        assert_eq!(join(&[], &[]), None);
    }

    #[test]
    fn calls() {
        assert_eq!(call(&[1, 0, 7, 6, 0, 0, 0, 16, 0, 0, 0]), Some((7, CallState::Ended { normally: true })));
        assert_eq!(call(&[1, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0]), Some((7, CallState::Active)));
        assert_eq!((call(&[2, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0]), call(&[1, 0, 7])), (None, None));
        assert_eq!(ring(b"\x01\0\x02\x03\x00123"), Some((2, "123".into())));
        assert_eq!((ring(b"\x01\0\x02\x09\x00123"), ring(&[])), (None, None));
        let out = dial("+12025550100");
        assert_eq!((out.len(), &out[..8]), (679, &[1, 0, 0, 12, 0, b'+', b'1', b'2'][..]));
        assert_eq!([registered(&[2, 3]), registered(&[2, 1]), registered(&[1, 3]), registered(&[2])], [Some((true, true)), Some((true, false)), Some((false, false)), None]);
        assert_eq!(menu().len(), 3 + menu()[1] as usize + menu()[2] as usize * 256);
    }
}
