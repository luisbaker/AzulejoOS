// SPDX-License-Identifier: MIT
//! IPv4 on networks that only have IPv6 (464XLAT, RFC 6877). Such a network
//! has a gateway to IPv4: this turns the phone's IPv4 packets into IPv6 ones
//! for the gateway, and its answers back (RFC 7915).
#![allow(unsafe_code)]

use std::net::{Ipv4Addr, Ipv6Addr};

/// The phone's own address on its side, the one set aside for this.
pub const OWN: Ipv4Addr = Ipv4Addr::new(192, 0, 0, 4);
/// What an IPv6 header is longer than IPv4's, and a header of fragments.
pub const LONGER: u32 = 28;
const ICMP: u8 = 1;
const TCP: u8 = 6;
const UDP: u8 = 17;
const ESP: u8 = 50;
const ICMP6: u8 = 58;

/// The first 96 bits of the gateway's addresses.
pub type Prefix = [u8; 12];

/// From an address of `ipv4only.arpa` (RFC 7050): its IPv4 ones are known.
pub fn prefix(address: &Ipv6Addr) -> Option<Prefix> {
    let a = address.octets();
    matches!(a[12..], [192, 0, 0, 170 | 171]).then(|| a[..12].try_into().ok()).flatten()
}

fn sum(data: &[u8]) -> u32 {
    let pairs = data.chunks(2).map(|p| u32::from(p[0]) << 8 | u32::from(*p.get(1).unwrap_or(&0)));
    fold(pairs.fold(0, |all: u64, p| all + u64::from(p)))
}
fn fold(mut n: u64) -> u32 {
    while n >> 16 != 0 { n = (n & 0xffff) + (n >> 16) }
    n as u32
}
fn finish(n: u32) -> [u8; 2] { (!(fold(n.into()) as u16)).to_be_bytes() }
/// The part of a checksum that comes from the header around it.
fn around(addresses: &[u8], length: usize, protocol: u8) -> u32 { sum(addresses) + sum(&(length as u32).to_be_bytes()) + u32::from(protocol) }

/// Where TCP and UDP keep theirs.
fn place(protocol: u8) -> Option<usize> { match protocol { TCP => Some(16), UDP => Some(6), _ => None } }

/// Puts the checksum of `body` right for its new addresses: from the old one,
/// so that a packet broken on its way stays so, or `whole`, all anew.
fn right(body: &mut [u8], protocol: u8, old: &[u8], new: &[u8], whole: bool) -> bool {
    let Some(at) = place(protocol) else { return protocol == ESP };
    if body.len() < at + 2 { return false }
    let had = u16::from_be_bytes([body[at], body[at + 1]]);
    let sum = if whole || (protocol == UDP && had == 0) {
        body[at..at + 2].fill(0);
        finish(around(new, body.len(), protocol) + sum(body))
    } else { finish(u32::from(!had) + (0xffff - sum(old)) + sum(new)) };
    // 0 would mean that there is none.
    body[at..at + 2].copy_from_slice(if protocol == UDP && sum == [0, 0] { &[0xff, 0xff] } else { &sum });
    true
}

/// An IPv4 packet of the phone as IPv6; `false` when it can't be one.
pub fn to6(packet: &[u8], own: &Ipv6Addr, gateway: &Prefix, out: &mut Vec<u8>) -> bool {
    out.clear();
    if packet.len() < 20 || packet[0] >> 4 != 4 { return false }
    let (head, all) = (usize::from(packet[0] & 15) * 4, usize::from(u16::from_be_bytes([packet[2], packet[3]])));
    // Pieces of a packet aren't carried.
    if head < 20 || all < head || all > packet.len() || u16::from_be_bytes([packet[6], packet[7]]) & 0x3fff != 0 { return false }
    let (body, protocol) = (&packet[head..all], packet[9]);
    let next = if protocol == ICMP { ICMP6 } else { protocol };
    out.extend([0x60 | packet[1] >> 4, packet[1] << 4, 0, 0]);
    out.extend((body.len() as u16).to_be_bytes());
    out.extend([next, packet[8]]);
    out.extend(own.octets());
    out.extend(gateway);
    out.extend(&packet[16..20]);
    out.extend(body);
    let (addresses, body) = out[8..].split_at_mut(32);
    if protocol != ICMP { return right(body, protocol, &packet[12..20], addresses, false) }
    if body.len() < 8 { return false }
    body[0] = match body[0] { 8 => 128, 0 => 129, _ => return false };
    body[2..4].fill(0);
    let sum = finish(around(addresses, body.len(), ICMP6) + sum(body));
    body[2..4].copy_from_slice(&sum);
    true
}

