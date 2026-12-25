// SPDX-License-Identifier: MIT
//! Puts the modem's internet connection on the phone: address, route behind
//! Wi-Fi's, names. In its own thread, since proving that it works takes time.

use std::{env, fs, net::Ipv4Addr, path::PathBuf, process::{Command, Stdio}, sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender}, thread::JoinHandle, time::{Duration, Instant}};

use crate::modem::Connection;

/// Wi-Fi's is 600: the lower one is used.
const METRIC: &str = "700";
const LOOK: Duration = Duration::from_secs(5);
const PROVE: Duration = Duration::from_secs(30);
const PROOF: [&str; 2] = ["1.1.1.1", "8.8.8.8"];

/// Says only whether it worked: its words may have addresses in them.
fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}
fn proven(device: &str) -> bool { PROOF.iter().any(|to| run("ping", &["-n", "-c", "1", "-W", "3", "-I", device, to])) }
fn folder() -> PathBuf { env::var_os("AZULEJO_MODEM_NET").map_or_else(|| "/sys/class/net".into(), PathBuf::from) }
fn count(device: &str, which: &str) -> u64 {
    fs::read_to_string(folder().join(device).join("statistics").join(which)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}
fn has_address(device: &str) -> bool {
    Command::new("ip").args(["-4", "-o", "addr", "show", "dev", device]).output().is_ok_and(|o| !o.stdout.is_empty())
}
/// Whether something else, Wi-Fi as a rule, leads out.
fn another_way(routes: &str, device: &str) -> bool {
    routes.lines().skip(1).map(|l| l.split_whitespace().collect::<Vec<_>>()).any(|f| f.len() > 7 && f[0] != device && f[1] == "00000000" && f[7] == "00000000")
}
fn route(device: &str, on: bool) -> bool { run("ip", &["-4", "route", if on { "replace" } else { "del" }, "default", "dev", device, "metric", METRIC]) }

struct Up {
    device: String,
    address: Ipv4Addr,
    /// Whether names are asked through it first.
    names: Option<bool>,
    routed: bool,
    /// Bytes sent and received when it was last looked at.
    bytes: (u64, u64),
    looked: Instant,
}

impl Up {
    fn new(connection: &Connection) -> Option<Up> {
        let address = format!("{}/32", connection.address);
        let there = connection.devices.iter().enumerate().filter(|(i, d)| folder().join(d).exists() && (*i == 0 || !has_address(d)));
        for (_, device) in there {
            let up = Up { device: device.clone(), address: connection.address, names: None, routed: true, bytes: (0, 0), looked: Instant::now() };
            // An earlier run may have left one.
            run("ip", &["-4", "addr", "flush", "dev", device]);
            if run("ip", &["link", "set", device, "up"]) && run("ip", &["-4", "addr", "replace", &address, "dev", device]) && route(device, true) && proven(device) {
                let servers: Vec<String> = connection.dns.iter().map(Ipv4Addr::to_string).collect();
                if !servers.is_empty() { run("resolvectl", &[&["dns", device], &servers.iter().map(String::as_str).collect::<Vec<_>>()[..]].concat()); }
                return Some(up);
            }
            up.down();
        }
        None
    }

    fn down(self) {
        if self.names.is_some() { run("resolvectl", &["revert", &self.device]); }
        if self.routed { route(&self.device, false); }
        run("ip", &["-4", "addr", "del", &format!("{}/32", self.address), "dev", &self.device]);
        run("ip", &["link", "set", &self.device, "down"]);
    }

    fn look(&mut self) {
        let other = another_way(&fs::read_to_string("/proc/net/route").unwrap_or_default(), &self.device);
        if self.names != Some(!other) {
            run("resolvectl", &["default-route", &self.device, if other { "no" } else { "yes" }]);
            self.names = Some(!other);
        }
        if self.looked.elapsed() < PROVE { return }
        self.looked = Instant::now();
        let now = (count(&self.device, "tx_bytes"), count(&self.device, "rx_bytes"));
        let silent = now.0 > self.bytes.0 && now.1 == self.bytes.1;
        self.bytes = now;
        // Something goes out and nothing comes back: it mustn't take what
        // could go another way. The only way out stays, dead or not.
        if self.routed && silent && other && !proven(&self.device) {
            println!("the mobile internet is dead, its route goes");
            route(&self.device, false);
            self.routed = false;
        } else if !self.routed && (!other || proven(&self.device)) { self.routed = route(&self.device, true) }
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
        assert!(!another_way("", "rmnet0"));
    }
}
