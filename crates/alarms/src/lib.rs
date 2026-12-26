// SPDX-License-Identifier: MIT
//! Real-time clock wake alarm scheduler for AzulejoOS.
//!
//! Pure scheduling logic lives in [`schedule`], Linux RTC wakealarm
//! programming lives in [`rtc`], atomic file writes live in [`store`],
//! and Unix socket IPC lives in [`ipc`].

pub mod ipc;
pub mod local;
pub mod rtc;
pub mod schedule;
pub mod store;
