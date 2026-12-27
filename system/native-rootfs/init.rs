// SPDX-License-Identifier: MIT
//! Checks the native root filesystem as PID 1 on the virtual target.

use std::{
    ffi::c_int,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    process::{self, Child, Command},
    thread,
    time::{Duration, Instant},
};

const POWER_OFF: c_int = 0x4321fedc;
const SIGTERM: c_int = 15;
const MODEM_SOCKET: &str = "/run/azulejo-modem/socket";
const MODEM_WAIT: Duration = Duration::from_secs(8);

unsafe extern "C" {
    fn reboot(command: c_int) -> c_int;
    fn kill(pid: c_int, signal: c_int) -> c_int;
}

fn verify_root() -> io::Result<()> {
    let release = fs::read_to_string("/etc/os-release")?;
    if !release.lines().any(|line| line == "ID=azulejoos") {
        return Err(io::Error::other("AzulejoOS release metadata is missing"));
    }

    let mut elf = [0; 20];
    File::open("/usr/bin/azulejo-modemd")?.read_exact(&mut elf)?;
    if &elf[..6] != b"\x7fELF\x02\x01" || u16::from_le_bytes([elf[18], elf[19]]) != 183 {
        return Err(io::Error::other(
            "the modem daemon is not an ARM64 ELF executable",
        ));
    }

    Ok(())
}

fn check_modem(child: &mut Child) -> io::Result<()> {
    let deadline = Instant::now() + MODEM_WAIT;
    let mut socket = loop {
        match UnixStream::connect(MODEM_SOCKET) {
            Ok(socket) => break socket,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) && Instant::now() < deadline =>
            {
                if let Some(status) = child.try_wait()? {
                    return Err(io::Error::other(format!(
                        "the modem service exited: {status}"
                    )));
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    };
    socket.set_read_timeout(Some(MODEM_WAIT))?;
    socket.write_all(b"{\"action\":\"status\"}\n")?;
    let mut reply = String::new();
    BufReader::new(socket).read_line(&mut reply)?;
    for field in [
        r#""ok":true"#,
        r#""present":false"#,
        r#""sims":[]"#,
        r#""main":null"#,
    ] {
        if !reply.contains(field) {
            return Err(io::Error::other(
                "unexpected modem status for the virtual target",
            ));
        }
    }

    Ok(())
}

fn stop_modem(child: &mut Child) -> io::Result<()> {
    // The child is owned by PID 1 and has not been reaped here.
    if child.try_wait()?.is_none() && unsafe { kill(child.id() as c_int, SIGTERM) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let deadline = Instant::now() + MODEM_WAIT;
    loop {
        if let Some(status) = child.try_wait()? {
            if status.success() && !fs::exists(MODEM_SOCKET)? {
                return Ok(());
            }
            return Err(io::Error::other(format!(
                "the modem service did not stop cleanly: {status}"
            )));
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the modem service did not stop",
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn verify_modem() -> io::Result<()> {
    let mut child = Command::new("/usr/bin/azulejo-modemd")
        .env("AZULEJO_MODEM_LINES", "")
        .env("AZULEJO_MODEM_STATE", "none")
        .spawn()?;
    let checked = check_modem(&mut child);
    checked.and(stop_modem(&mut child))
}

fn main() -> io::Result<()> {
    if process::id() != 1 {
        return Err(io::Error::other("the virtual target requires PID 1"));
    }

    match verify_root().and_then(|()| verify_modem()) {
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
