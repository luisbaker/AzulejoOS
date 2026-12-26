// SPDX-License-Identifier: MIT
//! AzulejoOS's own modem service. `service` is what the rest of the system
//! sees and knows no modem; `modem` is what each kind of modem has to do,
//! and `shannon` does it for the one of the Pixel 7 Pro. Only `main` and
//! `net` touch the phone.

pub mod apn;
pub mod clat;
pub mod modem;
#[cfg(unix)]
pub mod net;
pub mod service;
pub mod shannon;
pub mod sms;
pub mod store;
