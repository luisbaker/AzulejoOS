// SPDX-License-Identifier: MIT
//! Copies the Wi-Fi and Bluetooth firmware out of Android's `vendor`
//! partition, which is a logical partition inside `super`. Never writes to
//! `super`. Its metadata is not trusted; the ext4 in it is the kernel's to
//! read, mounted read-only.

mod bytes;
mod firmware;
#[cfg(target_os = "linux")]
mod linux;
mod lp;

pub use firmware::{sha256_hex, Check, Firmware, Found, FIRMWARE};
#[cfg(target_os = "linux")]
pub use linux::{collect, inspect};
pub use lp::{PartitionInfo, Region, Super};
