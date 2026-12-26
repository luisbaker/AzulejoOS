// SPDX-License-Identifier: MIT
//! Puts the modem's internet connection on the phone: address, route behind
//! Wi-Fi's, names. In its own thread, since proving that it works takes time.

use std::{env, fs, net::IpAddr, path::PathBuf, process::{Command, Stdio}, sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender}, thread::JoinHandle, time::{Duration, Instant}};

use crate::{clat::{self, Clat}, modem::Connection};

/// Wi-Fi's is 600: the lower one is used.
const METRIC: u32 = 700;
const LOOK: Duration = Duration::from_secs(5);
const PROVE: Duration = Duration::from_secs(30);
const PROOF: [&str; 2] = ["1.1.1.1", "8.8.8.8"];
const PROOF6: [&str; 2] = ["2606:4700:4700::1111", "2001:4860:4860::8888"];

/// Says only whether it worked: its words may have addresses in them.
fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
/// The network's gateway to IPv4, when it has one. Names are asked through
/// this line: another network's gateway is no use.
fn gateway(device: &str) -> Option<clat::Prefix> {
    let asked = Command::new("timeout").args(["5", "resolvectl", "query", "-6", "--legend=no", "-i", device, "ipv4only.arpa"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&asked.stdout).split_whitespace().find_map(|w| clat::prefix(&w.parse().ok()?))
}
fn proven(device: &str) -> bool { PROOF.iter().chain(&PROOF6).any(|to| run("ping", &["-n", "-c", "1", "-W", "3", "-I", device, to])) }
fn folder() -> PathBuf { env::var_os("AZULEJO_MODEM_NET").map_or_else(|| "/sys/class/net".into(), PathBuf::from) }
fn count(device: &str, which: &str) -> u64 {
    fs::read_to_string(folder().join(device).join("statistics").join(which)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}
fn has_address(device: &str) -> bool {
    Command::new("ip").args(["-4", "-o", "addr", "show", "dev", device]).output().is_ok_and(|o| !o.stdout.is_empty())
}
/// The same for IPv6, in the kernel's other list.
fn another_way6(routes: &str, device: &str) -> bool {
    routes.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).any(|f| f.len() > 9 && f[0].bytes().all(|b| b == b'0') && f[1] == "00" && f[9] != device && f[9] != "lo" && u32::from_str_radix(f[5], 16).is_ok_and(|m| m < METRIC))
}
/// Whether something else, Wi-Fi as a rule, leads out and goes first: a
/// cable to a computer, which goes last, is no way out.
fn another_way(routes: &str, device: &str) -> bool {
    routes.lines().skip(1).map(|l| l.split_whitespace().collect::<Vec<_>>()).any(|f| f.len() > 7 && f[0] != device && f[1] == "00000000" && f[7] == "00000000" && f[6].parse::<u32>().is_ok_and(|m| m < METRIC))
}
fn kind(address: &IpAddr) -> (&'static str, u8) { if address.is_ipv4() { ("-4", 32) } else { ("-6", 64) } }
fn route(kind: &str, device: &str, on: bool) -> bool { run("ip", &[kind, "route", if on { "replace" } else { "del" }, "default", "dev", device, "metric", &METRIC.to_string()]) }

struct Up {
    device: String,
    addresses: Vec<IpAddr>,
    /// Whether names are asked through it first.
    names: Option<bool>,
    routed: bool,
    /// Bytes sent and received when it was last looked at.
    bytes: (u64, u64),
    looked: Instant,
    /// The way to IPv4 where the network has none, and when it was tried.
    old: Option<Clat>,
    tried: Option<Instant>,
}

impl Up {
    fn new(connection: &Connection) -> Option<Up> {
        let addresses: Vec<IpAddr> = connection.address.map(IpAddr::V4).into_iter().chain(connection.address6.map(IpAddr::V6)).collect();
        let there = connection.devices.iter().enumerate().filter(|(i, d)| folder().join(d).exists() && (*i == 0 || !has_address(d)));
        let last = connection.devices.len() - 1;
        for (i, device) in there {
            let up = Up { device: device.clone(), addresses: addresses.clone(), names: None, routed: true, bytes: (0, 0), looked: Instant::now(), old: None, tried: None };
            // An earlier run may have left one.
            run("ip", &["-4", "addr", "flush", "dev", device]);
            run("ip", &["-6", "addr", "flush", "dev", device]);
            let set = |address: &IpAddr| {
                let (kind, size) = kind(address);
                let whole = format!("{address}/{size}");
                let mut asked = vec![kind, "addr", "replace", &whole, "dev", device];
                // It's the modem's own; nobody else is on the line.
                if address.is_ipv6() { asked.push("nodad") }
                run("ip", &asked) && route(kind, device, true)
            };
            if run("ip", &["link", "set", device, "up"]) && addresses.iter().all(set) && (i == last || proven(device)) {
                let servers: Vec<String> = connection.dns.iter().filter(|s| addresses.iter().any(|a| a.is_ipv4() == s.is_ipv4())).map(IpAddr::to_string).collect();
                if !servers.is_empty() { run("resolvectl", &[&["dns", device], &servers.iter().map(String::as_str).collect::<Vec<_>>()[..]].concat()); }
                // The names' servers are the network's own. One that answers
                // nothing yet stays all the same: it is the modem's line.
                return Some(up);
            }
            up.down();
        }
        None
    }

    fn route(&self, on: bool) -> bool { self.addresses.iter().map(|a| route(kind(a).0, &self.device, on)).fold(true, |all, one| all && one) }

    fn down(mut self) {
        self.old = None;
        if self.names.is_some() { run("resolvectl", &["revert", &self.device]); }
        if self.routed { self.route(false); }
        for address in &self.addresses {
            let (kind, size) = kind(address);
            run("ip", &[kind, "addr", "del", &format!("{address}/{size}"), "dev", &self.device]);
        }
        run("ip", &["link", "set", &self.device, "down"]);
    }

    /// Only with IPv6, and only when this is the way out.
    fn reach_old(&mut self, only: bool) {
        if !only { self.old = None; self.tried = None; return }
        let Some(near) = self.addresses.iter().find_map(|a| if let IpAddr::V6(a) = a { Some(*a) } else { None }) else { return };
        if self.old.is_some() || self.addresses.iter().any(IpAddr::is_ipv4) || self.tried.is_some_and(|t| t.elapsed() < PROVE) { return }
        self.tried = Some(Instant::now());
        let Some(gateway) = gateway(&self.device) else { return };
        match Clat::start(&self.device, &near, gateway, METRIC) {
            Ok(old) => {
                println!("IPv4 goes through the network's gateway");
                self.old = Some(old);
            }
            Err(e) => println!("no way to IPv4: {e}"),
        }
    }

    fn look(&mut self) {
        let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
        let other = another_way(&read("/proc/net/route"), &self.device) || another_way6(&read("/proc/net/ipv6_route"), &self.device);
        if self.names != Some(!other) {
            run("resolvectl", &["default-route", &self.device, if other { "no" } else { "yes" }]);
            self.names = Some(!other);
        }
        self.reach_old(!other);
        if self.looked.elapsed() < PROVE { return }
        self.looked = Instant::now();
        let now = (count(&self.device, "tx_bytes"), count(&self.device, "rx_bytes"));
        let silent = now.0 > self.bytes.0 && now.1 == self.bytes.1;
        self.bytes = now;
        // Something goes out and nothing comes back: it mustn't take what
        // could go another way. The only way out stays, dead or not.
        if self.routed && silent && other && !proven(&self.device) {
            println!("the mobile internet is dead, its route goes");
            self.route(false);
            self.routed = false;
        } else if !self.routed && (!other || proven(&self.device)) { self.routed = self.route(true) }
    }
}

fn work(told: Receiver<Option<Connection>>) {
    let (mut wanted, mut up, mut again): (Option<Connection>, Option<Up>, Option<Instant>) = (None, None, None);
    loop {
        let next = match (&up, again) {
            (Some(_), _) => told.recv_timeout(LOOK),
            (None, Some(at)) => told.recv_timeout(at.saturating_duration_since(Instant::now())),
            _ => told.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(new) => {
                if let Some(up) = up.take() { up.down() }
                wanted = new;
                again = wanted.is_some().then(Instant::now);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(up) = up.take() { up.down() }
                return;
            }
        }
        if let Some(up) = &mut up { up.look() }
        else if let Some(connection) = wanted.as_ref().filter(|_| again.is_some_and(|at| Instant::now() >= at)) {
            up = Up::new(connection);
            match &mut up {
                Some(up) => {
                    println!("mobile internet on {}", up.device);
                    up.look();
                }
                None => println!("the connection carries nothing"),
            }
            again = up.is_none().then(|| Instant::now() + PROVE);
        }
    }
}

pub struct Net { tell: Option<Sender<Option<Connection>>>, thread: Option<JoinHandle<()>>, said: Option<Connection> }

impl Net {
    pub fn start() -> Net {
        let (tell, told) = channel();
        Net { tell: Some(tell), thread: Some(std::thread::spawn(|| work(told))), said: None }
    }
    pub fn set(&mut self, connection: Option<&Connection>) {
        if self.said.as_ref() == connection { return }
        self.said = connection.cloned();
        if let Some(tell) = &self.tell { let _ = tell.send(self.said.clone()); }
    }
}

/// Nothing is left behind.
impl Drop for Net {
    fn drop(&mut self) {
        self.tell = None;
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_ways_out() {
        let head = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n";
        let line = |device: &str, to: &str| format!("{device}\t{to}\t0100A8C0\t0003\t0\t0\t600\t{}\t0\t0\t0\n", if to == "00000000" { to } else { "00FFFFFF" });
        assert!(another_way(&[head, &line("wlan0", "00000000")].concat(), "rmnet0"));
        assert!(!another_way(&[head, &line("rmnet0", "00000000"), &line("wlan0", "0000A8C0")].concat(), "rmnet0"));
        assert!(!another_way(&[head, &line("usb0", "00000000").replace("\t600\t", "\t2000\t")].concat(), "rmnet0"));
        assert!(!another_way("", "rmnet0"));
        let none = "0".repeat(32);
        let line = |device: &str, to: &str, size: &str| format!("{to} {size} {none} 00 {none} 00000258 00000001 00000000 00000001 {device:>8}\n");
        assert!(another_way6(&line("wlan0", &none, "00"), "rmnet0"));
        assert!(!another_way6(&line("usb0", &none, "00").replace("00000258", "000007d0"), "rmnet0"));
        assert!(!another_way6(&[line("rmnet0", &none, "00"), line("lo", &none, "00"), line("wlan0", &format!("fe80{}", "0".repeat(28)), "40")].concat(), "rmnet0"));
    }
}
