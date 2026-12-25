// SPDX-License-Identifier: MIT
//! Reads a base's device.conf. It is data: `KEY=value` or `KEY="value"`
//! lines, comments and blank lines. It is never run.

use std::collections::BTreeMap;

use crate::{avb, Result};

/// The only partitions this phone may ever have written.
const WRITABLE: [&str; 6] = [
    "boot_b",
    "init_boot_b",
    "vendor_boot_b",
    "vendor_kernel_boot_b",
    "dtbo_b",
    "userdata",
];

pub struct Conf {
    pub codename: String,
    pub compatible: String,
    pub os_version: (u32, u32, u32),
    pub os_patch_level: (u32, u32),
    /// None when the descriptor asks for no footer on init_boot.
    pub avb: Option<avb::Params>,
}

fn pairs(text: &str) -> Result<BTreeMap<&str, &str>> {
    let mut map = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let bad = |why: &str| format!("device.conf line {}: {why}", n + 1);
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| bad("not KEY=value"))?;
        let word = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
        if key.is_empty() || !key.chars().all(word) {
            return Err(bad("bad key name"));
        }
        let value = match value.strip_prefix('"') {
            Some(rest) => rest
                .strip_suffix('"')
                .ok_or_else(|| bad("the quote is not closed"))?,
            None if value.contains(char::is_whitespace) => return Err(bad("spaces need quotes")),
            None => value,
        };
        if value.contains(['"', '$', '`', '\\']) {
            return Err(bad("quotes, $, ` and \\ are not allowed in a value"));
        }
        if map.insert(key, value).is_some() {
            return Err(bad(&format!("{key} is there twice")));
        }
    }
    Ok(map)
}

/// Plain decimal digits only: `parse` alone would take "+7".
fn number(text: &str) -> Option<u64> {
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

fn os_version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = [0; 3];
    for (n, part) in text.split('.').enumerate() {
        *parts.get_mut(n)? = number(part).filter(|&v| v < 128)? as u32;
    }
    Some((parts[0], parts[1], parts[2]))
}

/// "YYYY-MM"
fn month(text: &str) -> Option<(u32, u32)> {
    let (year, month) = text
        .split_once('-')
        .filter(|(y, m)| y.len() == 4 && m.len() == 2)?;
    let year = number(year).filter(|y| (2000..2128).contains(y))?;
    let month = number(month).filter(|m| (1..=12).contains(m))?;
    Some((year as u32, month as u32))
}

fn is_date(text: &str) -> bool {
    text.len() == 10
        && text.is_char_boundary(7)
        && month(&text[..7]).is_some()
        && text[7..]
            .strip_prefix('-')
            .and_then(number)
            .is_some_and(|d| (1..=31).contains(&d))
}

fn size(text: &str) -> Option<usize> {
    let value = match text.strip_prefix("0x") {
        Some(hex) if !hex.starts_with('+') => u64::from_str_radix(hex, 16).ok()?,
        Some(_) => return None,
        None => number(text)?,
    };
    // The size of the output file, so nothing silly
    (value <= crate::MAX_INPUT).then_some(value as usize)
}

impl Conf {
    pub fn parse(text: &str) -> Result<Self> {
        let map = pairs(text)?;
        let get = |key: &str| {
            map.get(key)
                .copied()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("device.conf has no {key}"))
        };
        let codename = get("CODENAME")?.to_string();
        if !get("BOOT_IMAGES")
            .unwrap_or("")
            .split_whitespace()
            .any(|i| i == "init_boot")
        {
            return Err(format!(
                "{codename} is not supported yet: it has no init_boot partition (BOOT_IMAGES), \
                 so its recovery would have to go in another image"
            ));
        }
        let writable: Vec<_> = get("UFS_RW")?.split_whitespace().collect();
        if let Some(name) = writable.iter().find(|p| !WRITABLE.contains(p)) {
            return Err(format!(
                "refusing this device.conf: UFS_RW lists {name}, which must never be writable \
                 (only {})",
                WRITABLE.join(" ")
            ));
        }
        let bad = |key: &str, value: &str| format!("device.conf: {key}={value} is not valid");
        let version = get("OS_VERSION")?;
        let patch = get("OS_PATCH_LEVEL")?;

        let mut footer = None;
        for entry in map
            .get("AVB_FOOTERS")
            .copied()
            .unwrap_or("")
            .split_whitespace()
        {
            let (name, bytes) = entry
                .split_once(':')
                .ok_or_else(|| bad("AVB_FOOTERS", entry))?;
            if name != "init_boot" {
                continue;
            }
            if footer.is_some() {
                return Err("device.conf: AVB_FOOTERS lists init_boot twice".into());
            }
            let index = get("AVB_ROLLBACK_INDEX")?;
            let security = get("AVB_SECURITY_PATCH")?;
            if !is_date(security) {
                return Err(bad("AVB_SECURITY_PATCH", security));
            }
            footer = Some(avb::Params {
                partition: name.into(),
                partition_size: size(bytes).ok_or_else(|| bad("AVB_FOOTERS", entry))?,
                rollback_index: number(index).ok_or_else(|| bad("AVB_ROLLBACK_INDEX", index))?,
                security_patch: security.into(),
            });
        }
        Ok(Self {
            compatible: get("COMPATIBLE")?.into(),
            os_version: os_version(version).ok_or_else(|| bad("OS_VERSION", version))?,
            os_patch_level: month(patch).ok_or_else(|| bad("OS_PATCH_LEVEL", patch))?,
            avb: footer,
            codename,
        })
    }
}