fn head4(out: &mut Vec<u8>, length: usize, traffic: u8, hops: u8, protocol: u8, from: &[u8], to: &[u8]) {
    let at = out.len();
    out.extend([0x45, traffic]);
    out.extend((length as u16).to_be_bytes());
    out.extend([0, 0, 0x40, 0, hops, protocol, 0, 0]);
    out.extend(from);
    out.extend(to);
    let sum = finish(sum(&out[at..]));
    out[at + 10..at + 12].copy_from_slice(&sum);
}

/// An IPv6 packet of the gateway as IPv4. `whole` when the kernel says that
/// its checksum isn't finished.
pub fn to4(packet: &[u8], own: &Ipv6Addr, gateway: &Prefix, whole: bool, out: &mut Vec<u8>) -> bool {
    out.clear();
    if packet.len() < 40 || packet[0] >> 4 != 6 || packet[24..40] != own.octets() { return false }
    let length = usize::from(u16::from_be_bytes([packet[4], packet[5]]));
    let Some(body) = packet.get(40..40 + length) else { return false };
    let (traffic, next, hops) = (packet[0] << 4 | packet[1] >> 4, packet[6], packet[7]);
    if next == ICMP6 && matches!(body.first(), Some(1 | 2)) { return trouble(body, own, gateway, out) }
    if packet[8..20] != *gateway || length + 20 > 0xffff { return false }
    let protocol = if next == ICMP6 { ICMP } else { next };
    head4(out, length + 20, traffic, hops, protocol, &packet[20..24], &OWN.octets());
    out.extend(body);
    let (head, body) = out.split_at_mut(20);
    if protocol != ICMP { return right(body, protocol, &packet[8..40], &head[12..20], whole) }
    if body.len() < 8 { return false }
    body[0] = match body[0] { 128 => 8, 129 => 0, _ => return false };
    body[2..4].fill(0);
    let sum = finish(sum(body));
    body[2..4].copy_from_slice(&sum);
    true
}

/// A packet that was too big or didn't get there; the packet itself follows.
/// The one who says so may have no IPv4 address: it's said in the name of
/// whom the packet was for.
fn trouble(body: &[u8], own: &Ipv6Addr, gateway: &Prefix, out: &mut Vec<u8>) -> bool {
    let Some(lost) = body.get(8..56).filter(|l| l[8..24] == own.octets() && l[24..36] == *gateway) else { return false };
    let protocol = match lost[6] { ICMP6 => ICMP, p @ (TCP | UDP | ESP) => p, _ => return false };
    let to = &lost[36..40];
    head4(out, 56, 0, 64, ICMP, to, &OWN.octets());
    let (code, size) = if body[0] == 2 { (4, u32::from_be_bytes([body[4], body[5], body[6], body[7]]).saturating_sub(LONGER).min(0xffff) as u16) } else { (if body[1] == 4 { 3 } else { 1 }, 0) };
    out.extend([3, code, 0, 0, 0, 0]);
    out.extend(size.to_be_bytes());
    head4(out, usize::from(u16::from_be_bytes([lost[4], lost[5]])).min(0xffff - 20) + 20, 0, lost[7], protocol, &OWN.octets(), to);
    out.extend(&lost[40..48]);
    let sum = finish(sum(&out[20..]));
    out[22..24].copy_from_slice(&sum);
    true
}

#[cfg(target_os = "linux")]
pub use device::Clat;

#[cfg(target_os = "linux")]
mod device {
    use std::{
        ffi::CString, fs::{File, OpenOptions}, io::{self, Read, Write}, mem, net::Ipv6Addr,
        os::fd::{AsRawFd, FromRawFd, OwnedFd}, os::unix::fs::OpenOptionsExt, process::{Command, Stdio}, ptr, thread::JoinHandle,
    };

    use super::{to4, to6, Prefix, LONGER, OWN};

    pub const NAME: &str = "clat4";
    const TUNSETIFF: libc::c_ulong = 0x4004_54ca;
    const TUN: libc::c_short = 1;
    const NO_HEAD: libc::c_short = 0x1000;
    /// Packets that the kernel has joined come as one.
    const LARGEST: usize = 65_600;
    /// At most this many of one side before the other's turn.
    const TURN: usize = 64;

