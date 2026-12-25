// SPDX-License-Identifier: MIT
//! The start screen, with the lock over it.

use std::{cell::RefCell, collections::HashMap, fs, io::{self, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio}, rc::Rc, thread, time::Duration};

use azulejo::{packages, paths, tr};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

pub const ID: &str = "azulejo.start";
const LANGUAGES: [&str; 2] = ["en_US.UTF-8", "pt_PT.UTF-8"];

fn language_file() -> PathBuf { paths::start_settings().with_file_name("language") }
/// The language picked in the settings.
pub fn chosen_language() -> Option<String> {
    let l = fs::read_to_string(language_file()).ok()?;
    LANGUAGES.into_iter().find(|k| *k == l.trim()).map(String::from)
}

#[cfg(unix)]
fn socket() -> PathBuf { PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("azulejo-shell") }

#[cfg(unix)]
pub fn tell(word: &str) -> io::Result<()> {
    std::os::unix::net::UnixDatagram::unbound()?.send_to(word.as_bytes(), socket()).map(|_| ())
}
#[cfg(not(unix))]
pub fn tell(_: &str) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }

/// Does what `azulejo-shell home` and `azulejo-shell lock` ask.
#[cfg(unix)]
pub fn hear(ui: &MainWindow) -> io::Result<()> {
    let _ = fs::remove_file(socket());
    let s = std::os::unix::net::UnixDatagram::bind(socket())?;
    let weak = ui.as_weak();
    thread::spawn(move || {
        let mut b = [0; 16];
        while let Ok(n) = s.recv(&mut b) {
            let word = String::from_utf8_lossy(&b[..n]).into_owned();
            let _ = weak.upgrade_in_event_loop(move |ui| show(&ui, &word));
        }
    });
    Ok(())
}
#[cfg(not(unix))]
pub fn hear(_: &MainWindow) -> io::Result<()> { Ok(()) }

pub fn show(ui: &MainWindow, word: &str) {
    if word == "lock" {
        ui.set_pin("".into());
        ui.set_wrong(false);
        ui.set_asking(false);
        ui.set_locked(true);
    } else {
        ui.set_page(0);
    }
    focus(ID);
}

