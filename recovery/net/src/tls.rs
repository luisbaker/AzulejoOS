// SPDX-License-Identifier: MIT
//! Encrypted connections. Certificates are always checked, against the roots
//! built in here; there is no way to turn that off.

use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

use rustls::{pki_types::{ServerName, UnixTime}, time_provider::TimeProvider, ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::wrong;

pub(crate) trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// How HTTP reaches a server; tests put their own here.
pub(crate) trait Dial: Send + Sync {
    fn dial(&self, host: &str, port: u16) -> io::Result<Box<dyn Stream>>;
}

const CONNECT: Duration = Duration::from_secs(10);
/// The longest silence before a connection counts as lost.
const SILENCE: Duration = Duration::from_secs(30);

/// With a clock that is certainly wrong, no certificate is valid.
#[derive(Debug)]
struct Clock(fn() -> Option<Duration>);
impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> { (self.0)().map(UnixTime::since_unix_epoch) }
}

/// Marked as old only for lacking post-quantum keys; the one that has them
/// is much bigger and harder to build for the phone.
#[allow(deprecated)]
fn provider() -> rustls::crypto::CryptoProvider { rustls::crypto::ring::default_provider() }

pub(crate) struct Tls { dns: Vec<Ipv4Addr>, config: Arc<ClientConfig> }

impl Tls {
    pub fn new(dns: Vec<Ipv4Addr>) -> io::Result<Self> { Self::with(dns, RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() }, crate::clock::now) }

    fn with(dns: Vec<Ipv4Addr>, roots: RootCertStore, clock: fn() -> Option<Duration>) -> io::Result<Self> {
        let mut config = ClientConfig::builder_with_details(Arc::new(provider()), Arc::new(Clock(clock)))
            .with_safe_default_protocol_versions().map_err(io::Error::other)?.with_root_certificates(roots).with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Tls { dns, config: Arc::new(config) })
    }

    fn secure(&self, host: &str, mut tcp: TcpStream) -> io::Result<Box<dyn Stream>> {
        tcp.set_read_timeout(Some(SILENCE))?;
        tcp.set_write_timeout(Some(SILENCE))?;
        let name = ServerName::try_from(host.to_string()).map_err(|_| wrong("not a host name"))?;
        let mut tls = ClientConnection::new(self.config.clone(), name).map_err(io::Error::other)?;
        let start = Instant::now();
        while tls.is_handshaking() {
            if start.elapsed() > SILENCE { return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{host} is too slow"))) }
            tls.complete_io(&mut tcp).map_err(|e| io::Error::new(e.kind(), format!("No safe connection to {host}: {e}")))?;
        }
        Ok(Box::new(StreamOwned::new(tls, tcp)))
    }
}

impl Dial for Tls {
    fn dial(&self, host: &str, port: u16) -> io::Result<Box<dyn Stream>> {
        let mut last = wrong(format!("{host} has no address"));
        for a in crate::dns::resolve(host, &self.dns)?.into_iter().take(4) {
            match TcpStream::connect_timeout(&SocketAddr::from((a, port)), CONNECT).and_then(|t| self.secure(host, t)) { Ok(s) => return Ok(s), Err(e) => last = e }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{pki_types::PrivateKeyDer, ServerConfig, ServerConnection};

    /// A server with a certificate for "good.test"; what a client that trusts
    /// `ours` (or only the built-in roots) gets from it.
    fn try_it(host: &str, ours: bool, clock: fn() -> Option<Duration>) -> io::Result<String> {
        let made = rcgen::generate_simple_self_signed(vec!["good.test".into()]).unwrap();
        let cert = made.cert.der().clone();
        let config = ServerConfig::builder_with_provider(Arc::new(provider())).with_safe_default_protocol_versions().unwrap()
            .with_no_client_auth().with_single_cert(vec![cert.clone()], PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into())).unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut s = StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), l.accept().unwrap().0);
            let _ = s.write_all(b"hello");
            s.conn.send_close_notify();
            let _ = s.flush();
        });
        let mut tls = Tls::new(vec![])?;
        if ours {
            let mut roots = RootCertStore::empty();
            roots.add(cert).unwrap();
            tls = Tls::with(vec![], roots, clock)?;
        }
        let mut out = String::new();
        tls.secure(host, TcpStream::connect(at)?)?.read_to_string(&mut out)?;
        Ok(out)
    }

    #[test]
    fn certificates_are_checked() {
        assert_eq!(try_it("good.test", true, crate::clock::now).unwrap(), "hello");
        let no = |r: io::Result<String>| r.unwrap_err().to_string();
        assert!(no(try_it("good.test", false, crate::clock::now)).contains("UnknownIssuer"));
        assert!(no(try_it("bad.test", true, crate::clock::now)).contains("not valid for name"));
        assert!(no(try_it("good.test", true, || None)).contains("time"));
        assert!(no(try_it("good.test", true, || Some(Duration::from_secs(1000)))).contains("not valid"));
    }
}
