// SPDX-License-Identifier: MIT
//! Android boot images: reads vendor boot v3 and v4, writes init_boot v4.
//! Offsets are those of AOSP's bootimg.h; all numbers are little endian.

use crate::bytes::{index, le32, le64, pad, round_up, slice, text};
use crate::{cpio, ramdisk, Result};

pub const VENDOR_MAGIC: &[u8] = b"VNDRBOOT";
pub const BOOT_MAGIC: &[u8] = b"ANDROID!";
const VENDOR_V3_HEADER: usize = 2112;
const VENDOR_V4_HEADER: usize = 2128;
const TABLE_ENTRY: usize = 108;
pub const PAGE: usize = 4096;
const BOOT_V3_HEADER: usize = 1580;
const BOOT_V4_HEADER: usize = 1584;

/// The bootloader loads these only for Android's own recovery mode.
const TYPE_RECOVERY: u32 = 2;

pub struct VendorRamdisk<'a> {
    pub kind: u32,
    pub name: String,
    pub data: &'a [u8],
}

impl VendorRamdisk<'_> {
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            0 => "none",
            1 => "platform",
            TYPE_RECOVERY => "recovery",
            3 => "dlkm",
            _ => "unknown type",
        }
    }
}

pub struct VendorBoot<'a> {
    pub version: u32,
    pub page_size: usize,
    pub cmdline: String,
    pub name: String,
    pub dtb_size: u32,
    pub dtb_addr: u64,
    pub bootconfig_size: u32,
    pub ramdisks: Vec<VendorRamdisk<'a>>,
}

impl<'a> VendorBoot<'a> {
    pub fn parse(image: &'a [u8]) -> Result<Self> {
        const WHAT: &str = "vendor boot header";
        if !image.starts_with(VENDOR_MAGIC) {
            return Err("not a vendor boot image (no VNDRBOOT at the start)".into());
        }
        let version = le32(image, 8, WHAT)?;
        let expected = match version {
            3 => VENDOR_V3_HEADER,
            4 => VENDOR_V4_HEADER,
            _ => {
                return Err(format!(
                    "vendor boot header version {version} is not supported (only 3 and 4)"
                ))
            }
        };
        slice(image, 0, expected, WHAT)?;
        let page_size = le32(image, 12, WHAT)? as usize;
        if !page_size.is_power_of_two() || !(2048..=65536).contains(&page_size) {
            return Err(format!("vendor boot page size {page_size} makes no sense"));
        }
        let header_size = le32(image, 2096, WHAT)? as usize;
        if header_size != expected {
            return Err(format!(
                "vendor boot v{version} header size is {header_size}, not {expected}"
            ));
        }
        let ramdisk_size = le32(image, 24, WHAT)? as usize;
        let dtb_size = le32(image, 2100, WHAT)?;
        let start = round_up(header_size, page_size, WHAT)?;
        let section = slice(image, start, ramdisk_size, "vendor ramdisk section")?;

        let mut ramdisks = Vec::new();
        let mut bootconfig_size = 0;
        if version == 4 {
            let table_size = le32(image, 2112, WHAT)? as usize;
            let count = le32(image, 2116, WHAT)? as usize;
            let entry_size = le32(image, 2120, WHAT)? as usize;
            bootconfig_size = le32(image, 2124, WHAT)?;
            if count > 0 && entry_size < TABLE_ENTRY {
                return Err(format!(
                    "vendor ramdisk table entries of {entry_size} bytes are too short"
                ));
            }
            if count
                .checked_mul(entry_size)
                .is_none_or(|need| need > table_size)
            {
                return Err(format!(
                    "vendor ramdisk table: {count} entries do not fit in {table_size} bytes"
                ));
            }
            // The table follows the ramdisks and the DTB, each padded to a page
            let at = start + round_up(ramdisk_size, page_size, WHAT)?;
            let at = at.saturating_add(round_up(dtb_size as usize, page_size, WHAT)?);
            let table = slice(image, at, table_size, "vendor ramdisk table")?;
            for n in 0..count {
                let entry = slice(table, n * entry_size, TABLE_ENTRY, "vendor ramdisk table")?;
                let size = le32(entry, 0, WHAT)? as usize;
                let offset = le32(entry, 4, WHAT)? as usize;
                ramdisks.push(VendorRamdisk {
                    kind: le32(entry, 8, WHAT)?,
                    name: text(&entry[12..44]),
                    data: slice(section, offset, size, &format!("vendor ramdisk {n}"))?,
                });
            }
        }
        if ramdisks.is_empty() {
            ramdisks.push(VendorRamdisk {
                kind: 0,
                name: String::new(),
                data: section,
            });
        }
        Ok(Self {
            version,
            page_size,
            cmdline: text(&image[28..2076]),
            name: text(&image[2080..2096]),
            dtb_size,
            dtb_addr: le64(image, 2104, WHAT)?,
            bootconfig_size,
            ramdisks,
        })
    }

