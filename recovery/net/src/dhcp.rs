// SPDX-License-Identifier: MIT
//! Gets this phone an address (DHCP), and keeps it.

use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq)]
pub struct Lease {
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub router: Option<Ipv4Addr>,
    /// Name servers, at most four.
    pub dns: Vec<Ipv4Addr>,
    pub seconds: u32,
    server: Ipv4Addr,
}

const NOWHERE: Ipv4Addr = Ipv4Addr::UNSPECIFIED;
const COOKIE: [u8; 4] = [99, 130, 83, 99];
const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const ACK: u8 = 5;
const NAK: u8 = 6;

fn host(a: &Ipv4Addr) -> bool { !a.is_unspecified() && !a.is_broadcast() && !a.is_multicast() && !a.is_loopback() && a.octets()[0] != 0 && a.octets()[0] < 240 }

/// What we ask. `have`: the address in use, when renewing it. `offer`: the
/// address wanted and the server that offered it.
fn question(kind: u8, id: [u8; 4], mac: [u8; 6], have: Ipv4Addr, offer: Option<(Ipv4Addr, Ipv4Addr)>) -> Vec<u8> {
    let mut q = vec![0; 236];
    q[..4].copy_from_slice(&[1, 1, 6, 0]);
    q[4..8].copy_from_slice(&id);
    q[10] = 0x80; // answer by broadcast: we may have no address yet
    q[12..16].copy_from_slice(&have.octets());
    q[28..34].copy_from_slice(&mac);
    q.extend(COOKIE);
    q.extend([53, 1, kind, 61, 7, 1]);
    q.extend(mac);
    q.extend([55, 4, 1, 3, 6, 51, 57, 2, 5, 0xC0]);
    if let Some((address, server)) = offer {
        q.extend([50, 4]);
        q.extend(address.octets());
        q.extend([54, 4]);
        q.extend(server.octets());
    }
    q.push(255);
    q.resize(q.len().max(300), 0);
    q
}

/// The kind of an answer to us, and what it gives (nothing in a refusal).
fn answer(a: &[u8], id: [u8; 4], mac: [u8; 6]) -> Option<(u8, Option<Lease>)> {
    if a.len() < 240 || a[..3] != [2, 1, 6] || a[4..8] != id || a[28..34] != mac || a[236..240] != COOKIE { return None }
    let ip = |b: &[u8]| Some(Ipv4Addr::from(<[u8; 4]>::try_from(b.get(..4)?).ok()?));
    let (mut kind, mut mask, mut router, mut dns, mut seconds, mut server) = (0, None, None, Vec::new(), 3600, NOWHERE);
    let mut o = &a[240..];
    loop {
        match o {
            [255, ..] | [] => break,
            [0, rest @ ..] => o = rest,
            [code, n, rest @ ..] if rest.len() >= *n as usize => {
                let (v, rest) = rest.split_at(*n as usize);
                match code {
                    53 => kind = *v.first()?,
                    1 => mask = Some(ip(v)?),
                    3 => router = ip(v).filter(host),
                    6 => dns = v.chunks_exact(4).filter_map(ip).filter(host).take(4).collect(),
                    51 => seconds = u32::from(ip(v)?),
                    54 => server = ip(v)?,
                    _ => {}
                }
                o = rest;
            }
            _ => return None,
        }
    }
    if kind == NAK { return Some((kind, None)) }
    if kind != OFFER && kind != ACK { return None }
    let address = ip(&a[16..20]).filter(host)?;
    let mask = mask.unwrap_or(Ipv4Addr::new(255, 255, 255, 0));
    let bits = u32::from(mask);
    // A mask of ones then zeros, for a network of a sensible size.
    if bits.leading_ones() + bits.trailing_zeros() != 32 || !(8..=30).contains(&bits.leading_ones()) { return None }
    let router = router.filter(|r| u32::from(*r) & bits == u32::from(address) & bits && *r != address);
    if dns.is_empty() { dns.extend(router) }
    Some((kind, Some(Lease { address, mask, router, dns, seconds: seconds.max(60), server })))
}

/// The usual Internet checksum.
fn checksum(b: &[u8]) -> u16 {
    let mut s: u32 = b.chunks(2).map(|c| u32::from(c[0]) << 8 | u32::from(*c.get(1).unwrap_or(&0))).sum();
    while s > 0xFFFF { s = (s & 0xFFFF) + (s >> 16) }
    !(s as u16)
}

