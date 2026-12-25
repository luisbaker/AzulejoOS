// SPDX-License-Identifier: MIT
//! AzulejoOS's own modem service, for the modem of the Pixel 7 Pro.
//! `stack` is the order of things, `sit` the messages, `apn` the networks'
//! access points; only `main` touches the phone.

pub mod apn;
pub mod sit;
pub mod stack;
