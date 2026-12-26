// SPDX-License-Identifier: MIT
//! Mounts real ext4 images. Needs root, loop devices and mke2fs; without
//! them it says so, or fails with AZULEJO_NEED_ROOT=1 (for the CI).
#![cfg(target_os = "linux")]
mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use azulejo_vendor::{collect, inspect, sha256_hex, FIRMWARE};
use common::*;

fn ready() -> bool {
    let root = Command::new("id").arg("-u").output().is_ok_and(|o| o.stdout == b"0\n");
    let ready = root && Path::new("/dev/loop-control").exists() && Command::new("mke2fs").arg("-V").output().is_ok();
    if !ready {
        eprintln!("SKIPPED: needs root, loop devices and mke2fs");
        assert!(std::env::var_os("AZULEJO_NEED_ROOT").is_none());
    }
    ready
}

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("root/firmware/brcm")).unwrap();
    dir
}

/// Content for each file: 1.8 MB for the first, less for the others.
fn content(i: usize) -> Vec<u8> {
    (0..1_800_000u32 >> (3 * i)).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8 ^ i as u8).collect()
}

fn fill(dir: &Path) {
    for (i, f) in FIRMWARE.iter().enumerate() {
        fs::write(dir.join("root").join(f.source), content(i)).unwrap();
    }
}

fn ext4(dir: &Path) -> Vec<u8> {
    let img = dir.join("ext4.img");
    let made = Command::new("mke2fs")
        .args(["-q", "-F", "-t", "ext4", "-b", "4096", "-d"])
        .args([dir.join("root"), img.clone()])
        .arg("16M")
        .status()
        .unwrap();
    assert!(made.success());
    fs::read(img).unwrap()
}

fn write_super(dir: &Path, parts: &[Part]) -> PathBuf {
    let path = dir.join("super.img");
    fs::write(&path, make_super(parts)).unwrap();
    path
}

/// Nothing of this process may stay mounted or attached.
fn nothing_left(sup: &Path) {
    let mounts = fs::read_to_string("/proc/mounts").unwrap();
    assert!(!mounts.contains(&format!("azulejo-vendor-{}-", std::process::id())), "{mounts}");
    // The kernel may detach a little later, when something else looked at it.
    let attached = || {
        fs::read_dir("/sys/block").unwrap().flatten().any(|dev| {
            let back = fs::read_to_string(dev.path().join("loop/backing_file")).unwrap_or_default();
            back.trim_end() == sup.to_str().unwrap()
        })
    };
    let gone = (0..30).any(|_| !attached() || { std::thread::sleep(std::time::Duration::from_millis(100)); false });
    assert!(gone, "a loop device is still attached");
    let left = fs::read_dir(std::env::temp_dir()).unwrap().flatten();
    let own = format!("azulejo-vendor-{}-", std::process::id());
    assert!(!left.into_iter().any(|e| e.file_name().to_string_lossy().starts_with(&own)));
}

/// One test, as `nothing_left` looks at the whole process.
#[test]
fn copies_the_firmware_and_cleans_up() {
    if !ready() {
        return;
    }
    let dir = folder("collect");
    fill(&dir);
    let good = ext4(&dir);

    // Side A holds garbage: side B is used.
    let garbage = vec![0x5a; 1 << 20];
    let sup = write_super(&dir, &[
        Part("vendor_a", 1, vec![Ext::Data(&garbage)]),
        Part("vendor_b", 1, vec![Ext::Data(&good)]),
    ]);
    let before = sha256_hex(&fs::read(&sup).unwrap());
    let out = dir.join("out");
    let found = collect(&sup, &out).unwrap();
    assert_eq!(found.len(), FIRMWARE.len());
    for (i, f) in found.iter().enumerate() {
        let want = content(i);
        assert!(fs::read(out.join(f.name)).unwrap() == want, "{}", f.name);
        assert_eq!((f.size, &f.sha256), (want.len(), &sha256_hex(&want)));
    }
    assert_eq!(fs::read_dir(out.join("brcm")).unwrap().count(), 4, "no .part files");
    assert_eq!(inspect(&sup).unwrap(), found);
    assert_eq!(sha256_hex(&fs::read(&sup).unwrap()), before, "super changed");
    nothing_left(&sup);

    let root = dir.join("root/firmware");
    // An unknown set must never reach the driver or block normal Wi-Fi extraction.
    for name in ["cs35l41-dsp1-spk-prot.wmfw", "cs35l41-dsp1-spk-prot.bin", "R-cs35l41-dsp1-spk-prot.bin"] {
        fs::write(root.join(name), name).unwrap();
    }
    let sup = write_super(&dir, &[Part("vendor_a", 1, vec![Ext::Data(&ext4(&dir))])]);
    let speakers = dir.join("speakers");
    let error = azulejo_vendor::speakers(&sup, &speakers).unwrap_err();
    assert!(error.to_string().contains("unverified speaker"), "{error}");
    assert!(!speakers.exists());
    assert_eq!(collect(&sup, &out).unwrap(), found);
    assert!(!out.join("cirrus").exists());
    nothing_left(&sup);

    // Links inside are followed, one that leaves is not; it was optional.
    fs::rename(root.join("bcmdhd.cal"), root.join("real.cal")).unwrap();
    symlink("real.cal", root.join("bcmdhd.cal")).unwrap();
    fs::remove_file(root.join("brcm/BCM.hcd")).unwrap();
    symlink("/etc/passwd", root.join("brcm/BCM.hcd")).unwrap();
    let sup = write_super(&dir, &[Part("vendor_a", 1, vec![Ext::Data(&ext4(&dir))])]);
    let found = inspect(&sup).unwrap();
    assert_eq!(found.iter().map(|f| f.source).collect::<Vec<_>>(), FIRMWARE.iter().map(|f| f.source).filter(|s| *s != "firmware/brcm/BCM.hcd").collect::<Vec<_>>());
    nothing_left(&sup);

    // A required file that is a folder, too large, empty or missing.
    let clm = root.join("bcmdhd_clm.blob");
    for (case, why) in ["not a regular", "size", "size", "No such file"].iter().enumerate() {
        let _ = fs::remove_file(&clm);
        match case {
            0 => fs::create_dir(&clm).unwrap(),
            1 => {
                fs::remove_dir(&clm).unwrap();
                fs::File::create(&clm).and_then(|f| f.set_len((64 << 20) + 1)).unwrap();
            }
            2 => fs::write(&clm, "").unwrap(),
            _ => {}
        }
        let sup = write_super(&dir, &[Part("vendor_a", 1, vec![Ext::Data(&ext4(&dir))])]);
        let out = dir.join("none");
        let e = collect(&sup, &out).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
        assert!(!out.exists());
        nothing_left(&sup);
    }
}
