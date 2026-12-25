// SPDX-License-Identifier: MIT
//! Gets the recovery online and downloads the system, with no other computer.
//!
//! In order: `wifi::Wifi` joins a network, `dhcp::Connection` gets an
//! address, [`clock::sync`] sets the clock, [`release::Client`] finds the
//! newest system and streams it.

pub mod clock;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // only its parsers, for the tests
pub mod dhcp;
pub mod dns;
mod http;
pub mod release;
mod tls;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod wifi;

use std::io;

fn wrong(why: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, why.into()) }

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut b = [0; N];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).map_err(|_| io::Error::other("no random numbers"))?;
    Ok(b)
}

fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }

/// Linux's own rule, and nothing that could leave its folder.
#[cfg(target_os = "linux")]
fn good_interface(n: &str) -> bool { (1..16).contains(&n.len()) && !n.starts_with('-') && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') }

/// A time limit running out, whatever the system calls it.
fn is_timeout(e: &io::Error) -> bool { matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) }

/// Made-up bytes for the tests of parsers: the same ones every time.
#[cfg(test)]
fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x as u8 }).collect()
}
