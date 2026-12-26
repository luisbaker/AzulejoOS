// SPDX-License-Identifier: MIT
//! Persistent top status bar and bottom navigation bar for AzulejoOS.
//!
//! Draws directly into ARGB8888 shared-memory buffers and anchors both bars
//! with `zwlr_layer_shell_v1` exclusive zones, but only those that the window
//! in front doesn't draw by itself. Shows the volume keys over apps as well.

pub mod draw;
pub mod front;
pub mod status;
pub mod volume;

#[cfg(target_os = "linux")]
pub mod wayland;
