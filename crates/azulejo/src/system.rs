// SPDX-License-Identifier: MIT
//! Discover services exposed by the system broker.

use serde::Deserialize;
use std::io;

/// Availability does not imply permission to use a service.
#[derive(Debug, Deserialize, Eq, PartialEq)]
pub struct Capabilities {
    pub version: u32,
    pub services: Vec<String>,
}

/// Query the broker from a worker thread. An empty list is a valid reply.
#[cfg(unix)]
pub fn capabilities() -> io::Result<Capabilities> {
    let dir =
        std::env::var_os("AZULEJO_SYSTEM_DIR").unwrap_or_else(|| "/run/azulejo-system".into());
    query(std::path::Path::new(&dir))
}

#[cfg(not(unix))]
pub fn capabilities() -> io::Result<Capabilities> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(unix)]
fn query(dir: &std::path::Path) -> io::Result<Capabilities> {
    use std::{io::Write, os::unix::net::UnixStream, time::Duration};
    let mut socket = UnixStream::connect(dir.join("socket"))?;
    let timeout = Some(Duration::from_secs(2));
    socket.set_write_timeout(timeout)?;
    socket.set_read_timeout(timeout)?;
    socket.write_all(b"{\"action\":\"capabilities\"}\n")?;
    read_reply(socket)
}

#[cfg(any(unix, test))]
fn read_reply(input: impl io::Read) -> io::Result<Capabilities> {
    use io::{BufRead, BufReader};
    #[derive(Deserialize)]
    struct Reply {
        ok: bool,
        result: Option<Capabilities>,
        error: Option<String>,
    }

    let mut line = Vec::new();
    BufReader::new(input.take(1 << 20)).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let reply: Reply =
        serde_json::from_slice(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    match (reply.ok, reply.result, reply.error) {
        (true, Some(result), None) if result.version == 1 => Ok(result),
        (true, Some(_), None) => Err(io::ErrorKind::Unsupported.into()),
        (false, None, Some(reason)) => Err(io::Error::other(reason)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_reply_and_allows_new_fields() {
        let line = b"{\"ok\":true,\"result\":{\"version\":1,\"services\":[\"audio\"],\"extra\":1}}\nignored";
        assert_eq!(read_reply(&line[..]).unwrap().services, ["audio"]);
    }

    #[test]
    fn distinguishes_errors_from_an_empty_service_list() {
        let denied = b"{\"ok\":false,\"error\":\"denied\"}\n";
        assert_eq!(read_reply(&denied[..]).unwrap_err().to_string(), "denied");
        let newer = b"{\"ok\":true,\"result\":{\"version\":2,\"services\":[]}}\n";
        assert_eq!(
            read_reply(&newer[..]).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }

    #[test]
    fn rejects_bad_frames_and_missing_fields() {
        for line in [
            "",
            "not JSON\n",
            "{\"ok\":true}\n",
            "{\"ok\":true,\"result\":{\"version\":1}}\n",
            "{\"ok\":true,\"result\":{\"version\":1,\"services\":[]}}",
        ] {
            assert_eq!(
                read_reply(line.as_bytes()).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        let huge = format!(
            "{}{{\"ok\":true,\"result\":{{\"version\":1,\"services\":[]}}}}\n",
            " ".repeat(1 << 20)
        );
        assert_eq!(
            read_reply(huge.as_bytes()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[cfg(unix)]
    #[test]
    fn discovers_a_broker_after_it_starts() {
        use std::{
            io::{BufRead, BufReader, Write},
            os::unix::net::UnixListener,
            time::Duration,
        };
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            query(dir.path()).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let listener = UnixListener::bind(dir.path().join("socket")).unwrap();
        let server = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&client).read_line(&mut request).unwrap();
            assert_eq!(request, "{\"action\":\"capabilities\"}\n");
            client
                .write_all(b"{\"ok\":true,\"result\":{\"version\":1,\"services\":[]}}\n")
                .unwrap();
        });
        assert_eq!(
            query(dir.path()).unwrap(),
            Capabilities {
                version: 1,
                services: vec![]
            }
        );
        server.join().unwrap();
    }
}
