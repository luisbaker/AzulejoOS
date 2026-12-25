// SPDX-License-Identifier: MIT
//! `info`: what is inside an image, as text.

use std::fmt::Write;

use crate::bootimg::{original_size, Boot, VendorBoot, BOOT_MAGIC, VENDOR_MAGIC};
use crate::{avb, cpio, ramdisk, Result};

pub fn describe(image: &[u8]) -> Result<String> {
    let mut out = String::new();
    let footer = avb::Footer::parse(image)?;
    let content = match &footer {
        Some(f) => &image[..original_size(image, f)?],
        None => image,
    };
    if content.starts_with(VENDOR_MAGIC) {
        vendor(&mut out, content)?;
    } else if content.starts_with(BOOT_MAGIC) {
        boot(&mut out, content)?;
    } else {
        return Err("neither a boot image nor a vendor boot image".into());
    }
    match &footer {
        None => out.push_str("AVB footer: none\n"),
        Some(f) => describe_footer(&mut out, image, f)?,
    }
    Ok(out)
}

// Writing to a String cannot fail, so the results of writeln! are dropped.

fn boot(out: &mut String, image: &[u8]) -> Result<()> {
    let b = Boot::parse(image)?;
    let _ = writeln!(out, "boot image, header v{}", b.version);
    let _ = writeln!(out, "kernel: {} bytes", b.kernel_size);
    let (major, minor, patch) = b.os_version;
    let _ = writeln!(out, "OS version: {major}.{minor}.{patch}");
    let _ = writeln!(
        out,
        "OS patch level: {}-{:02}",
        b.os_patch_level.0, b.os_patch_level.1
    );
    let _ = writeln!(out, "command line: \"{}\"", b.cmdline);
    let _ = writeln!(out, "boot signature: {} bytes", b.signature_size);
    let _ = writeln!(out, "ramdisk: {} bytes", b.ramdisk.len());
    list(out, &ramdisk::unpack(b.ramdisk)?);
    Ok(())
}

fn vendor(out: &mut String, image: &[u8]) -> Result<()> {
    let v = VendorBoot::parse(image)?;
    let _ = writeln!(
        out,
        "vendor boot image, header v{}, pages of {}",
        v.version, v.page_size
    );
    let _ = writeln!(out, "name: \"{}\"", v.name);
    let _ = writeln!(out, "command line: \"{}\"", v.cmdline);
    let _ = writeln!(out, "DTB: {} bytes, address {:#x}", v.dtb_size, v.dtb_addr);
    let _ = writeln!(out, "bootconfig: {} bytes", v.bootconfig_size);
    for (n, r) in v.ramdisks.iter().enumerate() {
        let _ = writeln!(
            out,
            "ramdisk {n}: {}, name \"{}\", {} bytes",
            r.kind_name(),
            r.name,
            r.data.len()
        );
        list(
            out,
            &ramdisk::unpack(r.data).map_err(|e| format!("ramdisk {n}: {e}"))?,
        );
    }
    Ok(())
}

fn list(out: &mut String, entries: &[cpio::Entry]) {
    for e in entries {
        let _ = writeln!(
            out,
            "  {:06o} {:>9} {}",
            e.mode,
            e.data.len(),
            e.name.escape_debug()
        );
    }
}

fn describe_footer(out: &mut String, image: &[u8], footer: &avb::Footer) -> Result<()> {
    let meta = avb::VbMeta::parse(image, footer)?;
    let _ = writeln!(
        out,
        "AVB footer: image {} bytes, metadata {} bytes at {}, partition {} bytes",
        footer.original_size,
        footer.vbmeta_size,
        footer.vbmeta_offset,
        image.len()
    );
    let good = |ok| if ok { "good" } else { "BAD" };
    let _ = writeln!(
        out,
        "  algorithm {}, signature {}",
        meta.algorithm,
        good(meta.signature_ok)
    );
    let _ = writeln!(
        out,
        "  rollback index {}, flags {}, \"{}\"",
        meta.rollback_index, meta.flags, meta.release
    );
    for d in &meta.descriptors {
        let _ = match d.hash_ok {
            Some(ok) => writeln!(out, "  {}: {}", d.text, good(ok)),
            None => writeln!(out, "  {}", d.text),
        };
    }
    Ok(())
}
