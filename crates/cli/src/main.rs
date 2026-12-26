// SPDX-License-Identifier: MIT
use std::{env, ffi::OsString, fs, path::{Path, PathBuf}, process::{exit, Command, Stdio}};

use azulejo::packages::{self, Invalid, Manifest};

const HELP: &str = "\
azulejo: make, try, package and install apps.

  azulejo new FOLDER ID [NAME]   a new app, such as: new notes org.example.notes
  azulejo check FOLDER           look for problems in its azulejo.json
  azulejo run APP [--sim]        run a folder or an installed app; --sim
                                 pretends to have a modem (always so on a PC)
  azulejo package FOLDER [--target T]
                                 build it and make ID-VERSION-ARCH.azl; T is a
                                 Rust target, such as aarch64-unknown-linux-gnu
  azulejo install FILE.azl       install it for this user
  azulejo remove ID              uninstall it; what it stored is kept
  azulejo list                   installed apps
  azulejo desktop FOLDER PLACE   the desktop entry of an app kept in PLACE

An app runs as you, with no sandbox: install only what you trust.";

type Result<T> = std::result::Result<T, Invalid>;
fn bad<T>(why: impl Into<String>) -> Result<T> { Err(Invalid(why.into())) }

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || ["-h", "--help", "help"].contains(&args[0].as_str()) {
        println!("{HELP}");
        return;
    }
    let cmd = args.remove(0);
    let sim = cmd == "run" && take(&mut args, "--sim");
    let target = if cmd == "package" { take_value(&mut args, "--target") } else { Ok(None) };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match (cmd.as_str(), args.as_slice(), target) {
        _ if args.iter().any(|a| a.starts_with('-')) => usage(),
        ("new", [folder, id], _) => new(Path::new(folder), id, None),
        ("new", [folder, id, name], _) => new(Path::new(folder), id, Some(name)),
        ("check", [folder], _) => packages::manifest(Path::new(folder)).map(|m| println!("ok: {}", m.id)),
        ("run", [app], _) => run(app, sim),
        ("package", [folder], Ok(target)) => package(Path::new(folder), target.as_deref()),
        ("install", [file], _) => packages::install(Path::new(file)).map(|m| println!("installed {} {}", m.name, m.version)),
        ("remove", [id], _) => packages::remove(id).map(|()| println!("removed {id}")),
        ("list", [], _) => {
            for (id, (m, folder)) in packages::installed() {
                println!("{id}\t{}\t{}\t{}", m.version, m.local_name(), folder.display());
            }
            Ok(())
        }
        ("desktop", [folder, place], _) => {
            packages::manifest(Path::new(folder)).map(|m| print!("{}", packages::desktop_entry(&m, Path::new(place))))
        }
        _ => usage(),
    };
    if let Err(e) = done {
        eprintln!("azulejo: {e}");
        exit(1);
    }
}

fn usage() -> ! {
    eprintln!("{HELP}");
    exit(2)
}

fn take(args: &mut Vec<String>, flag: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != flag);
    args.len() < before
}

fn take_value(args: &mut Vec<String>, flag: &str) -> std::result::Result<Option<String>, ()> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(None) };
    args.remove(i);
    if i < args.len() { Ok(Some(args.remove(i))) } else { Err(()) }
}

