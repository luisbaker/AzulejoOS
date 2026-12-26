// SPDX-License-Identifier: MIT
//! Copies the Wi-Fi and Bluetooth firmware, and the modem's programs, out of
//! The phone's `vendor` and `system`, which are logical partitions inside
//! `super`. Never writes to `super`. Its metadata is not trusted; the ext4 in
//! it is the kernel's to read, mounted read-only.

#[cfg(target_os = "linux")]
mod apex;
mod bytes;
#[cfg(any(target_os = "linux", test))]
mod elf;
mod firmware;
#[cfg(target_os = "linux")]
mod linux;
mod lp;
#[cfg(target_os = "linux")]
mod modem;
#[cfg(target_os = "linux")]
mod position;
#[cfg(any(target_os = "linux", test))]
mod speakers;

pub use firmware::{sha256_hex, Check, Firmware, Found, FIRMWARE};
#[cfg(target_os = "linux")]
pub use linux::{collect, inspect};
pub use lp::{PartitionInfo, Region, Super};
#[cfg(target_os = "linux")]
pub use modem::modem;
#[cfg(target_os = "linux")]
pub use position::position;
#[cfg(target_os = "linux")]
pub use speakers::speakers;
