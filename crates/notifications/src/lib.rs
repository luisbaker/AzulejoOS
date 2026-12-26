// SPDX-License-Identifier: MIT
//! AzulejoOS persistent notification store and dispatcher library.

pub mod hooks;
pub mod store;

#[cfg(unix)]
pub mod daemon;
