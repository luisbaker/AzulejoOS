// SPDX-License-Identifier: MIT
//! Sets the clock from the network: certificates can't be checked without it,
//! and the phone may think it is 1970.

use std::{
    io,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{random, wrong};

const SERVERS: [&str; 3] = ["time.cloudflare.com", "time.google.com", "pool.ntp.org"];
/// From 1900, where NTP starts, to 1970.
const NTP_TO_UNIX: u64 = 2_208_988_800;
const YEARS: u64 = 20 * 365 * 86_400;

/// When this program was built, in seconds since 1970.
pub fn built() -> u64 { env!("AZULEJO_BUILT").parse().expect("build.rs wrote a number") }

/// The time, unless the clock is certainly wrong.
pub fn now() -> Option<Duration> { SystemTime::now().duration_since(UNIX_EPOCH).ok().filter(|t| believable(t.as_secs())) }
fn believable(t: u64) -> bool { (built()..=built().saturating_add(YEARS)).contains(&t) }

/// Sets the clock. If no time server answers, a clock that is already
/// believable will do.
pub fn sync(dns: &[Ipv4Addr]) -> io::Result<()> {
    let mut last = io::Error::other("no time server");
    for host in SERVERS {
        let all = match crate::dns::resolve(host, dns) { Ok(a) => a, Err(e) => { last = e; continue } };
        for a in all.into_iter().take(2) {
            match ask((a, 123).into(), Duration::from_secs(3)) { Ok(t) => return set(t), Err(e) => last = e }
        }
    }
    if now().is_some() { Ok(()) } else { Err(io::Error::new(last.kind(), format!("The clock couldn't be set: {last}"))) }
}

fn ask(server: SocketAddr, wait: Duration) -> io::Result<Duration> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.connect(server)?;
    // Random instead of our time: it tells nothing and can't be guessed.
    let (mark, mut q, mut b) = (random::<8>()?, [0; 48], [0; 512]);
    q[0] = 4 << 3 | 3;
    q[40..].copy_from_slice(&mark);
    let start = Instant::now();
    s.send(&q)?;
    for _ in 0..16 {
        let left = wait.saturating_sub(start.elapsed());
        if left.is_zero() { break }
        s.set_read_timeout(Some(left))?;
        let n = match s.recv(&mut b) { Ok(n) => n, Err(e) if crate::is_timeout(&e) => break, Err(e) => return Err(e) };
        if let Some(t) = answer(&b[..n], &mark) { return t.map(|t| t + start.elapsed() / 2).map_err(wrong) }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "the time server didn't answer"))
}

/// None if this isn't the answer to our question.
fn answer(b: &[u8], mark: &[u8; 8]) -> Option<Result<Duration, &'static str>> {
    if b.len() < 48 || b[0] & 7 != 4 || b[24..32] != mark[..] { return None }
    if b[0] >> 6 == 3 || !(1..=15).contains(&b[1]) || b[40..48] == [0; 8] { return Some(Err("the time server has no time")) }
    let part = |at: usize| u64::from(u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]));
    // The count starts again in 2036: take the first match since the build.
    let t = (part(40) + (1 << 32) - NTP_TO_UNIX) % (1 << 32);
    let t = t + (built().saturating_sub(t).div_ceil(1 << 32) << 32);
    Some(if believable(t) { Ok(Duration::new(t, (part(44) * 1_000_000_000 >> 32) as u32)) } else { Err("the time server's time can't be right") })
}

#[cfg(target_os = "linux")]
fn set(t: Duration) -> io::Result<()> {
    let t = libc::timespec { tv_sec: t.as_secs() as _, tv_nsec: t.subsec_nanos() as _ };
    // SAFETY: `t` is a valid time and outlives the call.
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &t) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
#[cfg(not(target_os = "linux"))]
fn set(_: Duration) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(unix: u64, mark: &[u8; 8]) -> [u8; 48] {
        let mut b = [0; 48];
        b[0] = 4 << 3 | 4;
        b[1] = 2;
        b[24..32].copy_from_slice(mark);
        b[40..44].copy_from_slice(&((unix + NTP_TO_UNIX) as u32).to_be_bytes());
        b[44] = 0x80;
        b
    }

    #[test]
    fn times() {
        let m = &[1, 2, 3, 4, 5, 6, 7, 8];
        for t in [built(), built() + 1000, 2_085_978_496 + 5, built() + YEARS] { // the third is after 2036
            assert_eq!(answer(&reply(t, m), m), Some(Ok(Duration::new(t, 500_000_000))), "{t}");
        }
        for t in [0, built() - 1, built() - 86_400 * 365, built() + YEARS + 1] { assert!(answer(&reply(t, m), m).unwrap().is_err(), "{t}") }
        let with = |at: usize, x: u8| { let mut b = reply(built(), m); b[at] = x; b };
        assert!(answer(&with(1, 0), m).unwrap().is_err()); // "go away"
        assert!(answer(&with(0, 0xE4), m).unwrap().is_err()); // not set itself
        assert!(answer(&with(0, 4 << 3 | 3), m).is_none());
        assert!(answer(&with(24, 9), m).is_none()); // doesn't know what we sent
        for n in 0..48 { assert!(answer(&reply(built(), m)[..n], m).is_none()) }
    }

    #[test]
    fn over_the_network() {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = s.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let mut b = [0; 100];
            let (n, who) = s.recv_from(&mut b).unwrap();
            assert_eq!((n, b[0]), (48, 0x23));
            s.send_to(&reply(built() + 9, &[0; 8]), who).unwrap(); // a forgery first
            s.send_to(&reply(built() + 50, b[40..48].try_into().unwrap()), who).unwrap();
        });
        assert_eq!(ask(at, Duration::from_secs(5)).unwrap().as_secs(), built() + 50);
        t.join().unwrap();
        assert!(now().is_some());
    }
}