/// Our question in an IP packet to everyone.
fn pack(from: Ipv4Addr, words: &[u8]) -> Vec<u8> {
    let n = words.len() as u16;
    let mut p = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 64, 17, 0, 0];
    p[2..4].copy_from_slice(&(n + 28).to_be_bytes());
    p.extend(from.octets());
    p.extend([255; 4]);
    let sum = checksum(&p);
    p[10..12].copy_from_slice(&sum.to_be_bytes());
    p.extend([0, 68, 0, 67]);
    p.extend((n + 8).to_be_bytes());
    p.extend([0, 0]); // no checksum: Wi-Fi has its own
    p.extend(words);
    p
}

/// What a DHCP server says in this IP packet, if it is one.
fn unpack(p: &[u8]) -> Option<&[u8]> {
    let head = usize::from(p.first()? & 15) * 4;
    let all = usize::from(u16::from_be_bytes([*p.get(2)?, *p.get(3)?]));
    let p = p.get(..all)?;
    if p[0] >> 4 != 4 || head < 20 || all < head + 8 || p[9] != 17 || p[6] & 0x3F != 0 || p[7] != 0 || checksum(&p[..head]) != 0 { return None }
    let u = &p[head..];
    let n = usize::from(u16::from_be_bytes([u[4], u[5]]));
    if u[..4] != [0, 67, 0, 68] || n < 8 { return None }
    u.get(8..n)
}

