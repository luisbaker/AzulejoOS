// SPDX-License-Identifier: MIT
//! The system's own programs. A variable can put another in the place of each,
//! as the tests do.

use std::{env, io::Write, process::{Command, Stdio}};

pub const NMCLI: (&str, &str) = ("AZULEJO_NMCLI", "nmcli");

fn command(program: (&str, &str), args: &[&str]) -> Command {
    let mut c = Command::new(env::var(program.0).unwrap_or_else(|_| program.1.into()));
    c.args(args).env("LC_ALL", "C").stderr(Stdio::null());
    c
}

/// What it prints, when it goes well.
pub fn run(program: (&str, &str), args: &[&str]) -> Option<String> {
    let out = command(program, args).stdin(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
/// Whether it goes well, with `text` on its standard input.
pub fn feed(program: (&str, &str), args: &[&str], text: &str) -> bool {
    let Ok(mut c) = command(program, args).stdin(Stdio::piped()).stdout(Stdio::null()).spawn() else { return false };
    let written = c.stdin.take().is_some_and(|mut i| i.write_all(text.as_bytes()).is_ok());
    c.wait().is_ok_and(|s| s.success()) && written
}

pub fn nmcli(args: &[&str]) -> Option<String> { run(NMCLI, &[&["--wait", "5"], args].concat()) }
pub fn busctl(args: &[&str]) -> Option<String> { run(("AZULEJO_BUSCTL", "busctl"), &[&["--system", "--timeout=5"], args].concat()) }
pub fn timedatectl(args: &[&str]) -> Option<String> { run(("AZULEJO_TIMEDATECTL", "timedatectl"), &[&["--no-ask-password"], args].concat()) }

/// The fields of a line of `nmcli -t`, where `\:` is a colon.
pub fn fields(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ':' => all.push(String::new()),
            '\\' => all.last_mut().unwrap().extend(chars.next()),
            c => all.last_mut().unwrap().push(c),
        }
    }
    all
}
