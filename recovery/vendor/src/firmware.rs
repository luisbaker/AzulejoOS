// SPDX-License-Identifier: MIT
//! The Wi-Fi and Bluetooth firmware of the Pixel 7 Pro (BCM4389) and that of
//! its sound and sensor chip, with the names that the kernel asks for.

use std::fmt::Write;

use sha2::{Digest, Sha256};

pub struct Firmware {
    /// Path in the vendor partition.
    pub source: &'static str,
    /// Path under /lib/firmware.
    pub name: &'static str,
    /// Wi-Fi doesn't start without a required one.
    pub required: bool,
    /// SHA-256 of the file in the factory builds that were checked.
    pub known: &'static [&'static str],
}

pub const FIRMWARE: [Firmware; 5] = [
    Firmware {
        source: "firmware/fw_bcmdhd.bin",
        name: "brcm/brcmfmac4389c1-pcie.google,gs201-cheetah.bin",
        required: true,
        known: &["8a52ffe1d71d29f3729247a31be912ff9e9b9959effa36fe94f2e3f5cccf916b"],
    },
    Firmware {
        source: "firmware/bcmdhd.cal",
        name: "brcm/brcmfmac4389c1-pcie.google,gs201-cheetah.txt",
        required: true,
        known: &["a08c7df9e2ebc1522029825bd94e340d6cbed8ecdf002c02e1f6f808f60746a2"],
    },
    Firmware {
        source: "firmware/bcmdhd_clm.blob",
        name: "brcm/brcmfmac4389c1-pcie.google,gs201-cheetah.clm_blob",
        required: true,
        known: &["adb2b2a28469c25fa196cffe0be4fb0ce29c250ec85b2ef3d4e9fa2db99771f8"],
    },
    Firmware {
        source: "firmware/brcm/BCM.hcd",
        name: "brcm/BCM.google,gs201-cheetah.hcd",
        required: false,
        known: &[],
    },
    Firmware { source: "firmware/aoc.bin", name: "aoc.bin", required: false, known: &[] },
];

/// How a file compares with the known builds. Never a reason to refuse it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Known,
    Different,
    /// `known` is empty: nothing to compare with.
    NoReference,
}

impl Check {
    pub fn of(sha256: &str, known: &[&str]) -> Check {
        match known {
            [] => Check::NoReference,
            k if k.contains(&sha256) => Check::Known,
            _ => Check::Different,
        }
    }
}

/// A file that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub source: &'static str,
    pub name: &'static str,
    pub size: usize,
    pub sha256: String,
    pub check: Check,
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_with_known_builds() {
        assert_eq!(Check::of("aa", &[]), Check::NoReference);
        assert_eq!(Check::of("aa", &["bb", "aa"]), Check::Known);
        assert_eq!(Check::of("aa", &["bb"]), Check::Different);
        for f in &FIRMWARE {
            assert!(f.known.iter().all(|k| k.len() == 64 && *k == k.to_lowercase()), "{}", f.source);
        }
        assert!(sha256_hex(b"").starts_with("e3b0c44298fc1c14"));
    }
}
