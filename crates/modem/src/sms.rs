// SPDX-License-Identifier: MIT
//! Text messages as the network carries them (3GPP TS 23.038 and 23.040).

const GSM: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞ\u{1b}ÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";
const MORE: [(u8, char); 10] = [(10, '\u{c}'), (20, '^'), (40, '{'), (41, '}'), (47, '\\'), (60, '['), (61, '~'), (62, ']'), (64, '|'), (101, '€')];
const ESCAPE: u8 = 27;
/// Where a picture message is announced.
pub const PICTURES: u16 = 2948;
pub const LONGEST: usize = 1600;

fn letter(c: char) -> Option<Vec<u8>> {
    let plain = GSM.chars().position(|g| g == c).map(|i| i as u8).filter(|i| *i != ESCAPE);
    plain.map(|i| vec![i]).or_else(|| MORE.iter().find(|(_, m)| *m == c).map(|(i, _)| vec![ESCAPE, *i]))
}

/// How many 7-bit letters a header of this many bytes takes.
fn filled(header: usize) -> usize { (header * 8).div_ceil(7) }

fn pack(letters: &[u8], header: &[u8]) -> (u8, Vec<u8>) {
    let count = filled(header.len()) + letters.len();
    let mut out = vec![0; (count * 7).div_ceil(8)];
    out[..header.len()].copy_from_slice(header);
    for (i, letter) in letters.iter().enumerate() {
        let bit = (filled(header.len()) + i) * 7;
        let value = (*letter as u16) << (bit % 8);
        out[bit / 8] |= value as u8;
        if value > 255 { out[bit / 8 + 1] |= (value >> 8) as u8 }
    }
    (count as u8, out)
}

fn unpack(data: &[u8], count: usize, skip: usize) -> Option<String> {
    let gsm: Vec<char> = GSM.chars().collect();
    let data = data.get(..(count * 7).div_ceil(8))?;
    let (mut out, mut more) = (String::new(), false);
    for i in skip..count {
        let bit = i * 7;
        let pair = data[bit / 8] as u16 | (*data.get(bit / 8 + 1).unwrap_or(&0) as u16) << 8;
        let value = (pair >> (bit % 8)) as u8 & 127;
        if std::mem::take(&mut more) { out.push(MORE.iter().find(|(i, _)| *i == value).map_or('\u{fffd}', |(_, c)| *c)) }
        else if value == ESCAPE { more = true }
        else { out.push(gsm[value as usize]) }
    }
    Some(out)
}

/// A typed number without its spaces and marks, or nothing if it isn't one.
pub fn number(typed: &str) -> Option<String> {
    let out: String = typed.chars().filter(|c| !c.is_whitespace() && !"().-/".contains(*c)).collect();
    let digits = out.strip_prefix('+').unwrap_or(&out);
    ((3..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())).then_some(out)
}

/// The parts to send, each as the network takes it. `reference` tells the
/// parts of this message from another's. `number` is one of `number()`'s.
pub fn submit(number: &str, text: &str, reference: u8) -> Option<Vec<Vec<u8>>> {
    if text.trim().is_empty() || text.chars().count() > LONGEST { return None }
    let letters: Option<Vec<Vec<u8>>> = text.chars().map(letter).collect();
    let gsm = letters.is_some();
    let units = letters.unwrap_or_else(|| text.chars().map(|c| c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_be_bytes()).collect()).collect());
    let (one, each) = if gsm { (160, 153) } else { (140, 134) };
    let limit = if units.iter().map(Vec::len).sum::<usize>() <= one { one } else { each };
    let mut parts: Vec<Vec<u8>> = vec![vec![]];
    for unit in units {
        // A letter is never cut in two.
        if parts.last()?.len() + unit.len() > limit { parts.push(vec![]) }
        parts.last_mut()?.extend(unit);
    }
    let digits: Vec<u8> = number.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    let total = u8::try_from(parts.len()).ok()?;
    Some(parts.iter().enumerate().map(|(i, part)| {
        let header = if total > 1 { vec![5, 0, 3, reference, total, i as u8 + 1] } else { vec![] };
        let (length, body) = if gsm { pack(part, &header) } else { ((header.len() + part.len()) as u8, [&header[..], part].concat()) };
        let mut out = vec![if total > 1 { 0x41 } else { 1 }, 0, digits.len() as u8, if number.starts_with('+') { 0x91 } else { 0x81 }];
        out.extend(digits.chunks(2).map(|d| d[0] | d.get(1).unwrap_or(&15) << 4));
        out.extend([0, if gsm { 0 } else { 8 }, length]);
        out.extend(body);
        out
    }).collect())
}

