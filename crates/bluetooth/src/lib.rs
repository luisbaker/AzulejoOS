// SPDX-License-Identifier: MIT
//! AzulejoOS multi-device Bluetooth daemon library.

pub mod backend;
pub mod state;

#[cfg(unix)]
pub mod daemon;

#[cfg(target_os = "linux")]
pub mod linux;
