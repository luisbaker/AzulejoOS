// SPDX-License-Identifier: MIT
//! Hardware-agnostic backend trait for Bluetooth adapter and device operations.

use crate::state::BluetoothState;

/// Operations supported by a Bluetooth backend implementation.
pub trait BluetoothBackend: Send {
    fn refresh(&mut self) -> Result<BluetoothState, String>;
    fn set_power(&mut self, enabled: bool) -> Result<BluetoothState, String>;
    fn set_scan(&mut self, enabled: bool) -> Result<BluetoothState, String>;
    fn pair(&mut self, address: &str) -> Result<BluetoothState, String>;
    fn connect(&mut self, address: &str) -> Result<BluetoothState, String>;
    fn disconnect(&mut self, address: &str) -> Result<BluetoothState, String>;
    fn forget(&mut self, address: &str) -> Result<BluetoothState, String>;
}
