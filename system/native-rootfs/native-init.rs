// SPDX-License-Identifier: MIT
//! PID 1 for the native ARM64 filesystem.

mod graphics_probe;
mod modem_probe;

use std::{
    env,
    ffi::{c_int, c_ulong, c_void, CStr},
    fs, io,
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::Path,
    process::{self, Command},
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const SIGINT: c_int = 2;
const SIGKILL: c_int = 9;
const SIGTERM: c_int = 15;
const WNOHANG: c_int = 1;
const POWER_OFF: c_int = 0x4321fedc;
const MOUNT_FLAGS: c_ulong = 2 | 4 | 8; // nosuid, nodev, noexec
const MODEM_SOCKET: &str = "/run/azulejo-modem/socket";
const POLL: Duration = Duration::from_millis(50);
const STOP_WAIT: Duration = Duration::from_secs(8);
const RESTART_INTERVAL: Duration = Duration::from_secs(1);
static SHUTDOWN: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn kill(pid: c_int, signal: c_int) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn signal(sig: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn mount(
        source: *const std::ffi::c_char,
        target: *const std::ffi::c_char,
        filesystem: *const std::ffi::c_char,
        flags: c_ulong,
        data: *const c_void,
    ) -> c_int;
    fn sync();
    fn reboot(command: c_int) -> c_int;
}

extern "C" fn request_shutdown(_: c_int) {
    SHUTDOWN.store(true, Ordering::Relaxed);
}

fn mount_fs(target: &CStr, filesystem: &CStr, options: Option<&CStr>) -> io::Result<()> {
    let path = target.to_str().expect("static mount path");
    fs::create_dir_all(path)?;
    // The names and optional mount data are NUL-terminated.
    if unsafe {
        mount(
            filesystem.as_ptr(),
            target.as_ptr(),
            filesystem.as_ptr(),
            MOUNT_FLAGS,
            options.map_or(ptr::null(), |value| value.as_ptr().cast()),
        )
    } != 0
    {
        return Err(io::Error::other(format!(
            "mount {path}: {}",
            io::Error::last_os_error()
        )));
    }

    Ok(())
}

fn prepare_filesystems() -> io::Result<()> {
    let mountinfo = "/proc/self/mountinfo";
    let mounts = match fs::read_to_string(mountinfo) {
        Ok(mounts) => mounts,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            mount_fs(c"/proc", c"proc", None)?;
            fs::read_to_string(mountinfo)?
        }
        Err(e) => return Err(e),
    };

    for (target, filesystem, options) in [
        (c"/sys", c"sysfs", None),
        (c"/run", c"tmpfs", Some(c"mode=0755")),
    ] {
        let target_name = target.to_str().expect("static mount path");
        let filesystem_name = filesystem.to_str().expect("static filesystem name");
        let mounted = mounts
            .lines()
            .filter_map(|line| line.split_once(" - "))
            .find(|(fields, _)| fields.split_whitespace().nth(4) == Some(target_name));
        match mounted {
            Some((_, fields)) if fields.split_whitespace().next() == Some(filesystem_name) => {}
            Some(_) => {
                return Err(io::Error::other(format!(
                    "unexpected filesystem at {target_name}"
                )))
            }
            None => mount_fs(target, filesystem, options)?,
        }
    }
    Ok(())
}

fn start_modem(verify: bool) -> io::Result<c_int> {
    let mut command = Command::new("/usr/bin/azulejo-modemd");
    if verify {
        command
            .env("AZULEJO_MODEM_LINES", "")
            .env("AZULEJO_MODEM_STATE", "none");
    }
    // PID 1 collects this child and any reparented descendants with waitpid.
    Ok(command.spawn()?.id() as c_int)
}

fn reap_child(pid: c_int) -> io::Result<Option<c_int>> {
    loop {
        let mut status = 0;
        // A nonblocking wait also collects any exited orphan reparented to PID 1.
        match unsafe { waitpid(-1, &mut status, WNOHANG) } {
            0 => return Ok(None),
            found if found == pid => return Ok(Some(status)),
            -1 => {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
            _ => {}
        }
    }
}

fn send(child: c_int, sig: c_int) -> io::Result<()> {
    // The child has not been reaped, so its PID cannot have been reused.
    if unsafe { kill(child, sig) } != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(3) {
            // ESRCH: the child is already gone.
            return Err(error);
        }
    }
    Ok(())
}

fn stop_child(child: c_int) -> io::Result<c_int> {
    send(child, SIGTERM)?;
    let deadline = Instant::now() + STOP_WAIT;
    let mut killed = false;
    loop {
        if let Some(status) = reap_child(child)? {
            return Ok(status);
        }
        if !killed && Instant::now() >= deadline {
            send(child, SIGKILL)?;
            killed = true;
        }
        thread::sleep(POLL);
    }
}

fn verify_socket() -> io::Result<()> {
    let deadline = Instant::now() + STOP_WAIT;
    loop {
        match UnixStream::connect(MODEM_SOCKET) {
            Ok(socket) => return modem_probe::check_status(socket, STOP_WAIT),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) && Instant::now() < deadline =>
            {
                thread::sleep(POLL)
            }
            Err(error) => return Err(error),
        }
    }
}

fn memory_kib(stats: &str, field: &str) -> io::Result<u64> {
    stats
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .and_then(|value| value.split_whitespace().next())
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| io::Error::other(format!("missing memory field {field}")))
}

