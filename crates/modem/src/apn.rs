// SPDX-License-Identifier: MIT
//! Which access point a SIM's own network wants.

const LIST: &str = include_str!("../apn/apn.tsv");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Apn {
    pub name: &'static str,
    /// 1 IPv4, 2 IPv6, 3 both.
    pub ip: u8,
    pub ip_abroad: u8,
    /// 0 none, 1 PAP, 2 CHAP, 3 either.
    pub auth: u8,
    pub user: &'static str,
    pub password: &'static str,
}

/// What the modem registers with, and what the internet and the network's
/// own calls go through.
#[derive(Clone, Debug, PartialEq)]
pub struct Access {
    pub attach: Apn,
    /// Never empty, the likeliest first: a SIM only for data often has one of its own.
    pub internet: Vec<Apn>,
    pub ims: Option<Apn>,
}

fn ip(text: &str) -> u8 { match text { "6" => 2, "46" => 3, _ => 1 } }

/// Whether the list's pattern, "2081012x", is this subscriber's.
fn matches(pattern: &str, imsi: &str) -> bool {
    pattern.len() <= imsi.len() && pattern.bytes().zip(imsi.bytes()).all(|(p, i)| p.eq_ignore_ascii_case(&b'x') || p == i)
}

fn of(network: &str, imsi: &str) -> Option<Access> {
    let mut found: Vec<(bool, Vec<&str>, Apn)> = LIST.lines().filter(|l| !l.starts_with('#')).filter_map(|line| {
        let f: Vec<&'static str> = line.split('\t').collect();
        let [of, uses, home, abroad, auth, user, password, who, name] = f[..] else { return None };
        if of != network || !matches(who, imsi) { return None }
        let auth = if user.is_empty() { 0 } else { auth.parse().unwrap_or(3) };
        Some((who.is_empty(), uses.split(',').collect(), Apn { name, ip: ip(home), ip_abroad: ip(abroad), auth, user, password }))
    }).collect();
    // An entry for some subscribers goes before the one for everybody.
    found.sort_by_key(|(everybody, ..)| *everybody);
    let first = |use_: &str| found.iter().find(|(_, uses, _)| uses.contains(&use_)).map(|(.., apn)| *apn);
    let internet: Vec<Apn> = found.iter().filter(|(_, uses, _)| uses.contains(&"default")).map(|(.., apn)| *apn).collect();
    Some(Access { attach: first("ia").or(internet.first().copied())?, ims: first("ims"), internet: Some(internet).filter(|i| !i.is_empty())? })
}

/// By the start of the subscriber's number, whose network has 5 or 6 digits.
/// The number itself is never kept.
pub fn find(imsi: &str) -> Option<Access> {
    if imsi.len() < 6 || !imsi.bytes().all(|b| b.is_ascii_digit()) { return None }
    of(&imsi[..6], imsi).or_else(|| of(&imsi[..5], imsi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_list_can_be_read() {
        for line in LIST.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            assert_eq!(f.len(), 9, "{line}");
            assert!(matches!(f[0].len(), 5 | 6) && f[0].bytes().all(|b| b.is_ascii_digit()), "{line}");
            assert!(f[8].is_ascii() && f[8].len() < 100 && f[5].len() < 50 && f[6].len() < 50, "{line}");
        }
    }

    #[test]
    fn networks() {
        assert_eq!(find("208010000000001").unwrap().internet[0].name.split('.').next(), Some("orange"));
        assert_eq!(find("901370000000001").unwrap().internet[0].name, "mobiledata");
        assert_eq!(find("268010000000001").unwrap().internet[0].user, "vodafone");
        let sfr = find("208100000000001").unwrap();
        assert_eq!((sfr.ims.unwrap().name, sfr.internet[0].ip), ("ims", 3));
        let bouygues = find("208200000000001").unwrap().internet;
        assert_eq!(bouygues.iter().map(|a| (a.name, a.ip)).collect::<Vec<_>>(), [("mmsbouygtel.com", 2), ("ebouygtel.com", 2)], "phones', then data SIMs'");
        assert_eq!(find("901370000000001").unwrap().ims, None);
        assert_eq!(find("999990000000017"), None);
        assert_eq!((find(""), find("20801"), find("2080100000x")), (None, None, None));
    }

    #[test]
    fn some_subscribers_only() {
        assert!(matches("20801x5", "208017500000000") && matches("", "20801"));
        assert!(!matches("20801x5", "208017600000000") && !matches("208015", "20801"));
    }
}
