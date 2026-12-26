// SPDX-License-Identifier: MIT
//! Hardware-agnostic sensors and haptics service for AzulejoOS.
//!
//! Pure decision logic lives in [`policy`], per-device calibration overrides
//! live in [`config`], Linux IIO/input/LED discovery lives in [`hardware`],
//! and Unix socket IPC lives in [`ipc`].

pub mod config;
pub mod hardware;
pub mod ipc;
pub mod policy;
pub mod store;