fn focus(id: &str) -> bool {
    Command::new("wlrctl").args(["toplevel", "focus", &format!("app_id:{id}")]).stdin(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Asks the system whether this is the owner's PIN. Anything unclear is a no.
fn right_pin(pin: &str) -> bool {
    let helper = std::env::var("AZULEJO_PIN_CHECK").unwrap_or_else(|_| "/usr/bin/unix_chkpwd".into());
    let run = || -> io::Result<bool> {
        let mut c = Command::new(helper).args([std::env::var("USER").unwrap_or_default().as_str(), "nonull"])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        c.stdin.take().unwrap().write_all(&[pin.as_bytes(), b"\0"].concat())?;
        Ok(c.wait()?.success())
    };
    run().unwrap_or(false)
}

fn battery() -> String {
    let read = |d: &Path, f: &str| fs::read_to_string(d.join(f)).unwrap_or_default().trim().to_string();
    for d in fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().map(|d| d.path()) {
        let level = read(&d, "capacity");
        if read(&d, "type") == "Battery" && !level.is_empty() {
            let charging = if read(&d, "status") == "Charging" { format!("{}  ", tr("Charging")) } else { String::new() };
            return format!("{charging}{level}%");
        }
    }
    String::new()
}

/// "Friday, 25 December", in the phone's language.
fn date() -> String {
    const DAYS: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
    const MONTHS: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
    use chrono::Datelike;
    let now = chrono::Local::now();
    if azulejo::lang::locale().starts_with("pt") {
        format!("{}, {} de {}", DAYS[now.weekday().num_days_from_monday() as usize], now.day(), MONTHS[now.month0() as usize])
    } else {
        now.format("%A, %-d %B").to_string()
    }
}

/// The apps as tiles, with what each one's live tile says.
fn tiles(icons: &mut HashMap<PathBuf, slint::Image>) -> Vec<TileData> {
    let order = ["azulejo.telefone", "azulejo.mensagens", "azulejo.notas"];
    let mut apps: Vec<_> = packages::installed().into_iter().collect();
    apps.sort_by_key(|(id, _)| (order.iter().position(|o| o == id).unwrap_or(order.len()), id.clone()));
    apps.into_iter().map(|(id, (m, dir))| {
        let live: serde_json::Value = fs::read_to_string(paths::tiles().join(format!("{id}.json"))).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let text = |k: &str| live[k].as_str().unwrap_or("").into();
        let icon = dir.join(&m.icon);
        TileData {
            name: m.local_name().into(),
            icon: icons.entry(icon.clone()).or_insert_with(|| slint::Image::load_from_path(&icon).unwrap_or_default()).clone(),
            count: live["count"].as_i64().unwrap_or(0).clamp(0, 999) as i32,
            title: text("title"), body: text("body"),
            id: id.into(),
        }
    }).collect()
}

/// Opens an app, or shows it again when it's still open.
fn launch(id: &str, open: &mut HashMap<String, Child>) -> io::Result<()> {
    if let Some(c) = open.get_mut(id) {
        if c.try_wait()?.is_none() && focus(id) {
            return Ok(());
        }
    }
    let (m, dir) = packages::installed().remove(id).ok_or(io::ErrorKind::NotFound)?;
    if let Some(mut old) = open.insert(id.into(), Command::new(dir.join("bin").join(&m.exec)).stdin(Stdio::null()).spawn()?) {
        let _ = old.kill();
        let _ = old.wait();
    }
    Ok(())
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);
    let release = fs::read_to_string("/usr/lib/os-release").unwrap_or_default();
    ui.set_version(release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("AzulejoOS").trim_matches('"').into());
    ui.set_language(azulejo::lang::locale().starts_with("pt") as i32);

    let refresh = {
        let (weak, icons, last) = (ui.as_weak(), RefCell::new(HashMap::new()), RefCell::new(Vec::new()));
        Rc::new(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_time(chrono::Local::now().format("%H:%M").to_string().into());
            ui.set_date(date().into());
            ui.set_status(battery().into());
            let now = tiles(&mut icons.borrow_mut());
            // Only when something changed, so the tiles aren't drawn again.
            if *last.borrow() != now {
                ui.set_tiles(azulejo::list(now.clone()));
                *last.borrow_mut() = now;
            }
        })
    };
    refresh();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(2), { let r = refresh.clone(); move || r() });

    ui.on_launch({
        let (weak, running) = (ui.as_weak(), RefCell::new(HashMap::new()));
        move |id| {
            let _keep = &timer; // the clock runs as long as the window
            if let Err(e) = launch(&id, &mut running.borrow_mut()) {
                eprintln!("azulejo-shell: {id}: {e}");
                weak.unwrap().global::<App>().invoke_say(tr("The app didn't open").into());
            }
        }
    });
    ui.on_try({
        let weak = ui.as_weak();
        move |pin| {
            let (ui, back) = (weak.unwrap(), weak.clone());
            ui.set_checking(true);
            ui.set_wrong(false);
            let pin = pin.to_string();
            thread::spawn(move || {
                let right = right_pin(&pin);
                if !right { thread::sleep(Duration::from_secs(1)) } // slows guessing
                let _ = back.upgrade_in_event_loop(move |ui| {
                    ui.set_checking(false);
                    ui.set_pin("".into());
                    ui.set_wrong(!right);
                    if right {
                        ui.set_asking(false);
                        ui.set_locked(false);
                    }
                });
            });
        }
    });
    ui.on_colour({
        let weak = ui.as_weak();
        move |c| {
            let file = paths::start_settings();
            let mut v: serde_json::Value = fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
            v["accent"] = format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue()).into();
            if let Err(e) = paths::write_atomic(&file, &v.to_string()) { eprintln!("azulejo-shell: {e}") }
            weak.unwrap().global::<Theme>().set_accent(c.into());
        }
    });
    ui.on_speak({
        let (weak, refresh) = (ui.as_weak(), refresh.clone());
        move |i| {
            let (ui, l) = (weak.unwrap(), LANGUAGES[(i as usize).min(LANGUAGES.len() - 1)]);
            if let Err(e) = paths::write_atomic(&language_file(), l) { eprintln!("azulejo-shell: {e}") }
            std::env::set_var("LANG", l); // for the apps opened from now on
            azulejo::lang::set(l);
            azulejo::prepare!(ui);
            ui.set_language(i);
            refresh();
        }
    });
    ui.on_power(|what| {
        if let Err(e) = Command::new("systemctl").arg(what.as_str()).status() { eprintln!("azulejo-shell: {e}") }
    });
    Ok(ui)
}
