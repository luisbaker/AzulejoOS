// SPDX-License-Identifier: MIT
//! Exercises the app binaries under a headless Wayland compositor in the VM.

use std::{
    fs::{self, File},
    io,
    os::unix::{
        fs::{chown, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const UID: u32 = 1000;
const HOME: &str = "/run/azulejo-graphics/home";
const RUNTIME: &str = "/run/azulejo-graphics/runtime";
const DISPLAY: &str = "wayland-azulejo-test";
const POLL: Duration = Duration::from_millis(100);
const READY: Duration = Duration::from_secs(12);

fn guest(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .uid(UID)
        .gid(UID)
        .env("HOME", HOME)
        .env("USER", "azulejo-test")
        .env("XDG_RUNTIME_DIR", RUNTIME)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("WAYLAND_DISPLAY", DISPLAY)
        .env("LD_LIBRARY_PATH", "/usr/lib/aarch64-linux-gnu")
        .env("SLINT_BACKEND", "winit-software")
        .env("FONTCONFIG_FILE", "/etc/fonts/fonts.conf");
    command
}

fn stop(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_none() {
        child.kill()?;
        child.wait()?;
    }
    Ok(())
}

fn wait_for(child: &mut Child, mut ready: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let deadline = Instant::now() + READY;
    loop {
        if ready()? {
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "process exited before readiness: {status}"
            )));
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "no Wayland readiness",
            ));
        }
        thread::sleep(POLL);
    }
}

fn frame_presented(trace: &str) -> bool {
    if !trace.contains(".get_toplevel(") {
        return false;
    }
    for (offset, _) in trace.match_indices("wl_surface@") {
        let Some((request, later)) = trace[offset..].split_once('\n') else {
            continue;
        };
        let Some((surface, _)) = request.split_once(".attach(wl_buffer@") else {
            continue;
        };
        if later.contains(&format!("{surface}.commit()")) {
            return true;
        }
    }
    false
}

fn app_first_frame(program: &Path) -> io::Result<Child> {
    let name = program.file_name().unwrap_or_default();
    let log = Path::new("/run/azulejo-graphics")
        .join(name)
        .with_extension("log");
    let mut child = guest(program)
        .env("WAYLAND_DEBUG", "client")
        .stdout(Stdio::null())
        .stderr(File::create(&log)?)
        .spawn()?;
    let pid = child.id() as i32;
    let result = wait_for(&mut child, || {
        Ok(frame_presented(&fs::read_to_string(&log)?))
    })
    .and_then(|()| super::memory_usage(pid));
    let (used, _, resident) = match result {
        Ok(sample) => sample,
        Err(error) => {
            stop(&mut child)?;
            let trace = fs::read_to_string(log)?;
            let tail = trace.lines().rev().take(12).collect::<Vec<_>>();
            for line in tail.into_iter().rev() {
                eprintln!("{line}");
            }
            return Err(io::Error::other(format!("{}: {error}", program.display())));
        }
    };
    let name = name.to_string_lossy();
    println!("AzulejoOS Wayland frame: {name}");
    println!("AzulejoOS Wayland memory: program={name} used_kib={used} program_rss_kib={resident}");
    Ok(child)
}

fn collect_apps() -> io::Result<Vec<PathBuf>> {
    let mut programs = Vec::new();
    for app in fs::read_dir("/usr/lib/azulejo/apps")? {
        for file in fs::read_dir(app?.path().join("bin"))? {
            programs.push(file?.path());
        }
    }
    programs.sort();
    Ok(programs)
}

pub fn verify() -> io::Result<()> {
    for directory in [HOME, RUNTIME] {
        fs::create_dir_all(directory)?;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))?;
        chown(directory, Some(UID), Some(UID))?;
    }
    let log = "/run/azulejo-graphics/weston.log";
    let mut compositor = guest(Path::new("/usr/bin/weston"))
        .args([
            "--backend=headless-backend.so",
            "--shell=kiosk-shell.so",
            "--use-pixman",
            "--width=480",
            "--height=800",
            "--no-config",
            "--socket=wayland-azulejo-test",
        ])
        .stdout(Stdio::null())
        .stderr(File::create(log)?)
        .spawn()?;
    let result = (|| {
        let socket = Path::new(RUNTIME).join(DISPLAY);
        wait_for(&mut compositor, || socket.try_exists())?;
        let mut shell = app_first_frame(Path::new("/usr/bin/azulejo-shell"))?;
        let frames = (|| {
            let apps = collect_apps()?;
            for app in &apps {
                stop(&mut app_first_frame(app)?)?;
            }
            println!(
                "AzulejoOS graphical session: shell and {} app frames",
                apps.len()
            );
            Ok(())
        })();
        frames.and(stop(&mut shell))
    })();
    let stopped = stop(&mut compositor);
    if result.is_err() {
        eprintln!("{}", fs::read_to_string(log)?);
    }
    result.and(stopped)
}
