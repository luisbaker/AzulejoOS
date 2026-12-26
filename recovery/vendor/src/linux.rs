// SPDX-License-Identifier: MIT
//! Mounts the vendor partition read-only, through a read-only loop device.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Error, ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::bytes::bad;
use crate::{sha256_hex, Check, Found, Region, Super, FIRMWARE};

/// The largest file, of the sound and sensor chip, is about 21 MB.
const MAX_FILE: u64 = 64 << 20;

const CTL_GET_FREE: libc::c_ulong = 0x4c82;
const CONFIGURE: libc::c_ulong = 0x4c0a;
const CLR_FD: libc::c_ulong = 0x4c01;
const READ_ONLY: u32 = 1;
/// The kernel detaches it after the last user, even if this program dies.
const AUTOCLEAR: u32 = 4;

#[repr(C)]
struct LoopInfo {
    device: u64,
    inode: u64,
    rdevice: u64,
    offset: u64,
    size_limit: u64,
    number: u32,
    encrypt_type: u32,
    encrypt_key_size: u32,
    flags: u32,
    file_name: [u8; 64],
    crypt_name: [u8; 64],
    encrypt_key: [u8; 32],
    init: [u64; 2],
}

#[repr(C)]
struct LoopConfig {
    fd: u32,
    block_size: u32,
    info: LoopInfo,
    reserved: [u64; 8],
}

fn check(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 { Err(Error::last_os_error()) } else { Ok(r) }
}

pub(crate) fn context(what: &str, e: Error) -> Error {
    Error::new(e.kind(), format!("{what}: {e}"))
}

/// A read-only loop device over a part of a file; detached when dropped.
struct Loop {
    file: File,
    path: PathBuf,
}

impl Loop {
    fn attach(back: &File, region: &Region) -> io::Result<Loop> {
        let control = File::open("/dev/loop-control")?;
        for _ in 0..5 {
            // SAFETY: LOOP_CTL_GET_FREE takes no argument.
            let n = check(unsafe { libc::ioctl(control.as_raw_fd(), CTL_GET_FREE as _) })?;
            let path = PathBuf::from(format!("/dev/loop{n}"));
            let file = File::open(&path)?;
            let info = LoopInfo {
                device: 0,
                inode: 0,
                rdevice: 0,
                offset: region.offset,
                size_limit: region.len,
                number: 0,
                encrypt_type: 0,
                encrypt_key_size: 0,
                flags: READ_ONLY | AUTOCLEAR,
                file_name: [0; 64],
                crypt_name: [0; 64],
                encrypt_key: [0; 32],
                init: [0; 2],
            };
            let config = LoopConfig { fd: back.as_raw_fd() as u32, block_size: 0, info, reserved: [0; 8] };
            // SAFETY: `config` has the kernel's struct loop_config layout and outlives the call.
            match check(unsafe { libc::ioctl(file.as_raw_fd(), CONFIGURE as _, &config) }) {
                Ok(_) => return Ok(Loop { file, path }),
                Err(e) if e.raw_os_error() == Some(libc::EBUSY) => continue, // someone took it first
                Err(e) => return Err(e),
            }
        }
        Err(Error::other("no free loop device"))
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        // SAFETY: LOOP_CLR_FD takes no argument.
        unsafe { libc::ioctl(self.file.as_raw_fd(), CLR_FD as _) };
    }
}

/// A new folder only root can enter; removed when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new() -> io::Result<Folder> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("azulejo-vendor-{}-{n}", std::process::id());
        // Fails if it exists, whoever made it. A recovery may lack /tmp.
        let make = |parent: &Path| {
            let path = parent.join(&name);
            DirBuilder::new().mode(0o700).create(&path).map(|()| Folder(path))
        };
        make(&std::env::temp_dir()).or_else(|e| make(Path::new("/run")).map_err(|_| e))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

/// Dropped in this order: unmounted, folder removed, loop detached.
pub(crate) struct Mount {
    target: CString,
    mounted: bool,
    folder: Folder,
    _loop: Loop,
}