fn memory_usage(child: c_int) -> io::Result<(u64, u64, u64)> {
    let system = fs::read_to_string("/proc/meminfo")?;
    let total = memory_kib(&system, "MemTotal:")?;
    let available = memory_kib(&system, "MemAvailable:")?;
    let process = fs::read_to_string(format!("/proc/{child}/status"))?;
    let resident = memory_kib(&process, "VmRSS:")?;
    Ok((total.saturating_sub(available), total, resident))
}

fn memory_sample(child: c_int) -> io::Result<()> {
    let (used, total, modem) = memory_usage(child)?;
    println!("AzulejoOS native memory: used_kib={used} total_kib={total} modem_rss_kib={modem}");
    Ok(())
}

fn check_dynamic_program(program: &Path) -> io::Result<()> {
    let result = Command::new("/lib/ld-linux-aarch64.so.1")
        .arg("--list")
        .arg(program)
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "{}: {}",
            program.display(),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    Ok(())
}

fn verify_platform() -> io::Result<()> {
    let apps = Path::new("/usr/lib/azulejo/apps");
    if !apps.try_exists()? {
        return Ok(());
    }
    check_dynamic_program(Path::new("/usr/bin/azulejo-shell"))?;
    let mut count = 0;
    for app in fs::read_dir(apps)? {
        let app = app?.path();
        if !app.join("azulejo.json").is_file() || !app.join("icon.svg").is_file() {
            return Err(io::Error::other(format!(
                "incomplete app at {}",
                app.display()
            )));
        }
        let mut files = fs::read_dir(app.join("bin"))?;
        let program = files
            .next()
            .transpose()?
            .ok_or_else(|| io::Error::other(format!("missing program at {}", app.display())))?;
        if !program.file_type()?.is_file() || files.next().is_some() {
            return Err(io::Error::other(format!(
                "unexpected programs at {}",
                app.display()
            )));
        }
        check_dynamic_program(&program.path())?;
        count += 1;
    }
    println!("AzulejoOS native platform: shell and {count} app binaries resolved");
    Ok(())
}

fn supervise(verify: bool, graphics: bool) -> io::Result<()> {
    if verify && fs::metadata("/run")?.permissions().mode() & 0o777 != 0o755 {
        return Err(io::Error::other("unexpected permissions on /run"));
    }
    let mut crash_verified = false;
    while !SHUTDOWN.load(Ordering::Relaxed) {
        let started = Instant::now();
        let child = start_modem(verify)?;
        if verify {
            if let Err(error) = verify_socket() {
                stop_child(child)?;
                return Err(error);
            }
            if crash_verified {
                let session = if graphics {
                    graphics_probe::verify()
                } else {
                    Ok(())
                };
                let sample = memory_sample(child);
                if stop_child(child)? != 0 || Path::new(MODEM_SOCKET).exists() {
                    return Err(io::Error::other("the restarted modem did not stop cleanly"));
                }
                session?;
                sample?;
                println!("AzulejoOS native init recovered the modem service");
                return Ok(());
            }
            send(child, SIGKILL)?;
        }

        loop {
            if let Some(status) = reap_child(child)? {
                if verify {
                    if status & 0x7f != SIGKILL || !Path::new(MODEM_SOCKET).exists() {
                        return Err(io::Error::other(
                            "the modem crash did not leave the expected socket",
                        ));
                    }
                    crash_verified = true;
                }
                eprintln!("AzulejoOS init: modem exited (wait status {status})");
                break;
            }
            if SHUTDOWN.load(Ordering::Relaxed) {
                stop_child(child)?;
                return Ok(());
            }
            thread::sleep(POLL);
        }

        thread::sleep(RESTART_INTERVAL.saturating_sub(started.elapsed()));
    }
    Ok(())
}

fn main() -> io::Result<()> {
    if process::id() != 1 {
        return Err(io::Error::other("AzulejoOS init requires PID 1"));
    }
    // The handlers only set an atomic flag. Shutdown and reaping run on the main thread.
    for sig in [SIGINT, SIGTERM] {
        if unsafe { signal(sig, request_shutdown) } == usize::MAX {
            return Err(io::Error::last_os_error());
        }
    }
    let verify = env::args_os().any(|arg| arg == "--verify");
    let graphics = env::args_os().any(|arg| arg == "--graphics");
    let result = prepare_filesystems().and_then(|()| {
        if verify {
            let version = Command::new("/usr/bin/getconf")
                .arg("GNU_LIBC_VERSION")
                .output()?;
            if !version.status.success() {
                return Err(io::Error::other("could not run the dynamic libc probe"));
            }
            let version = String::from_utf8_lossy(&version.stdout);
            println!("AzulejoOS native runtime: {}", version.trim());
            verify_platform()?;
        }
        supervise(verify, graphics)
    });
    match result {
        Ok(()) => {
            // Flush filesystem writes before the Linux power-off request.
            unsafe {
                sync();
                reboot(POWER_OFF);
            }
            eprintln!(
                "AzulejoOS init: could not power off: {}",
                io::Error::last_os_error()
            );
        }
        Err(error) => eprintln!("AzulejoOS init: {error}"),
    }
    // Keep PID 1 alive so startup failure leaves the console available.
    loop {
        thread::park();
    }
}
