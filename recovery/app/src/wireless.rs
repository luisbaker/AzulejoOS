// SPDX-License-Identifier: MIT
//! The phone's own Wi-Fi, behind `online::Net`.
use std::{io, path::PathBuf, process::Command, time::Duration};

use azulejo_net::{clock, dhcp::Connection, release::Client, wifi::{self, Joined, Security, Wifi}};

use crate::{linux::log, online::{Image, Net, Network, Refused}};

/// What the image maker adds: drivers, start.sh and wpa_supplicant.
const FOLDER: &str = "/azulejo/wifi";

/// Dropped in this order: the address goes before the Wi-Fi.
pub struct Wireless { connection: Option<Connection>, wifi: Option<Wifi>, seen: Vec<wifi::Network>, original: PathBuf }

fn no(why: impl Into<String>) -> io::Error { io::Error::other(why.into()) }

impl Wireless {
    /// `original` is the partition with Google's firmware, only ever read.
    /// None where this recovery has no drivers.
    pub fn new(original: PathBuf) -> Option<Self> {
        std::path::Path::new(FOLDER).join("start.sh").exists().then_some(Wireless { connection: None, wifi: None, seen: vec![], original })
    }
    fn start(&self) -> io::Result<Wifi> {
        if wifi::interface().is_none() {
            let files = azulejo_vendor::collect(&self.original, "/lib/firmware".as_ref()).map_err(|e| no(format!("the phone's own Wi-Fi files can't be read: {e}")))?;
            for f in files { log(&format!("firmware {}: {} bytes, {:?}", f.name, f.size, f.check)) }
            // Always the owner's own choice, so it may try again after a start that hung.
            let o = Command::new("/bin/sh").args([&format!("{FOLDER}/start.sh"), "start", "--again"]).output()?;
            if !o.status.success() { return Err(no(format!("Wi-Fi didn't start: {}", String::from_utf8_lossy(&o.stderr).trim()))) }
        }
        Wifi::start(&format!("{FOLDER}/wpa_supplicant"), &wifi::interface().ok_or_else(|| no("This phone's Wi-Fi wasn't found"))?)
    }
}

impl Net for Wireless {
    fn networks(&mut self) -> io::Result<Vec<Network>> {
        if self.wifi.is_none() { self.wifi = Some(self.start()?) }
        let found = self.wifi.as_mut().unwrap().scan();
        if found.is_err() { self.connection = None; self.wifi = None } // starts again next time
        self.seen = found?;
        Ok(self.seen.iter().map(|n| {
            let safe = match n.security { Security::Open => "open: anyone can listen".into(), Security::Wpa3Missing => "WPA3 only".into(), Security::Unsupported => "not for the recovery".into(), s => format!("{s:?}") };
            Network { name: n.name(), note: format!("{safe}, {} of 4", n.bars()), password: n.password(), usable: n.usable() }
        }).collect())
    }
    fn join(&mut self, network: &Network, password: &str) -> Result<(), Refused> {
        let other = |e: io::Error| Refused::Other(e.to_string());
        let gone = || Refused::Other("That network isn't there any more".into());
        self.connection = None;
        let n = self.seen.iter().find(|n| n.name() == network.name).ok_or_else(gone)?;
        match self.wifi.as_mut().ok_or_else(gone)?.connect(&n.ssid, n.security, password, Duration::from_secs(40)).map_err(other)? {
            Joined::Connected => {}
            Joined::WrongPassword => return Err(Refused::WrongPassword),
            Joined::NotFound => return Err(gone()),
            Joined::Timeout => return Err(Refused::Other("The network didn't answer. The password may be wrong".into())),
        }
        let c = Connection::start(&wifi::interface().ok_or_else(gone)?, Duration::from_secs(30)).map_err(other)?;
        clock::sync(&c.lease().dns).map_err(other)?;
        self.connection = Some(c);
        Ok(())
    }
    fn image(&mut self) -> io::Result<Image> {
        let client = Client::new(self.connection.as_ref().ok_or_else(|| no("Not connected"))?.lease().dns)?;
        let release = client.latest()?;
        Ok(Image { body: Box::new(client.open(&release)?), sha256: release.sha256 })
    }
}