    fn done(result: libc::c_int) -> io::Result<libc::c_int> { if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) } }

    /// The way to IPv4; it ends with this.
    pub struct Clat { stop: Option<File>, thread: Option<JoinHandle<()>> }

    impl Drop for Clat {
        fn drop(&mut self) {
            // The other end of the pipe sees that it's closed.
            self.stop = None;
            if let Some(thread) = self.thread.take() { let _ = thread.join(); }
        }
    }

    fn tun() -> io::Result<File> {
        let tun = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open("/dev/net/tun")?;
        // SAFETY: zero is a valid value of this plain structure.
        let mut asked: libc::ifreq = unsafe { mem::zeroed() };
        for (to, from) in asked.ifr_name.iter_mut().zip(NAME.bytes()) { *to = from as libc::c_char }
        asked.ifr_ifru.ifru_flags = TUN | NO_HEAD;
        // SAFETY: the kernel reads and writes one ifreq, which outlives the call.
        done(unsafe { libc::ioctl(tun.as_raw_fd(), TUNSETIFF as _, &mut asked) })?;
        Ok(tun)
    }

    /// Sees the packets that come for `own`, and only those.
    fn line(device: &str, own: &Ipv6Addr) -> io::Result<OwnedFd> {
        let kind = (libc::ETH_P_IPV6 as u16).to_be();
        let name = CString::new(device)?;
        // SAFETY: no pointer but a string that ends with NUL; the new descriptor is owned at once.
        let (index, socket) = unsafe {
            let index = libc::if_nametoindex(name.as_ptr());
            // Bound to a kind only below, once the filter is there.
            (index, OwnedFd::from_raw_fd(done(libc::socket(libc::AF_PACKET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK, 0))?))
        };
        if index == 0 { return Err(io::Error::last_os_error()) }
        // Four times: load a word of the address; go to the end unless it's ours.
        let step = |code: u32, jf: u8, k: u32| libc::sock_filter { code: code as u16, jt: 0, jf, k };
        let words = own.octets();
        let mut filter = vec![];
        for (n, word) in words.chunks(4).enumerate() {
            filter.push(step(0x20, 0, 24 + 4 * n as u32));
            filter.push(step(0x15, 7 - 2 * n as u8, u32::from_be_bytes([word[0], word[1], word[2], word[3]])));
        }
        filter.push(step(0x06, 0, u32::MAX));
        filter.push(step(0x06, 0, 0));
        let program = libc::sock_fprog { len: filter.len() as _, filter: filter.as_mut_ptr() };
        let on: libc::c_int = 1;
        // SAFETY: zero is a valid value; each option is read whole during its call.
        unsafe {
            let fd = socket.as_raw_fd();
            done(libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_ATTACH_FILTER, (&raw const program).cast(), mem::size_of_val(&program) as _))?;
            done(libc::setsockopt(fd, libc::SOL_PACKET, libc::PACKET_AUXDATA, (&raw const on).cast(), mem::size_of_val(&on) as _))?;
            let mut to: libc::sockaddr_ll = mem::zeroed();
            (to.sll_family, to.sll_protocol, to.sll_ifindex) = (libc::AF_PACKET as _, kind, index as _);
            done(libc::bind(fd, (&raw const to).cast(), mem::size_of_val(&to) as _))?;
        }
        Ok(socket)
    }

    /// One packet, and whether its checksum is still to be finished.
    fn receive(socket: &OwnedFd, into: &mut [u8]) -> Option<(usize, bool)> {
        let mut space = [0u64; 16];
        let mut part = libc::iovec { iov_base: into.as_mut_ptr().cast(), iov_len: into.len() };
        // SAFETY: the message points to buffers that outlive the call, and
        // the control messages are read with the macros made for them.
        unsafe {
            let mut message: libc::msghdr = mem::zeroed();
            (message.msg_iov, message.msg_iovlen) = (&mut part, 1);
            (message.msg_control, message.msg_controllen) = (space.as_mut_ptr().cast(), mem::size_of_val(&space) as _);
            let got = libc::recvmsg(socket.as_raw_fd(), &mut message, 0);
            if got < 0 { return None }
            let mut open = false;
            let mut about = libc::CMSG_FIRSTHDR(&message);
            while !about.is_null() {
                if (*about).cmsg_level == libc::SOL_PACKET && (*about).cmsg_type == libc::PACKET_AUXDATA {
                    let data: libc::tpacket_auxdata = ptr::read_unaligned(libc::CMSG_DATA(about).cast());
                    open = data.tp_status & libc::TP_STATUS_CSUMNOTREADY != 0;
                }
                about = libc::CMSG_NXTHDR(&message, about);
            }
            Some((got as usize, open))
        }
    }

    fn send(socket: &OwnedFd, index: libc::c_int, packet: &[u8]) {
        // SAFETY: zero is a valid value; address and packet outlive the call.
        unsafe {
            let mut to: libc::sockaddr_ll = mem::zeroed();
            (to.sll_family, to.sll_protocol, to.sll_ifindex) = (libc::AF_PACKET as _, (libc::ETH_P_IPV6 as u16).to_be(), index);
            // One that can't go now is lost, as on any line.
            libc::sendto(socket.as_raw_fd(), packet.as_ptr().cast(), packet.len(), 0, (&raw const to).cast(), mem::size_of_val(&to) as _);
        }
    }

    fn carry(mut tun: File, line: OwnedFd, index: libc::c_int, stop: File, own: Ipv6Addr, gateway: Prefix) {
        let (mut packet, mut out) = (vec![0; LARGEST], Vec::with_capacity(LARGEST));
        loop {
            let mut ready = [tun.as_raw_fd(), line.as_raw_fd(), stop.as_raw_fd()].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
            // SAFETY: three descriptors that are open as long as this runs.
            if unsafe { libc::poll(ready.as_mut_ptr(), 3, -1) } < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { continue }
                return;
            }
            if ready[2].revents != 0 || (ready[0].revents | ready[1].revents) & (libc::POLLNVAL | libc::POLLHUP) != 0 { return }
            if ready[0].revents != 0 {
                for _ in 0..TURN {
                    let Ok(n) = tun.read(&mut packet) else { break };
                    if to6(&packet[..n], &own, &gateway, &mut out) { send(&line, index, &out) }
                }
            }
            if ready[1].revents != 0 {
                for _ in 0..TURN {
                    let Some((n, open)) = receive(&line, &mut packet) else { break };
                    if to4(&packet[..n], &own, &gateway, open, &mut out) { let _ = tun.write(&out); }
                }
            }
        }
    }

    impl Clat {
        /// `near` is the phone's address on the line: this takes another one
        /// of the same network, all of which is the phone's.
        pub fn start(device: &str, near: &Ipv6Addr, gateway: Prefix, metric: u32) -> io::Result<Clat> {
            let mut own = near.octets();
            File::open("/dev/urandom")?.read_exact(&mut own[8..])?;
            let own = Ipv6Addr::from(own);
            let (tun, line) = (tun()?, line(device, &own)?);
            let size: u32 = std::fs::read_to_string(format!("/sys/class/net/{device}/mtu"))?.trim().parse().map_err(io::Error::other)?;
            let ip = |words: &str| {
                let good = Command::new("ip").args(words.split(' ')).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?.success();
                if good { Ok(()) } else { Err(io::Error::other("the way to IPv4 could not be set up")) }
            };
            ip(&format!("addr replace {OWN}/32 dev {NAME}"))?;
            ip(&format!("link set {NAME} mtu {} up", size.saturating_sub(LONGER).max(1280 - LONGER)))?;
            ip(&format!("-4 route replace default dev {NAME} metric {metric}"))?;
            let name = CString::new(device)?;
            // SAFETY: a string that ends with NUL; the pipe's ends are owned at once.
            let (index, stop, stopped) = unsafe {
                let mut ends = [0; 2];
                done(libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC))?;
                (libc::if_nametoindex(name.as_ptr()) as libc::c_int, File::from_raw_fd(ends[1]), File::from_raw_fd(ends[0]))
            };
            let thread = std::thread::spawn(move || carry(tun, line, index, stopped, own, gateway));
            Ok(Clat { stop: Some(stop), thread: Some(thread) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GATEWAY: Prefix = [0, 0x64, 0xff, 0x9b, 0, 0, 0, 0, 0, 0, 0, 0];
    fn own() -> Ipv6Addr { "2001:db8::1234".parse().unwrap() }

    /// A packet whose checksums are right.
    fn four(protocol: u8, body: &[u8]) -> Vec<u8> {
        let mut p = vec![];
        head4(&mut p, body.len() + 20, 0, 64, protocol, &OWN.octets(), &[198, 51, 100, 7]);
        p.extend(body);
        let (head, body) = p.split_at_mut(20);
        match protocol {
            ICMP => { let s = finish(sum(body)); body[2..4].copy_from_slice(&s) }
            _ => assert!(right(body, protocol, &[], &head[12..20], true)),
        }
        p
    }
    fn good6(p: &[u8]) -> bool { fold(u64::from(around(&p[8..40], p.len() - 40, p[6]) + sum(&p[40..]))) == 0xffff }
    fn good4(p: &[u8]) -> bool {
        let body = if p[9] == ICMP { sum(&p[20..]) } else { around(&p[12..20], p.len() - 20, p[9]) + sum(&p[20..]) };
        sum(&p[..20]) == 0xffff && fold(body.into()) == 0xffff
    }
    /// The same packet as the other end would send it back.
    fn back(p: &[u8]) -> Vec<u8> {
        let mut b = p.to_vec();
        b[8..24].copy_from_slice(&p[24..40]);
        b[24..40].copy_from_slice(&p[8..24]);
        b
    }

    #[test]
    fn there_and_back() {
        let (mut six, mut again) = (vec![], vec![]);
        for (protocol, body) in [(TCP, &[7; 33][..]), (UDP, &[9; 12]), (ICMP, &[8, 0, 0, 0, 1, 2, 3, 4, 5])] {
            let packet = four(protocol, body);
            assert!(good4(&packet));
            assert!(to6(&packet, &own(), &GATEWAY, &mut six), "{protocol}");
            assert!(good6(&six), "{protocol}");
            assert_eq!(six[24..40], "64:ff9b::198.51.100.7".parse::<Ipv6Addr>().unwrap().octets());
            assert!(to4(&back(&six), &own(), &GATEWAY, false, &mut again));
            assert!(good4(&again), "{protocol}");
            assert_eq!((&again[12..16], &again[16..20]), (&[198, 51, 100, 7][..], &OWN.octets()[..]));
        }
    }

    #[test]
    fn checksums() {
        let mut out = vec![];
        // UDP may have none in IPv4, and must have one in IPv6.
        let mut none = four(UDP, &[9; 12]);
        none[26..28].fill(0);
        assert!(to6(&none, &own(), &GATEWAY, &mut out) && good6(&out));
        // A broken packet isn't made whole.
        let mut broken = four(TCP, &[7; 40]);
        broken[45] ^= 1;
        assert!(to6(&broken, &own(), &GATEWAY, &mut out) && !good6(&out));
        // Unless the kernel says that it isn't finished yet.
        assert!(to4(&back(&out), &own(), &GATEWAY, true, &mut broken) && good4(&broken));
    }

    #[test]
    fn what_stays_out() {
        let mut out = vec![];
        let packet = four(TCP, &[7; 40]);
        let mut piece = packet.clone();
        piece[6] = 0x20;
        for bad in [&piece[..], &packet[..19], &packet[..50], &[]] { assert!(!to6(bad, &own(), &GATEWAY, &mut out)) }
        assert!(to6(&packet, &own(), &GATEWAY, &mut out));
        let answer = back(&out);
        assert!(!to4(&answer[..50], &own(), &GATEWAY, false, &mut out));
        assert!(!to4(&answer, &"2001:db8::1".parse().unwrap(), &GATEWAY, false, &mut out), "for someone else");
        let mut other = answer.clone();
        other[8] = 0x20;
        assert!(!to4(&other, &own(), &GATEWAY, false, &mut out), "not from the gateway");
    }

    #[test]
    fn a_packet_that_is_too_big() {
        let (mut six, mut out) = (vec![], vec![]);
        assert!(to6(&four(TCP, &[7; 40]), &own(), &GATEWAY, &mut six));
        let mut said = vec![0x60, 0, 0, 0, 0, 0, ICMP6, 60];
        said.extend("2001:db8:9::1".parse::<Ipv6Addr>().unwrap().octets());
        said.extend(own().octets());
        said.extend([2, 0, 0, 0, 0, 0, 5, 0]);
        said.extend(&six);
        let length = (said.len() - 40) as u16;
        said[4..6].copy_from_slice(&length.to_be_bytes());
        assert!(to4(&said, &own(), &GATEWAY, false, &mut out) && good4(&out));
        assert_eq!((&out[20..22], u16::from_be_bytes([out[26], out[27]])), (&[3, 4][..], 1280 - 28));
        assert_eq!((&out[40..44], &out[44..48], &out[48..56]), (&OWN.octets()[..], &[198, 51, 100, 7][..], &[7; 8][..]));
    }

    #[test]
    fn the_gateway_of_the_network() {
        assert_eq!(prefix(&"64:ff9b::192.0.0.170".parse().unwrap()), Some(GATEWAY));
        assert_eq!(prefix(&"64:ff9b::192.0.0.1".parse().unwrap()), None);
    }
}