impl Mount {
    pub(crate) fn new(back: &File, region: &Region) -> io::Result<Mount> {
        let dev = Loop::attach(back, region).map_err(|e| context("loop device", e))?;
        let folder = Folder::new().map_err(|e| context("folder for the mount", e))?;
        let source = CString::new(dev.path.as_os_str().as_bytes())?;
        let target = CString::new(folder.0.as_os_str().as_bytes())?;
        let flags = libc::MS_RDONLY | libc::MS_NODEV | libc::MS_NOSUID | libc::MS_NOEXEC;
        // SAFETY: every pointer is a string that ends with NUL and outlives the call.
        check(unsafe {
            libc::mount(source.as_ptr(), target.as_ptr(), c"ext4".as_ptr(), flags, c"noload".as_ptr().cast())
        })
        .map_err(|e| context("mount", e))?;
        Ok(Mount { target, mounted: true, folder, _loop: dev })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.folder.0
    }

    fn unmount(&mut self, flags: libc::c_int) -> io::Result<()> {
        if self.mounted {
            // SAFETY: `target` is a string that ends with NUL.
            check(unsafe { libc::umount2(self.target.as_ptr(), flags) }).map_err(|e| context("unmount", e))?;
            self.mounted = false;
        }
        Ok(())
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        let _ = self.unmount(libc::MNT_DETACH);
    }
}

/// Reads a regular file below `root`; links may not lead out of it.
pub(crate) fn read(root: &Path, path: &str) -> io::Result<Vec<u8>> {
    let real = root.join(path).canonicalize()?;
    if !real.starts_with(root.canonicalize()?) {
        return Err(bad("a link leaves the partition"));
    }
    // Nothing changes on a read-only mount between this and the open.
    let meta = fs::symlink_metadata(&real)?;
    if !meta.is_file() {
        return Err(bad("not a regular file"));
    }
    if meta.len() == 0 || meta.len() > MAX_FILE {
        return Err(bad(format!("strange size, {} bytes", meta.len())));
    }
    let mut data = Vec::new();
    File::open(&real)?.take(MAX_FILE).read_to_end(&mut data)?;
    if data.len() as u64 != meta.len() {
        return Err(bad("cut short"));
    }
    Ok(data)
}

fn from_region(back: &File, region: &Region) -> io::Result<Vec<(Found, Vec<u8>)>> {
    let mut mount = Mount::new(back, region)?;
    let mut all = Vec::new();
    for f in &FIRMWARE {
        match read(mount.root(), f.source) {
            Ok(data) => {
                let sha256 = sha256_hex(&data);
                let check = Check::of(&sha256, f.known);
                all.push((Found { source: f.source, name: f.name, size: data.len(), sha256, check }, data));
            }
            Err(e) if f.required => return Err(context(f.source, e)),
            Err(_) => {}
        }
    }
    mount.unmount(0)?;
    Ok(all)
}

fn load(super_path: &Path) -> io::Result<Vec<(Found, Vec<u8>)>> {
    let back = File::open(super_path).map_err(|e| context("super", e))?;
    let mut errors = Vec::new();
    for region in Super::open(&back)?.vendors()? {
        match from_region(&back, &region) {
            Ok(all) => return Ok(all),
            Err(e) => errors.push(format!("{}: {e}", region.name)),
        }
    }
    Err(Error::new(ErrorKind::NotFound, format!("no Wi-Fi firmware: {}", errors.join("; "))))
}

/// Finds and hashes the files, without writing any.
pub fn inspect(super_path: &Path) -> io::Result<Vec<Found>> {
    Ok(load(super_path)?.into_iter().map(|(found, _)| found).collect())
}

/// Copies the files to `out_dir`, under the kernel's names. An optional
/// file that can't be read is left out; a required one is an error, and
/// then nothing is written. Needs root.
pub fn collect(super_path: &Path, out_dir: &Path) -> io::Result<Vec<Found>> {
    let mut all = Vec::new();
    for (found, data) in load(super_path)? {
        let to = out_dir.join(found.name);
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        // Complete or absent.
        let part = out_dir.join(format!("{}.part", found.name));
        fs::write(&part, &data).and_then(|()| fs::rename(&part, &to)).map_err(|e| context(found.name, e))?;
        all.push(found);
    }
    Ok(all)
}