/// Which part of which long message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part { pub reference: u16, pub total: u8, pub number: u8 }

/// No `Debug`: it's the owner's.
#[derive(Clone, PartialEq)]
pub struct Text {
    pub number: String,
    pub text: String,
    /// "2026-12-25T10:20:30+01:00", or nothing if the network's makes no sense.
    pub time: Option<String>,
    pub part: Option<Part>,
    /// What a picture message's announcement says.
    pub data: Vec<u8>,
}

fn time(stamp: &[u8]) -> Option<String> {
    let two = |b: u8| (b & 15) * 10 + (b >> 4);
    if stamp[..6].iter().any(|b| b & 15 > 9 || b >> 4 > 9) { return None }
    let [year, month, day, hour, minute, second] = [0, 1, 2, 3, 4, 5].map(|i| two(stamp[i]));
    let zone = two(stamp[6] & 0xf7) as u32 * 15;
    let good = (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 60 && zone <= 14 * 60;
    good.then(|| format!("20{year:02}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{}{:02}:{:02}", if stamp[6] & 8 != 0 { '-' } else { '+' }, zone / 60, zone % 60))
}

/// Reads a received message.
pub fn deliver(pdu: &[u8]) -> Option<Text> {
    let (&first, &digits, &kind) = (pdu.first()?, pdu.get(1)?, pdu.get(2)?);
    if first & 3 != 0 { return None }
    let end = 3 + (digits as usize).div_ceil(2);
    let from = pdu.get(3..end)?;
    let number = if kind & 0x70 == 0x50 { unpack(from, digits as usize * 4 / 7, 0)? } else {
        let all: String = from.iter().flat_map(|b| [b & 15, b >> 4]).take(digits as usize).map(|d| char::from_digit(d as u32, 10)).collect::<Option<_>>()?;
        if kind & 0x70 == 0x10 { format!("+{all}") } else { all }
    };
    let rest = pdu.get(end..)?;
    let (coding, time) = (*rest.get(1)?, time(rest.get(2..9)?));
    let (length, data) = (*rest.get(9)? as usize, &rest[10..]);
    let (mut header, mut part, mut port) = (0, None, None);
    if first & 0x40 != 0 {
        header = *data.first()? as usize + 1;
        let mut items = data.get(1..header)?;
        while !items.is_empty() {
            let (tag, size) = (items[0], *items.get(1)? as usize);
            let value = items.get(2..2 + size)?;
            match (tag, value) {
                (0, &[reference, total, number]) => part = Some(Part { reference: reference as u16, total, number }),
                (8, &[a, b, total, number]) => part = Some(Part { reference: u16::from_be_bytes([a, b]), total, number }),
                (5, &[a, b, ..]) => port = Some(u16::from_be_bytes([a, b])),
                _ => {}
            }
            items = &items[2 + size..];
        }
        // Nonsense there doesn't cost the owner the message.
        part = part.filter(|p| p.total > 1 && (1..=p.total).contains(&p.number));
    }
    let alphabet = match coding >> 4 {
        0..=7 if coding & 0x20 != 0 => 1,
        0..=7 => coding >> 2 & 3,
        12 | 13 => 0,
        14 => 2,
        15 => coding >> 2 & 1,
        _ => 0,
    };
    let (mut text, mut kept) = (String::new(), vec![]);
    match alphabet {
        0 => text = unpack(data, length, filled(header))?,
        2 => {
            let units: Vec<u16> = data.get(header..length)?.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
            text = String::from_utf16_lossy(&units);
        }
        _ if port == Some(PICTURES) => kept = data.get(header..length)?.into(),
        _ => text = "Received a multimedia or binary message that this phone cannot display yet.".into(),
    }
    Some(Text { number, text, time, part, data: kept })
}

/// A message as it arrives, for tests here and elsewhere.
#[cfg(test)]
pub fn arriving(number: &str, text: &str) -> Vec<Vec<u8>> {
    submit(number, text, 7).unwrap().into_iter().map(|sent| {
        let to = 4 + (sent[2] as usize).div_ceil(2);
        [&[sent[0] & 0x40, sent[2], sent[3]][..], &sent[4..to], &sent[to..to + 2], &[0x62, 0x21, 0x52, 0x01, 0x02, 0x03, 0x40], &sent[to + 2..]].concat()
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(text: &str) -> (usize, String) {
        let parts: Vec<Text> = arriving("+12025550123", text).iter().map(|p| deliver(p).unwrap()).collect();
        assert!(parts.iter().enumerate().all(|(i, p)| p.number == "+12025550123" && p.part.is_none_or(|q| q.number as usize == i + 1 && q.total as usize == parts.len())));
        (parts.len(), parts.into_iter().map(|p| p.text).collect())
    }

    #[test]
    fn there_and_back() {
        for (text, parts) in [("Olá €", 1), ("hello {you} ~ [é]", 1), ("não 😀", 1)] { assert_eq!(joined(text), (parts, text.to_string())) }
        for (text, parts) in [("a".repeat(160), 1), ("a".repeat(161), 2), ("a".repeat(306), 2), ("a".repeat(307), 3), ("ç".repeat(70), 1), ("ç".repeat(71), 2), ("ç".repeat(135), 3),
            // A pair that doesn't fit goes to the next part whole.
            ("a".repeat(152) + "€€€€€", 2), ("ç".repeat(66) + "😀😀😀", 2)] {
            assert_eq!(joined(&text), (parts, text));
        }
        assert_eq!(joined(&"€".repeat(LONGEST)).1.chars().count(), LONGEST);
        assert!(arriving("+12025550123", &"ç".repeat(LONGEST)).iter().all(|p| p.len() <= 176));
    }

    #[test]
    fn known_messages() {
        let hello = [0, 11, 0x91, 0x21, 0x20, 0x55, 0x10, 0x32, 0xf3, 0, 0, 0x62, 0x21, 0x52, 0x01, 0x02, 0x03, 0x04, 5, 0xe8, 0x32, 0x9b, 0xfd, 6];
        let read = deliver(&hello).unwrap();
        assert_eq!((read.text.as_str(), read.number.as_str(), read.time.as_deref()), ("hello", "+12025501233", Some("2026-12-25T10:20:30+10:00")));
        let sent = submit("0612345678", "hello", 0).unwrap();
        assert_eq!(sent, [vec![1, 0, 10, 0x81, 0x60, 0x21, 0x43, 0x65, 0x87, 0, 0, 5, 0xe8, 0x32, 0x9b, 0xfd, 6]]);
        // Behind Greenwich, and a time that isn't one.
        assert_eq!(time(&[0x62, 0x21, 0x52, 0x01, 0x02, 0x03, 0x0a]).as_deref(), Some("2026-12-25T10:20:30-05:00"));
        assert_eq!((time(&[0x62, 0x31, 0x52, 1, 2, 3, 0]), time(&[0xff; 7])), (None, None));
    }

    #[test]
    fn a_name_and_a_picture() {
        let (letters, name) = pack(b"Banco", &[]);
        let from = [&[0, (letters as usize * 7).div_ceil(4) as u8, 0xd0][..], &name, &[0, 0, 0x62, 0x21, 0x52, 1, 2, 3, 0, 0]].concat();
        assert_eq!(deliver(&from).unwrap().number, "Banco");
        let picture = [&[0x40, 3, 0x81, 0x21, 0xf3, 0, 4, 0x62, 0x21, 0x52, 1, 2, 3, 0, 9, 6, 5, 4][..], &[0x0b, 0x84, 0x23, 0xf0, 1, 2]].concat();
        assert_eq!(deliver(&picture).unwrap().data, [1, 2]);
    }

    #[test]
    fn numbers() {
        assert_eq!(number("+351 912-345 (678)").as_deref(), Some("+351912345678"));
        assert_eq!(number("06 12 34 56 78").as_deref(), Some("0612345678"));
        for bad in ["", "12", "+", "1+23", "*31#123", "1234567890123456", "abc", "+1 a"] { assert_eq!(number(bad), None) }
        assert!(submit("123", "  ", 0).is_none() && submit("123", &"a".repeat(LONGEST + 1), 0).is_none());
    }

    #[test]
    fn junk_never_breaks_it() {
        let good = arriving("+12025550123", &"ç€".repeat(80));
        for pdu in &good {
            for cut in 0..pdu.len() { let _ = deliver(&pdu[..cut]); }
            for at in 0..pdu.len() { for value in [0, 1, 0x7f, 0x80, 0xff] { let mut p = pdu.clone(); p[at] = value; let _ = deliver(&p); } }
        }
    }
}
