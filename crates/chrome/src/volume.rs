// SPDX-License-Identifier: MIT
//! What a volume key has just changed, from azulejo-audiod, for as long as an
//! app is in front: on Start and the lock the start screen shows it itself.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub percent: u8,
}

/// Hears the service's lines.
#[derive(Default)]
pub struct Volumes {
    /// How many keys there were; none before the first news.
    keys: Option<u64>,
}

impl Volumes {
    /// The volume to show, if this line comes from a key pressed now.
    pub fn heard(&mut self, line: &str) -> Option<Volume> {
        let v: Value = serde_json::from_str(line).ok()?;
        let keys = v["keys"].as_u64()?;
        let before = self.keys.replace(keys);
        if before.is_none_or(|b| b == keys) { return None }
        let of = if v["call_active"] == true { "call" } else if v["ringing"] == true { "ring" } else { "media" };
        Some(Volume { percent: v["volumes"][of].as_u64()?.min(100) as u8 })
    }
    /// The service is gone; when it's back it counts from the start.
    pub fn lost(&mut self) { self.keys = None }
}

#[cfg(unix)]
pub use socket::Listener;

#[cfg(unix)]
mod socket {
    use super::{Volume, Volumes};
    use std::{
        io::{Read, Write},
        os::{fd::{AsRawFd, RawFd}, unix::net::UnixStream},
        path::PathBuf,
    };

    /// Never waits: it reads what is there.
    #[derive(Default)]
    pub struct Listener {
        stream: Option<UnixStream>,
        rest: Vec<u8>,
        volumes: Volumes,
    }

    impl Listener {
        pub fn fd(&self) -> Option<RawFd> { self.stream.as_ref().map(AsRawFd::as_raw_fd) }

        /// Now and then, as the service may start later.
        pub fn connect(&mut self) {
            if self.stream.is_some() { return }
            let dir = std::env::var_os("AZULEJO_AUDIO_DIR").map_or_else(|| PathBuf::from("/run/azulejo-audio"), PathBuf::from);
            let Ok(mut s) = UnixStream::connect(dir.join("socket")) else { return };
            if s.write_all(b"{\"action\":\"subscribe\"}\n").is_ok() && s.set_nonblocking(true).is_ok() { self.stream = Some(s) }
        }

        pub fn read(&mut self) -> Option<Volume> {
            let stream = self.stream.as_mut()?;
            let mut part = [0; 4096];
            let gone = loop {
                match stream.read(&mut part) {
                    Ok(0) => break true,
                    Ok(n) => self.rest.extend_from_slice(&part[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => break e.kind() != std::io::ErrorKind::WouldBlock,
                }
                if self.rest.len() > 1 << 20 { break true }
            };
            let mut last = None;
            while let Some(end) = self.rest.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.rest.drain(..=end).collect();
                last = self.volumes.heard(&String::from_utf8_lossy(&line)).or(last);
            }
            if gone { (self.stream, self.rest) = (None, Vec::new()); self.volumes.lost() }
            last
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_key_shows_it() {
        let mut v = Volumes::default();
        let line = |keys: u32, media: u32, ringing: bool| format!(r#"{{"keys":{keys},"ringing":{ringing},"volumes":{{"media":{media},"ring":20}}}}"#);
        assert_eq!(v.heard(r#"{"ok":true,"result":{"subscribed":true}}"#), None);
        assert_eq!(v.heard(&line(4, 50, false)), None, "how it is at first");
        assert_eq!(v.heard(&line(4, 70, false)), None, "a slider in Settings");
        assert_eq!(v.heard(&line(5, 75, false)), Some(Volume { percent: 75 }));
        assert_eq!(v.heard(&line(6, 75, true)), Some(Volume { percent: 20 }), "the one the key changes");
        v.lost();
        assert_eq!(v.heard(&line(0, 75, false)), None);
    }
}
