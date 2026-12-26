// SPDX-License-Identifier: MIT
//! Hardware-agnostic, multi-device audio policy and IPC daemon for AzulejoOS.

#[cfg(target_os = "linux")]
pub mod linux;
pub mod policy;
pub mod profile;
pub mod service;
pub mod tones;
