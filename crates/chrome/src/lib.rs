// SPDX-License-Identifier: MIT
//! Persistent top status bar and bottom navigation bar for AzulejoOS.
//!
//! Draws directly into ARGB8888 shared-memory buffers and anchors both bars
//! with `zwlr_layer_shell_v1` exclusive zones so every maximized application
//! stays framed between the status bar and navigation bar.

pub mod draw;
pub mod status;

#[cfg(target_os = "linux")]
pub mod wayland;