    /// The files a normal boot unpacks, in order.
    pub fn normal_boot_entries(&self) -> Result<Vec<cpio::Entry>> {
        let mut entries = Vec::new();
        for (n, r) in self
            .ramdisks
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind != TYPE_RECOVERY)
        {
            entries
                .extend(ramdisk::unpack(r.data).map_err(|e| format!("vendor ramdisk {n}: {e}"))?);
        }
        Ok(entries)
    }
}

/// An `ANDROID!` image, v3 or v4.
pub struct Boot<'a> {
    pub version: u32,
    pub kernel_size: u32,
    pub os_version: (u32, u32, u32),
    pub os_patch_level: (u32, u32),
    pub cmdline: String,
    pub signature_size: u32,
    pub ramdisk: &'a [u8],
}

impl<'a> Boot<'a> {
    pub fn parse(image: &'a [u8]) -> Result<Self> {
        const WHAT: &str = "boot header";
        if !image.starts_with(BOOT_MAGIC) {
            return Err("not a boot image (no ANDROID! at the start)".into());
        }
        let version = le32(image, 40, WHAT)?;
        let expected = match version {
            3 => BOOT_V3_HEADER,
            4 => BOOT_V4_HEADER,
            _ => {
                return Err(format!(
                    "boot header version {version} is not supported (only 3 and 4)"
                ))
            }
        };
        slice(image, 0, expected, WHAT)?;
        let header_size = le32(image, 20, WHAT)? as usize;
        if header_size != expected {
            return Err(format!(
                "boot v{version} header size is {header_size}, not {expected}"
            ));
        }
        let kernel_size = le32(image, 8, WHAT)?;
        let ramdisk_size = le32(image, 12, WHAT)? as usize;
        let os = le32(image, 16, WHAT)?;
        let start = PAGE.saturating_add(round_up(kernel_size as usize, PAGE, WHAT)?);
        Ok(Self {
            version,
            kernel_size,
            os_version: (os >> 25, os >> 18 & 0x7f, os >> 11 & 0x7f),
            os_patch_level: ((os >> 4 & 0x7f) + 2000, os & 0xf),
            cmdline: text(&image[44..BOOT_V3_HEADER]),
            signature_size: if version == 4 {
                le32(image, BOOT_V3_HEADER, WHAT)?
            } else {
                0
            },
            ramdisk: slice(image, start, ramdisk_size, "boot ramdisk")?,
        })
    }
}

/// A v4 image with only a ramdisk, as `mkbootimg --header_version 4
/// --ramdisk` makes it.
pub fn init_boot(ramdisk: &[u8], os: (u32, u32, u32), patch: (u32, u32)) -> Result<Vec<u8>> {
    let size = u32::try_from(ramdisk.len()).map_err(|_| "the ramdisk is too large".to_string())?;
    let os = ((os.0 << 14 | os.1 << 7 | os.2) << 11) | ((patch.0 - 2000) << 4 | patch.1);
    let mut image = BOOT_MAGIC.to_vec();
    // kernel size, ramdisk size, OS, header size, 4 reserved, version
    for field in [0, size, os, BOOT_V4_HEADER as u32, 0, 0, 0, 0, 4] {
        image.extend_from_slice(&field.to_le_bytes());
    }
    // Empty command line and no signature, then the rest of the page
    image.resize(PAGE, 0);
    image.extend_from_slice(ramdisk);
    pad(&mut image, PAGE);
    Ok(image)
}

/// Splits an image from its AVB footer, if it has one.
pub fn original_size(image: &[u8], footer: &crate::avb::Footer) -> Result<usize> {
    let size = index(footer.original_size, "AVB footer")?;
    slice(image, 0, size, "image named by the AVB footer")?;
    Ok(size)
}
