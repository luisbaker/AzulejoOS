// SPDX-License-Identifier: MIT
//! The modem's folder out of made-up partitions. Needs what
//! collect.rs does.
#![cfg(target_os = "linux")]
mod common;

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use azulejo_vendor::{modem, position, sha256_hex};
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

fn file(root: &Path, path: &str, data: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, data).unwrap();
    let run = path.parent().unwrap().ends_with("bin") || path.parent().unwrap().ends_with("bin/hw");
    fs::set_permissions(path, fs::Permissions::from_mode(if run { 0o755 } else { 0o644 })).unwrap();
}

fn ext4(root: &Path) -> Vec<u8> {
    let img = root.with_extension("img");
    let _ = fs::remove_file(&img);
    let made = Command::new("mke2fs").args(["-q", "-F", "-t", "ext4", "-b", "4096", "-d"]).args([root, &img]).arg("16M").status();
    assert!(made.unwrap().success());
    fs::read(img).unwrap()
}

struct Original(PathBuf);

impl Original {
    fn new() -> Original {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("modem");
        let _ = fs::remove_dir_all(&dir);
        let (v, s, r) = (dir.join("vendor"), dir.join("system"), dir.join("runtime"));
        file(&v, "bin/cbd", elf(&["libc.so", "libjson.so", "libshared.so"], "CP Boot Daemon"));
        file(&v, "bin/rfsd", elf(&["libc.so"], "/dev/umts_rfs0"));
        file(&v, "bin/hw/lhd", elf(&["libc.so"], ""));
        file(&v, "bin/hw/gpsd", elf(&["libshared.so", "libcom.android.tethering.connectivity_native.so"], "$pglirm"));
        file(&v, "lib64/libjson.so", elf(&["libdeep.so", "libjson.so"], ""));
        file(&v, "lib64/libshared.so", elf(&[], "the vendor's"));
        file(&v, "lib64/libunused.so", elf(&[], ""));
        for f in ["build.prop", "etc/fstab.modem", "etc/init/cbd.rc", "etc/init/rfsd.rc", "firmware/carrierconfig/cfg.db", "firmware/carrierconfig/manifests/one", "firmware/uecapconfig/one.bin", "firmware/SensorHub.patch", "etc/gnss/lhd.conf", "etc/gnss/gps.xml"] {
            file(&v, f, f);
        }
        file(&s, "system/bin/servicemanager", elf(&["libdeep.so"], ""));
        file(&s, "system/etc/hosts", "h");
        file(&s, "system/lib64/libdeep.so", elf(&[], ""));
        file(&s, "system/lib64/libshared.so", elf(&[], "the system's"));
        file(&s, "system/bin/mksh", elf(&["libshared.so"], "a shell"));
        symlink("mksh", s.join("system/bin/sh")).unwrap();
        file(&s, "system/bin/toybox", elf(&[], ""));
        file(&s, "system/build.prop", "s");
        file(&r, "bin/linker64", "linker");
        for l in ["libc.so", "libm.so", "libdl.so", "libdl_android.so"] {
            file(&r, &format!("lib64/bionic/{l}"), l);
        }
        file(&s, "system/apex/com.android.runtime.apex", make_apex(&ext4(&r), 0));
        Original(dir)
    }
    fn make(&self) -> PathBuf {
        let (vendor, system) = (ext4(&self.0.join("vendor")), ext4(&self.0.join("system")));
        let path = self.0.join("super.img");
        // Side B says it has a vendor, but nothing that goes with it.
        let img = make_super(&[
            Part("vendor_b", 1, vec![Ext::Data(&[0x5a; 4096])]),
            Part("vendor_a", 1, vec![Ext::Data(&vendor)]),
            Part("system_a", 1, vec![Ext::Data(&system)]),
        ]);
        fs::write(&path, img).unwrap();
        path
    }
}

