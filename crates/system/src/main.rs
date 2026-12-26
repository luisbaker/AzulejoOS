// SPDX-License-Identifier: MIT
//! Stands between installed apps and the rest of the phone. Each running app
//! has a socket of its own, so who asks is known by where it asks.

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod request;

#[cfg(target_os = "linux")]
mod broker;
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> { linux::run() }

#[cfg(not(target_os = "linux"))]
fn main() -> std::io::Result<()> { Err(std::io::Error::other("The broker needs Linux")) }
