// SPDX-License-Identifier: MIT
use std::{env, ffi::OsString, fs, path::{Path, PathBuf}, process::{exit, Command, Stdio}};

use azulejo::{broker, packages::{self, Invalid, Manifest}, permissions::{Answers, Permission, State}, signing};

const HELP: &str = "\
azulejo: make, try, package and install apps.

  azulejo new FOLDER ID [NAME]   a new app, such as: new notes org.example.notes
  azulejo check FOLDER           look for problems in its azulejo.json, and
                                 say what it may ask for
  azulejo run APP [--sim]        run a folder or an installed app; --sim
                                 pretends to have a modem (always so on a PC)
  azulejo key                    make the key your packages are signed with
  azulejo package FOLDER [--target T] [--program FILE]
                                 build it and make a signed ID-VERSION-ARCH.azl;
                                 T is a Rust target, such as
                                 aarch64-unknown-linux-gnu; FILE is a program
                                 that is built already
  azulejo install FILE.azl       install it for this user, if its signature is
                                 right and the key is the one it had before
  azulejo remove ID [--data]     uninstall it; what it stored is kept, unless
                                 you say --data
  azulejo permissions ID [PERMISSION on|off]
                                 what an installed app may do; or change it
  azulejo list                   installed apps
  azulejo desktop FOLDER PLACE   the desktop entry of an app kept in PLACE

An installed app runs in a sandbox, with only what it declares in azulejo.json
and you allow. `run FOLDER` runs your own code as you, without one.";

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
    let data = cmd == "remove" && take(&mut args, "--data");
    let program = if cmd == "package" { take_value(&mut args, "--program") } else { Ok(None) };
    let target = if cmd == "package" { take_value(&mut args, "--target") } else { Ok(None) };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match (cmd.as_str(), args.as_slice(), target.and_then(|t| Ok((t, program?)))) {
        _ if args.iter().any(|a| a.starts_with('-')) => usage(),
        ("new", [folder, id], _) => new(Path::new(folder), id, None),
        ("new", [folder, id, name], _) => new(Path::new(folder), id, Some(name)),
        ("check", [folder], _) => packages::manifest(Path::new(folder)).map(|m| {
            println!("ok: {}", m.id);
            wants(&m);
        }),
        ("key", [], _) => signing::new_key().map(|(public, file)| {
            println!("{public}");
            eprintln!("Your key is in {}. Keep a copy somewhere safe and show it to nobody:\nwithout it you can't update your apps, and whoever has it can.", file.display());
        }),
        ("run", [app], _) => run(app, sim),
        ("package", [folder], Ok((target, program))) => package(Path::new(folder), target.as_deref(), program.as_deref()),
        ("install", [file], _) => packages::install(Path::new(file)).map(|m| {
            println!("installed {} {}", m.name, m.version);
            wants(&m);
        }),
        ("remove", [id], _) => remove(id, data).map(|()| println!("removed {id}")),
        ("permissions", [id], _) => permissions(id),
        ("permissions", [id, what, to @ ("on" | "off")], _) => permit(id, what, *to == "on"),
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

/// On the side, as programs read the answer.
fn wants(m: &Manifest) {
    if m.permissions.is_empty() { return eprintln!("It declares no permissions, so it gets none.") }
    eprintln!("It declares:");
    for p in m.permissions() {
        let note = if !p.served() { " (not possible for installed apps yet)" } else if p.sensitive() { " (the owner is asked)" } else { "" };
        eprintln!("  {:14} to {}{note}", p.key(), p.about());
    }
}

fn permissions(id: &str) -> Result<()> {
    let Some((m, _)) = packages::sandboxed(id) else { return bad(format!("not a sandboxed app: {id}")) };
    let answers = Answers::load()?;
    for p in m.permissions() {
        println!("{}\t{}", p.key(), match answers.state(id, &m.permissions(), p) { State::Allowed => "on", State::Ask => "asks", _ => "off" });
    }
    Ok(())
}

/// Through the service, so that it counts at once.
fn permit(id: &str, what: &str, allow: bool) -> Result<()> {
    let Some((m, _)) = packages::sandboxed(id) else { return bad(format!("not a sandboxed app: {id}")) };
    match Permission::from_key(what) {
        Some(p) if m.permissions().contains(&p) => {}
        _ => return bad(format!("{id} doesn't declare {what:?}")),
    }
    broker::owner(&serde_json::json!({ "action": "set", "app": id, "permission": what, "allow": allow })).map(drop)
        .map_err(|e| Invalid(format!("the permission service didn't do it: {e}")))
}

fn remove(id: &str, data: bool) -> Result<()> {
    if !data { return packages::remove(id) }
    if packages::outside(id).is_some() { packages::remove(id)? }
    packages::erase_data(id)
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
    let m = Manifest { id: id.into(), name: name.clone(), names: Default::default(), version: "0.1.0".into(), exec: program.clone(), icon: "icon.svg".into(), permissions: vec![], arch: None };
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
        (".gitignore", "/target/\n*.azl\n*.key\n".into()),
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
        packages::command(packages::canonical_id(app), &m, &dir)
    } else {
        return bad(format!("no such app: {app}"));
    };
    if sim {
        c.arg("--sim");
    }
    let status = c.status().map_err(|e| if folder.is_dir() { no_cargo(e) } else { Invalid(format!("{app} can't be started: {}: {e}", c.get_program().to_string_lossy())) })?;
    exit(status.code().unwrap_or(1))
}

fn package(folder: &Path, target: Option<&str>, program: Option<&str>) -> Result<()> {
    signing::public_key()?; // before the build
    let m = packages::manifest(folder)?;
    if let Some(p) = program {
        println!("{}", packages::package(folder, Path::new(p), target.map_or(env::consts::ARCH, arch), None)?.display());
        return Ok(());
    }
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
