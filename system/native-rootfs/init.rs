// SPDX-License-Identifier: MIT
//! Checks the native root filesystem as PID 1 on the virtual target.

use std::{
    ffi::c_int,
    fs::{self, File},
    io::{self, Read, Write},
    process, thread,
};

const POWER_OFF: c_int = 0x4321fedc;

unsafe extern "C" {
    fn reboot(command: c_int) -> c_int;
}

fn verify_root() -> io::Result<()> {
    let release = fs::read_to_string("/etc/os-release")?;
    if !release.lines().any(|line| line == "ID=azulejoos") {
        return Err(io::Error::other("AzulejoOS release metadata is missing"));
    }

    let mut elf = [0; 20];
    File::open("/usr/bin/azulejo-modemd")?.read_exact(&mut elf)?;
    if &elf[..6] != b"\x7fELF\x02\x01" || u16::from_le_bytes([elf[18], elf[19]]) != 183 {
        return Err(io::Error::other("the modem daemon is not an ARM64 ELF executable"));
    }

    Ok(())
}

fn main() -> io::Result<()> {
    if process::id() != 1 {
        return Err(io::Error::other("the virtual target requires PID 1"));
    }

    match verify_root() {
        Ok(()) => println!("AzulejoOS native ARM64 rootfs ready"),
        Err(error) => eprintln!("AzulejoOS native ARM64 rootfs failed: {error}"),
    }
    io::stdout().flush()?;

    // This is the Linux power-off request from the virtual target's init.
    unsafe { reboot(POWER_OFF) };
    eprintln!("could not power off: {}", io::Error::last_os_error());
    loop {
        thread::park();
    }
}
