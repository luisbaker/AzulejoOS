// SPDX-License-Identifier: MIT
//! The messages that the phone and its modem exchange: a request and its
//! answer have a 12-byte header, what the modem says by itself has 8 bytes.
//! One read or write is one message.

use std::fmt;

use super::{isim, profile};

pub const CALLS: u16 = 0x0000;
pub const TEXT_STORED: u16 = 0x0102;
pub const TEXT_CENTRE: u16 = 0x0108;
pub const TEXT_IN: u16 = 0x010c;
pub const TEXT_REPORT: u16 = 0x010d;
pub const SIM_STATUS: u16 = 0x0200;
pub const SIM_PIN: u16 = 0x0201;
pub const SIM_FILE: u16 = 0x0208;
pub const SIM_CHANGED: u16 = 0x0210;
pub const IMSI: u16 = 0x0400;
pub const DATA_START: u16 = 0x0600;
pub const DATA_END: u16 = 0x0601;
pub const DATA_LIST: u16 = 0x0602;
pub const ATTACH_APN: u16 = 0x0603;
pub const DATA_CHANGED: u16 = 0x0604;
pub const DATA_PROFILE: u16 = 0x0613;
pub const DATA_ALLOWED: u16 = 0x0625;
pub const VOICE_STATE: u16 = 0x0700;
pub const PACKET_STATE: u16 = 0x0701;
pub const OPERATOR: u16 = 0x0702;
pub const NETWORK_CHANGED: u16 = 0x070e;
pub const PACKET_SERVICE: u16 = 0x0710;
pub const PREF_NET_TYPE: u16 = 0x070a;
pub const DATA_STACK: u16 = 0x0740;
/// The carriers in use, including 5G added to 4G.
pub const CARRIERS: u16 = 0x0742;
pub const NR_MODE: u16 = 0x0748;
pub const REFUSED: u16 = 0x074a;
pub const SA_MODE: u16 = 0x0754;
pub const POWER: u16 = 0x0800;
pub const POWER_STATE: u16 = 0x0801;
pub const POWER_CHANGED: u16 = 0x0802;
pub const SIGNAL: u16 = 0x0906;
pub const STACKS: u16 = 0x093f;
pub const CLOCK: u16 = 0x0949;
pub const IMS_DIAL: u16 = 0x0d00;
pub const IMS_RING: u16 = 0x0d01;
pub const IMS_ANSWER: u16 = 0x0d02;
pub const IMS_HANG_UP: u16 = 0x0d03;
pub const IMS_CALL: u16 = 0x0d04;
pub const IMS_STATE: u16 = 0x0d05;
pub const IMS_MENU: u16 = 0x0d07;
pub const IMS_JOIN: u16 = 0x0d08;
pub const IMS_TONE: u16 = 0x0d0a;
pub const IMS_TEXT: u16 = 0x0d1b;
pub const IMS_TEXT_STORED: u16 = 0x0d1d;
pub const IMS_TEXT_IN: u16 = 0x0d1e;
pub const IMS_TEXT_REPORT: u16 = 0x0d20;
pub const IMS_LEAVE: u16 = 0x0d38;
pub const IMS_START: u16 = 0x0d39;
pub const PROFILE: u16 = 0x4600;
pub const PROFILE_DONE: u16 = 0x4601;

/// The only requests that ever leave this service. None of them changes the
/// phone's identity, its calibration, a lock or a SIM; a SIM's PIN goes only
/// when the owner types it, and of its files only one may be read (`isim`).
const ALLOWED: [u16; 36] = [
    CALLS, TEXT_STORED, TEXT_CENTRE, SIM_STATUS, SIM_PIN, SIM_FILE, IMSI, DATA_START, DATA_END, DATA_LIST, ATTACH_APN,
    DATA_PROFILE, DATA_ALLOWED, VOICE_STATE, PACKET_STATE, OPERATOR, PREF_NET_TYPE, PACKET_SERVICE, DATA_STACK,
    NR_MODE, SA_MODE, POWER, POWER_STATE, STACKS, CLOCK, IMS_DIAL, IMS_ANSWER, IMS_HANG_UP, IMS_MENU, IMS_JOIN,
    IMS_TONE, IMS_TEXT, IMS_TEXT_STORED, IMS_LEAVE, IMS_START, PROFILE,
];

