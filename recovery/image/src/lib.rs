// SPDX-License-Identifier: MIT
//! Makes a recovery `init_boot` image from a base's vendor boot image.
//!
//! The bootloader puts the generic ramdisk (`init_boot`) after the vendor
//! ones, and the kernel unpacks them in order, so a file here replaces an
//! earlier one of the same name. The image holds the base's `/init` with a
//! hook, the recovery program, and what is added beside it.

pub mod add;
pub mod avb;
pub mod bootimg;
pub mod bytes;
pub mod conf;
pub mod cpio;
pub mod hook;
pub mod info;
pub mod lz4;
pub mod program;
pub mod ramdisk;

/// Errors are messages for the person at the terminal.
pub type Result<T> = std::result::Result<T, String>;

/// Where the recovery program sits in the ramdisk.
pub const RECOVERY_PATH: &str = "azulejo/recovery";

/// Largest file any step reads (partition images are at most 64 MiB).
pub const MAX_INPUT: u64 = 256 << 20;

pub struct Made {
    pub image: Vec<u8>,
    /// Bytes of header and ramdisk, before padding and footer.
    pub content: usize,
    /// Bytes still free in the partition; None when its size is unknown.
    pub free: Option<usize>,
}

/// The whole of `make`, without touching any file. `added` is what
/// `add::entries` made. `key` is called only when the phone needs a footer.
pub fn make(
    vendor: &[u8],
    program: &[u8],
    added: Vec<cpio::Entry>,
    conf: &conf::Conf,
    key: impl FnOnce() -> Result<avb::Key>,
) -> Result<Made> {
    program::check(program)?;
    let entries = bootimg::VendorBoot::parse(vendor)?.normal_boot_entries()?;
    let board = cpio::last_file(&entries, "etc/omamobile-compatible")?;
    let board = String::from_utf8_lossy(board);
    if board.trim_end() != conf.compatible {
        return Err(format!(
            "the vendor image is for {:?}, but device.conf is for {:?}",
            board.trim_end(),
            conf.compatible
        ));
    }
    let init = std::str::from_utf8(cpio::last_file(&entries, "init")?)
        .map_err(|_| "the base's /init is not a text script".to_string())?;
    let init = hook::hook(init)?;

    let mut files = vec![
        cpio::Entry::file("init", init.as_bytes()),
        cpio::Entry::dir("azulejo"),
        cpio::Entry::file(RECOVERY_PATH, program),
    ];
    files.extend(added);
    let ramdisk = lz4::compress(&cpio::write(&files)?)?;
    let image = bootimg::init_boot(&ramdisk, conf.os_version, conf.os_patch_level)?;
    let content = image.len();
    match &conf.avb {
        None => Ok(Made {
            image,
            content,
            free: None,
        }),
        Some(avb) => {
            let free = avb::check_fits(content, avb.partition_size)?;
            let image = avb::add_hash_footer(&image, avb, conf.os_version.0, &key()?)?;
            Ok(Made {
                image,
                content,
                free: Some(free),
            })
        }
    }
}