#[cfg(target_os = "linux")]
pub use linux::Connection;
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::{random, wrong};
    use std::{
        fs, io, mem::size_of,
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        sync::{mpsc, Arc, Mutex},
        thread::JoinHandle,
        time::{Duration, Instant},
    };

    fn check(r: libc::c_int) -> io::Result<libc::c_int> { if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) } }

    /// The interface's address, kept until this is dropped.
    pub struct Connection { lease: Arc<Mutex<Lease>>, stop: Option<mpsc::Sender<()>>, thread: Option<JoinHandle<()>> }

    impl Connection {
        /// Asks for an address on a connected interface and sets it up.
        pub fn start(interface: &str, timeout: Duration) -> io::Result<Connection> {
            let link = Link::new(interface)?;
            link.up()?;
            let first = link.obtain(Instant::now() + timeout)?;
            if let Err(e) = link.apply(&first) { let _ = link.clear(); return Err(e) }
            let (lease, (stop, stopped)) = (Arc::new(Mutex::new(first)), mpsc::channel());
            let ours = lease.clone();
            let thread = std::thread::spawn(move || {
                link.keep(&ours, &stopped);
                let _ = link.clear();
            });
            Ok(Connection { lease, stop: Some(stop), thread: Some(thread) })
        }
        pub fn lease(&self) -> Lease { self.lease.lock().unwrap_or_else(|e| e.into_inner()).clone() }
    }
    impl Drop for Connection {
        fn drop(&mut self) {
            self.stop.take(); // wakes the thread
            if let Some(t) = self.thread.take() { let _ = t.join(); }
        }
    }

    struct Link { name: [u8; 16], index: i32, mac: [u8; 6], control: OwnedFd }

    // The kernel's struct ifreq and struct rtentry.
    #[repr(C)]
    struct Request { name: [u8; 16], address: libc::sockaddr_in, rest: u64 }
    #[repr(C)]
    struct Flags { name: [u8; 16], flags: libc::c_short, rest: [u8; 22] }
    #[repr(C)]
    struct Route { pad1: libc::c_ulong, to: libc::sockaddr_in, gateway: libc::sockaddr_in, mask: libc::sockaddr_in, flags: libc::c_ushort, pad2: libc::c_short, pad3: libc::c_ulong, pad4: *mut libc::c_void, metric: libc::c_short, device: *mut libc::c_char, mtu: libc::c_ulong, window: libc::c_ulong, irtt: libc::c_ushort }

    fn address(a: Ipv4Addr) -> libc::sockaddr_in { libc::sockaddr_in { sin_family: libc::AF_INET as _, sin_port: 0, sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(a.octets()) }, sin_zero: [0; 8] } }

    fn open(family: libc::c_int, protocol: libc::c_int) -> io::Result<OwnedFd> {
        // SAFETY: a new socket that nothing else owns.
        Ok(unsafe { OwnedFd::from_raw_fd(check(libc::socket(family, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, protocol))?) })
    }

    impl Link {
        fn new(interface: &str) -> io::Result<Link> {
            if !crate::good_interface(interface) { return Err(wrong("not an interface name")) }
            let read = |f: &str| fs::read_to_string(format!("/sys/class/net/{interface}/{f}"));
            let index = read("ifindex")?.trim().parse().map_err(|_| wrong("not an interface number"))?;
            let text = read("address")?;
            let mac: Vec<u8> = text.trim().split(':').map_while(|h| u8::from_str_radix(h, 16).ok()).collect();
            let mut name = [0; 16];
            name[..interface.len()].copy_from_slice(interface.as_bytes());
            Ok(Link { name, index, mac: mac.try_into().map_err(|_| wrong("this interface has no usable address"))?, control: open(libc::AF_INET, 0)? })
        }

        /// `T` must be the structure that `call` works on.
        unsafe fn ioctl<T>(&self, call: libc::c_ulong, data: &mut T) -> io::Result<()> { check(libc::ioctl(self.control.as_raw_fd(), call as _, data as *mut T)).map(drop) }

        fn up(&self) -> io::Result<()> {
            let mut f = Flags { name: self.name, flags: 0, rest: [0; 22] };
            // SAFETY: both calls take a struct ifreq with flags.
            unsafe {
                self.ioctl(libc::SIOCGIFFLAGS as _, &mut f)?;
                f.flags |= libc::IFF_UP as libc::c_short;
                self.ioctl(libc::SIOCSIFFLAGS as _, &mut f)
            }
        }

        fn set(&self, call: libc::c_ulong, a: Ipv4Addr) -> io::Result<()> {
            // SAFETY: only used with calls that take a struct ifreq with an address.
            unsafe { self.ioctl(call, &mut Request { name: self.name, address: address(a), rest: 0 }) }
        }
        /// Takes the address away, and with it its routes.
        fn clear(&self) -> io::Result<()> { self.set(libc::SIOCSIFADDR as _, NOWHERE) }

        fn apply(&self, l: &Lease) -> io::Result<()> {
            let _ = self.clear();
            self.set(libc::SIOCSIFADDR as _, l.address)?;
            self.set(libc::SIOCSIFNETMASK as _, l.mask)?;
            let Some(router) = l.router else { return Ok(()) };
            let mut name = self.name;
            let mut r = Route {
                pad1: 0, to: address(NOWHERE), gateway: address(router), mask: address(NOWHERE), flags: libc::RTF_UP | libc::RTF_GATEWAY, pad2: 0, pad3: 0, pad4: std::ptr::null_mut(),
                metric: 0, device: name.as_mut_ptr().cast(), mtu: 0, window: 0, irtt: 0,
            };
            // SAFETY: SIOCADDRT takes a struct rtentry; the name in it outlives the call.
            match unsafe { self.ioctl(libc::SIOCADDRT as _, &mut r) } { Err(e) if e.raw_os_error() == Some(libc::EEXIST) => Ok(()), r => r }
        }

        /// Sees whole IP packets: before there is an address, others wouldn't come.
        fn listen(&self) -> io::Result<OwnedFd> {
            let s = open(libc::AF_PACKET, 0)?;
            let a = self.everyone();
            // SAFETY: `a` is a valid address and its true size.
            check(unsafe { libc::bind(s.as_raw_fd(), (&raw const a).cast(), size_of::<libc::sockaddr_ll>() as _) })?;
            Ok(s)
        }
        fn everyone(&self) -> libc::sockaddr_ll {
            libc::sockaddr_ll { sll_family: libc::AF_PACKET as _, sll_protocol: (libc::ETH_P_IP as u16).to_be(), sll_ifindex: self.index, sll_hatype: 0, sll_pkttype: 0, sll_halen: 6, sll_addr: [255, 255, 255, 255, 255, 255, 0, 0] }
        }

        /// Sends a question and waits for the first answer that `fits`.
        fn ask<T>(&self, s: &OwnedFd, from: Ipv4Addr, q: &[u8], id: [u8; 4], until: Instant, fits: impl Fn(u8, Option<Lease>) -> Option<T>) -> io::Result<Option<T>> {
            let (p, to) = (pack(from, q), self.everyone());
            // SAFETY: the packet and the address are live and have these sizes.
            if unsafe { libc::sendto(s.as_raw_fd(), p.as_ptr().cast(), p.len(), 0, (&raw const to).cast(), size_of::<libc::sockaddr_ll>() as _) } < 0 { return Err(io::Error::last_os_error()) }
            let mut b = [0u8; 2048];
            loop {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() { return Ok(None) }
                let mut w = libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                // SAFETY: one live pollfd.
                match check(unsafe { libc::poll(&mut w, 1, left.as_millis().clamp(1, 60_000) as _) }) { Ok(0) => continue, Err(e) if e.kind() != io::ErrorKind::Interrupted => return Err(e), _ => {} }
                // SAFETY: writes at most the size of `b`.
                let n = unsafe { libc::recv(s.as_raw_fd(), b.as_mut_ptr().cast(), b.len(), libc::MSG_DONTWAIT) };
                if n < 0 {
                    let e = io::Error::last_os_error();
                    if crate::is_timeout(&e) || e.kind() == io::ErrorKind::Interrupted { continue }
                    return Err(e);
                }
                if let Some(t) = unpack(&b[..n as usize]).and_then(|d| answer(d, id, self.mac)).and_then(|(k, l)| fits(k, l)) { return Ok(Some(t)) }
            }
        }

        fn obtain(&self, end: Instant) -> io::Result<Lease> {
            let s = self.listen()?;
            for n in 0.. {
                if Instant::now() >= end { break }
                let (id, wait) = (random()?, Duration::from_secs(2 + 2 * n.min(3)));
                let until = |w: Duration| (Instant::now() + w).min(end);
                let q = question(DISCOVER, id, self.mac, NOWHERE, None);
                let Some(offer) = self.ask(&s, NOWHERE, &q, id, until(wait), |k, l| l.filter(|_| k == OFFER))? else { continue };
                let q = question(REQUEST, id, self.mac, NOWHERE, Some((offer.address, offer.server)));
                for _ in 0..2 {
                    // Some(None): refused, so start over.
                    match self.ask(&s, NOWHERE, &q, id, until(wait), |k, l| (k != OFFER).then_some(l))? { Some(Some(l)) => return Ok(l), Some(None) => break, None => {} }
                }
            }
            Err(io::Error::new(io::ErrorKind::TimedOut, "The network didn't give this phone an address"))
        }

        /// One try to keep the address: the lease, None if refused.
        fn renew(&self, now: &Lease) -> io::Result<Option<Lease>> {
            let id = random()?;
            // Broadcast, so that it needs nothing from the old server's address.
            let q = question(REQUEST, id, self.mac, now.address, None);
            self.ask(&self.listen()?, now.address, &q, id, Instant::now() + Duration::from_secs(5), |k, l| (k != OFFER).then_some(l))?.ok_or_else(|| io::ErrorKind::TimedOut.into())
        }

        fn keep(&self, lease: &Mutex<Lease>, stopped: &mpsc::Receiver<()>) {
            let get = || lease.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let mut now = get();
            let mut ends = Instant::now() + Duration::from_secs(now.seconds.into());
            loop {
                // Half of what is left, again and again, until it answers.
                let left = ends.saturating_duration_since(Instant::now());
                let wait = (left / 2).max(Duration::from_secs(10));
                if stopped.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout) { return }
                let new = match self.renew(&now) {
                    Ok(Some(l)) => l,
                    Err(_) if Instant::now() < ends => continue,
                    // Refused or run out: that address isn't ours any more.
                    _ => {
                        let _ = self.clear();
                        match self.obtain(Instant::now() + Duration::from_secs(20)) { Ok(l) => { now.address = NOWHERE; l } Err(_) => { ends = Instant::now(); continue } }
                    }
                };
                let same = (new.address, new.mask, new.router) == (now.address, now.mask, now.router);
                if !same && self.apply(&new).is_err() { ends = Instant::now(); continue }
                ends = Instant::now() + Duration::from_secs(new.seconds.into());
                *lease.lock().unwrap_or_else(|e| e.into_inner()) = new.clone();
                now = new;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [u8; 4] = [1, 2, 3, 4];
    const MAC: [u8; 6] = [2, 0, 0, 0, 0, 1];

    fn reply(address: [u8; 4], options: &[u8]) -> Vec<u8> {
        let mut a = question(DISCOVER, ID, MAC, NOWHERE, None);
        a.truncate(240);
        a[0] = 2;
        a[16..20].copy_from_slice(&address);
        a.extend(options);
        a
    }
    const FULL: &[u8] = &[53, 1, 5, 0, 1, 4, 255, 255, 255, 0, 3, 4, 10, 0, 0, 1, 6, 8, 10, 0, 0, 1, 1, 1, 1, 1, 51, 4, 0, 0, 14, 16, 54, 4, 10, 0, 0, 1, 255];

    #[test]
    fn leases() {
        let (k, l) = answer(&reply([10, 0, 0, 9], FULL), ID, MAC).unwrap();
        assert_eq!((k, l), (ACK, Some(Lease { address: [10, 0, 0, 9].into(), mask: [255, 255, 255, 0].into(), router: Some([10, 0, 0, 1].into()), dns: vec![[10, 0, 0, 1].into(), [1, 1, 1, 1].into()], seconds: 3600, server: [10, 0, 0, 1].into() })));
        // A router elsewhere is no use; without name servers, the router is one.
        let l = answer(&reply([10, 0, 0, 9], &[53, 1, 2, 3, 4, 10, 0, 1, 1]), ID, MAC).unwrap().1.unwrap();
        assert_eq!((l.router, l.dns.len()), (None, 0));
        let l = answer(&reply([10, 0, 0, 9], &[53, 1, 2, 3, 4, 10, 0, 0, 1, 51, 4, 0, 0, 0, 0]), ID, MAC).unwrap().1.unwrap();
        assert_eq!((l.dns, l.seconds), (vec![[10, 0, 0, 1].into()], 60));
        assert_eq!(answer(&reply([0; 4], &[53, 1, 6, 255]), ID, MAC), Some((NAK, None)));
    }

    #[test]
    fn hostile() {
        let ok = |a: [u8; 4], o: &[u8]| answer(&reply(a, o), ID, MAC).is_some();
        for a in [[0; 4], [255; 4], [127, 0, 0, 1], [224, 0, 0, 1], [0, 1, 2, 3]] { assert!(!ok(a, FULL), "{a:?}") }
        for m in [[255, 0, 255, 0], [0; 4], [255; 4], [128, 0, 0, 0]] { assert!(!ok([10, 0, 0, 9], &[&[53, 1, 5, 1, 4][..], &m].concat()), "{m:?}") }
        for o in [&[][..], &[53], &[53, 1], &[53, 0], &[53, 1, 1], &[53, 1, 5, 1, 2, 255, 255], &[53, 1, 5, 6, 200, 1], &[53, 1, 5, 51, 1, 1]] { assert!(!ok([10, 0, 0, 9], o), "{o:?}") }
        let good = reply([10, 0, 0, 9], FULL);
        assert!(answer(&good, [9; 4], MAC).is_none() && answer(&good, ID, [9; 6]).is_none());
        let whole = pack([10, 0, 0, 1].into(), &good);
        for n in 0..whole.len() { assert!(unpack(&whole[..n]).is_none()); let _ = answer(&good[..n.min(good.len())], ID, MAC); }
        for i in 0..20_000 {
            let (mut a, mut p) = (good.clone(), whole.clone());
            for c in crate::noise(i, 6).chunks(2) { let n = a.len(); a[236 + c[0] as usize % (n - 236)] = c[1]; p[c[0] as usize % 40] = c[1] }
            let _ = (answer(&a, ID, MAC), unpack(&p));
        }
    }

    #[test]
    fn packets() {
        let q = question(REQUEST, ID, MAC, NOWHERE, Some(([10, 0, 0, 9].into(), [10, 0, 0, 1].into())));
        assert!(q.len() >= 300 && q.windows(6).any(|w| w == [50, 4, 10, 0, 0, 9]) && q.windows(6).any(|w| w == [54, 4, 10, 0, 0, 1]));
        let mut p = pack(NOWHERE, &q);
        assert_eq!((p.len(), checksum(&p[..20])), (q.len() + 28, 0));
        assert_eq!(unpack(&p), None); // a question, not an answer
        p[20..24].copy_from_slice(&[0, 67, 0, 68]);
        p.extend([0; 6]); // padding
        assert_eq!(unpack(&p), Some(&q[..]));
        // A known header and its checksum.
        assert_eq!(checksum(&[0x45, 0, 0, 0x73, 0, 0, 0x40, 0, 0x40, 0x11, 0, 0, 0xc0, 0xa8, 0, 1, 0xc0, 0xa8, 0, 0xc7]), 0xb861);
    }
}