fn new(folder: &Path, id: &str, name: Option<&str>) -> Result<()> {
    if !packages::valid_id(id) {
        return bad("ID: lower-case words with dots, such as \"org.example.notes\"");
    }
    if folder.exists() {
        return bad(format!("{} already exists", folder.display()));
    }
    let last = id.rsplit('.').next().unwrap_or(id);
    let name = name.map(str::to_string).unwrap_or_else(|| last[..1].to_uppercase() + &last[1..]);
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return bad("NAME: one line of text");
    }
    let program = id.replace(['.', '_'], "-");
    let m = Manifest { id: id.into(), name: name.clone(), names: Default::default(), version: "0.1.0".into(), exec: program.clone(), icon: "icon.svg".into(), arch: None };
    let manifest = serde_json::to_string_pretty(&m).map_err(|e| Invalid(e.to_string()))? + "\n";
    // The name goes into a Slint string, where only these two mean something.
    let quoted = name.replace('\\', "\\\\").replace('"', "\\\"");
    let fill = |text: &str| text.replace("@PROGRAM@", &program).replace("@ID@", id).replace("@NAME@", &quoted);
    for (file, text) in [
        ("azulejo.json", manifest),
        ("Cargo.toml", fill(include_str!("../template/Cargo.toml.in"))),
        ("build.rs", fill(include_str!("../template/build.rs"))),
        ("src/main.rs", fill(include_str!("../template/src/main.rs"))),
        ("ui/main.slint", fill(include_str!("../template/ui/main.slint"))),
        ("lang/pt.po", include_str!("../template/lang/pt.po").into()),
        ("icon.svg", include_str!("../template/icon.svg").into()),
        (".gitignore", "/target/\n*.azl\n".into()),
    ] {
        azulejo::paths::write_atomic(&folder.join(file), &text)?;
    }
    packages::manifest(folder)?;
    println!("{0}: azulejo run {0}", folder.display());
    Ok(())
}

fn cargo(folder: &Path, command: &str) -> Command {
    let mut c = Command::new(env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo")));
    c.arg(command).arg("--manifest-path").arg(folder.join("Cargo.toml"));
    c
}

fn no_cargo(e: std::io::Error) -> Invalid { Invalid(format!("cargo: {e} (install Rust from https://rustup.rs)")) }

/// Ends with the app's own exit code.
fn run(app: &str, sim: bool) -> Result<()> {
    let folder = Path::new(app);
    let mut c = if folder.join("azulejo.json").is_file() {
        let m = packages::manifest(folder)?;
        let mut c = cargo(folder, "run");
        c.args(["--bin", &m.exec, "--"]);
        c
    } else if let Some((m, dir)) = packages::installed().remove(packages::canonical_id(app)) {
        Command::new(dir.join("bin").join(m.exec))
    } else {
        return bad(format!("no such app: {app}"));
    };
    if sim {
        c.arg("--sim");
    }
    let status = c.status().map_err(no_cargo)?;
    exit(status.code().unwrap_or(1))
}

fn package(folder: &Path, target: Option<&str>) -> Result<()> {
    let m = packages::manifest(folder)?;
    let mut c = cargo(folder, "build");
    c.args(["--release", "--bin", &m.exec, "--message-format", "json-render-diagnostics"]);
    if let Some(t) = target {
        c.args(["--target", t]);
    }
    let out = c.stderr(Stdio::inherit()).output().map_err(no_cargo)?;
    if !out.status.success() {
        return bad("the build failed");
    }
    let Some(program) = built(&String::from_utf8_lossy(&out.stdout), &m.exec) else {
        return bad(format!("the build made no program called {}", m.exec));
    };
    println!("{}", packages::package(folder, &program, target.map_or(env::consts::ARCH, arch), None)?.display());
    if !target.map_or(cfg!(target_os = "linux"), |t| t.contains("linux")) {
        eprintln!("azulejo: this package has a program for this PC, not for the phone: use --target aarch64-unknown-linux-gnu");
    }
    Ok(())
}

/// Where cargo put the program, from what it printed: the target folder can be anywhere.
fn built(messages: &str, program: &str) -> Option<PathBuf> {
    messages.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["reason"] == "compiler-artifact" && v["target"]["name"] == program)
        .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
        .find(|p| fs::metadata(p).is_ok())
}

/// The processor of a Rust target, as `std::env::consts::ARCH` calls it.
fn arch(target: &str) -> &str {
    match target.split('-').next().unwrap_or(target) {
        "i586" | "i686" => "x86",
        a if a.starts_with("arm") || a.starts_with("thumb") => "arm",
        a if a.starts_with("riscv64") => "riscv64",
        a => a,
    }
}