/// One test, as it looks at what the whole process has mounted.
#[test]
fn makes_the_modems_folder() {
    if !ready() {
        return;
    }
    let original = Original::new();
    let sup = original.make();
    let before = sha256_hex(&fs::read(&sup).unwrap());
    let out = original.0.join("out");
    file(&out, "old", "from before");
    modem(&sup, &out).unwrap();
    assert_eq!(sha256_hex(&fs::read(&sup).unwrap()), before, "super changed");

    let has = |f: &str| fs::symlink_metadata(out.join(f)).is_ok();
    for f in ["vendor/bin/rfsd", "vendor/lib64/libjson.so", "system/lib64/libdeep.so", "vendor/build.prop", "vendor/etc/fstab.modem",
        "vendor/firmware/carrierconfig/manifests/one", "vendor/firmware/uecapconfig/one.bin", "apex/com.android.runtime/bin/linker64", "apex/com.android.runtime/lib64/bionic/libc.so"] {
        assert!(has(f), "{f}");
    }
    assert!(!has("old") && !has("vendor/lib64/libunused.so") && !out.with_extension("part").exists());
    let shared = |side: &str| String::from_utf8_lossy(&fs::read(out.join(side).join("lib64/libshared.so")).unwrap()).into_owned();
    assert!(shared("vendor").contains("the vendor's") && shared("system").contains("the system's"));
    let link = |f: &str| fs::read_link(out.join(f)).unwrap().to_str().unwrap().to_string();
    assert_eq!(link("system/bin/linker64"), "/apex/com.android.runtime/bin/linker64");
    assert_eq!(link("system/lib64/libc.so"), "/apex/com.android.runtime/lib64/bionic/libc.so");
    assert_eq!(link("system/bin/tar"), "toybox");
    let mode = |f: &str| fs::metadata(out.join(f)).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode("vendor/bin/cbd"), mode("system/bin/sh"), mode("vendor/build.prop")), (0o755, 0o755, 0o644));
    let mounts = fs::read_to_string("/proc/mounts").unwrap();
    assert!(!mounts.contains(&format!("azulejo-vendor-{}-", std::process::id())), "{mounts}");

    // The position chip's, with a library that the image has its own for.
    let place = original.0.join("place/root");
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    position(&sup, &place).unwrap();
    for f in ["vendor/bin/hw/lhd", "vendor/bin/hw/gpsd", "vendor/lib64/libshared.so", "vendor/firmware/SensorHub.patch", "system/bin/servicemanager", "system/bin/linker64", "system/lib64/libdeep.so", "system/etc/hosts"] {
        assert!(fs::symlink_metadata(place.join(f)).is_ok(), "{f}");
    }
    assert_eq!(fs::read_to_string(place.with_file_name("STUBS")).unwrap(), "libcom.android.tethering.connectivity_native.so\n");

    // What fails leaves the folder that was there.
    let refused = |why: &str| {
        let e = modem(&original.make(), &out).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
        assert!(has("vendor/bin/rfsd"));
    };
    let deep = original.0.join("system/system/lib64/libdeep.so");
    fs::remove_file(&deep).unwrap();
    refused("needs libdeep.so, which isn't there");
    symlink("/etc/passwd", &deep).unwrap();
    refused("libdeep.so");
    file(&original.0.join("system"), "system/lib64/libdeep.so.1", elf(&[], ""));
    fs::remove_file(&deep).unwrap();
    symlink("libdeep.so.1", &deep).unwrap();
    modem(&original.make(), &out).unwrap();
    file(&original.0.join("vendor"), "bin/rfsd", elf(&[], "something else"));
    refused("aren't the modem's programs");
    file(&original.0.join("vendor"), "bin/rfsd", &elf(&["libc.so"], "")[..200]);
    refused("rfsd");
    let runtime = ext4(&original.0.join("runtime"));
    file(&original.0.join("system"), "system/apex/com.android.runtime.apex", make_apex(&runtime, 8));
    refused("compressed");
}
