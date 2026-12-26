// SPDX-License-Identifier: MIT
use super::reply;
use rustix::{net::sockopt::socket_peercred, process::geteuid};
use std::{
    env, fs,
    io::{self, BufReader, Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(3);

// Even a client that sends a byte at a time has one deadline.
struct RequestReader<'a>(&'a UnixStream, Instant);

impl Read for RequestReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left))?;
        self.0.read(buf)
    }
}

fn handle(mut stream: UnixStream) -> io::Result<()> {
    let peer = socket_peercred(&stream)?;
    let input = RequestReader(&stream, Instant::now() + TIMEOUT);
    let response = reply(BufReader::new(input), peer.uid == geteuid())?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(format!("{response}\n").as_bytes())
}

pub fn run() -> io::Result<()> {
    let dir = env::var_os("AZULEJO_SYSTEM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/run/azulejo-system"));
    let meta = fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.uid() != geteuid().as_raw() || meta.mode() & 0o022 != 0 {
        return Err(io::Error::other(
            "Expected an owned, protected runtime directory",
        ));
    }
    let path = dir.join("socket");
    // Never unlink an existing listener or an unrelated file.
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    for stream in listener.incoming() {
        // A disconnected or slow client must not stop the next request.
        let _ = handle(stream?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_identifies_peer_and_server_closes_after_one_reply() {
        let (mut client, server) = UnixStream::pair().unwrap();
        client.set_read_timeout(Some(TIMEOUT)).unwrap();
        client.set_write_timeout(Some(TIMEOUT)).unwrap();
        client
            .write_all(b"{\"action\":\"capabilities\"}\n")
            .unwrap();
        handle(server).unwrap();
        let mut line = String::new();
        client.read_to_string(&mut line).unwrap();
        assert!(line.ends_with('\n'));
        assert_eq!(line.lines().count(), 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&line).unwrap()["ok"],
            true
        );
    }

    #[test]
    fn expired_deadline_stops_reading() {
        let (s, _peer) = UnixStream::pair().unwrap();
        let mut reader = RequestReader(&s, Instant::now());
        assert_eq!(
            reader.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
}