/// Its content may identify the owner, so `Debug` leaves it out.
#[derive(Clone, PartialEq)]
pub enum Message {
    Answer { id: u16, token: u32, error: u8, data: Vec<u8> },
    Event { id: u16, data: Vec<u8> },
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Message::Answer { id, error, data, .. } => write!(f, "answer {id:04x}, error {error}, {} bytes", data.len()),
            Message::Event { id, data } => write!(f, "event {id:04x}, {} bytes", data.len()),
        }
    }
}

/// `None` for a request that this service doesn't send.
pub fn request(id: u16, token: u32, data: &[u8]) -> Option<Vec<u8>> {
    let length = u16::try_from(12 + data.len()).ok().filter(|_| ALLOWED.contains(&id))?;
    if id == SIM_FILE && !isim::may_read(data) { return None }
    if id == PROFILE && !profile::may_send(data) { return None }
    let mut out = vec![0, 0];
    out.extend(id.to_le_bytes());
    out.extend(length.to_le_bytes());
    out.extend(token.to_le_bytes());
    out.extend([0, 0]);
    out.extend(data);
    Some(out)
}

pub fn message(raw: &[u8]) -> Option<Message> {
    let id = u16_at(raw, 2)?;
    if u16_at(raw, 4)? as usize != raw.len() { return None }
    match raw[0] {
        1 if raw.len() >= 12 => Some(Message::Answer { id, token: u32_at(raw, 6)?, error: raw[10], data: raw[12..].into() }),
        2 if raw.len() >= 8 => Some(Message::Event { id, data: raw[8..].into() }),
        _ => None,
    }
}

pub fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}
pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        let raw = request(POWER, 0x01020304, &[2, 0, 0, 0, 0, 0]).unwrap();
        assert_eq!(raw, [0, 0, 0, 8, 18, 0, 4, 3, 2, 1, 0, 0, 2, 0, 0, 0, 0, 0]);
        assert_eq!(message(&[1, 0, 0, 2, 13, 0, 7, 0, 0, 0, 6, 0, 9]), Some(Message::Answer { id: 0x0200, token: 7, error: 6, data: vec![9] }));
        assert_eq!(message(&[2, 0, 0x0e, 7, 9, 0, 0, 0, 5]), Some(Message::Event { id: 0x070e, data: vec![5] }));
        for bad in [&[][..], &[1, 0, 0, 2], &[2, 0, 0x0e, 7, 10, 0, 0, 0, 5], &[1, 0, 0, 2, 8, 0, 0, 0], &[0, 0, 0, 2, 8, 0, 0, 0]] {
            assert_eq!(message(bad), None);
        }
    }

    #[test]
    fn only_harmless_requests() {
        // Identity, calibration, locks, factory settings, a SIM's power.
        for id in [0x0401, 0x0947, 0x0948, 0x0907, 0x0205, 0x0206, 0x020a, 0x024c, 0x0760, 0x0e00, 0x1300] {
            assert_eq!(request(id, 1, &[]), None, "{id:04x}");
        }
        assert_eq!(request(SIM_FILE, 1, &[0xb0; 560]), None, "any other file of a SIM");
        assert_eq!(request(PROFILE, 1, &[0; 520]), None, "anything but one of the phone's profiles");
        assert_eq!(request(DATA_START, 1, &[0; 70000]), None);
    }

    #[test]
    fn a_log_never_has_the_content() {
        let m = Message::Answer { id: IMSI, token: 1, error: 0, data: b"\x0f001010000000017".to_vec() };
        assert_eq!(format!("{m:?}"), "answer 0400, error 0, 16 bytes");
    }
}
