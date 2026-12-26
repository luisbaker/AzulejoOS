// SPDX-License-Identifier: MIT
//! App folders and `.azl` packages (a signed zip of the app).

use std::{collections::BTreeMap, fmt, fs, io::{self, Read, Write}, path::{Path, PathBuf}};

use serde::{Deserialize, Serialize};

use crate::{broker, lang, paths, permissions::{Answers, Permission}, signing};

const MAX_FILES: usize = 2000;
const MAX_BYTES: u64 = 200 * 1024 * 1024;

const BUILT_INS: &[(&str, &str)] = &[
    ("azulejo.telefone", "azulejo.phone"),
    ("azulejo.mensagens", "azulejo.messages"),
    ("azulejo.notas", "azulejo.notes"),
    ("azulejo.fotos", "azulejo.photos"),
    ("azulejo.ficheiros", "azulejo.files"),
    ("azulejo.contactos", "azulejo.contacts"),
];

/// Resolve old launcher requests without changing third-party IDs.
pub fn canonical_id(id: &str) -> &str {
    BUILT_INS.iter().find(|(old, _)| *old == id).map_or(id, |&(_, new)| new)
}

/// Keep existing files in place so an older system can still read them.
pub(crate) fn existing_path(id: &str, path: impl Fn(&str) -> PathBuf) -> PathBuf {
    let id = canonical_id(id);
    let current = path(id);
    if !matches!(current.try_exists(), Ok(false)) { return current }
    if let Some(&(old, _)) = BUILT_INS.iter().find(|(_, new)| *new == id) {
        let previous = path(old);
        if previous.exists() { return previous }
    }
    current
}

#[derive(Debug)]
pub struct Invalid(pub String);
impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for Invalid {}
impl From<io::Error> for Invalid { fn from(e: io::Error) -> Self { Invalid(e.to_string()) } }
impl From<zip::result::ZipError> for Invalid { fn from(e: zip::result::ZipError) -> Self { Invalid(e.to_string()) } }
type Result<T> = std::result::Result<T, Invalid>;

/// `azulejo.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    /// The name in other languages: { "pt": "Telefone" }.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    pub version: String,
    /// The program, under `bin/` once packaged.
    pub exec: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    /// What it may ask for: see `permissions::Permission`. None: nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    /// The processor the program is for; set when packaging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
}
impl Manifest {
    /// The name in the phone's language.
    pub fn local_name(&self) -> &str {
        lang::pick(&lang::locale(), self.names.keys().map(String::as_str)).map_or(&self.name, |l| &self.names[l])
    }
    pub fn permissions(&self) -> Vec<Permission> { self.permissions.iter().filter_map(|k| Permission::from_key(k)).collect() }
}
fn default_icon() -> String { "icon.svg".into() }

pub fn valid_id(id: &str) -> bool {
    let word = |w: &str, extra: &str| {
        w.starts_with(|c: char| c.is_ascii_lowercase())
            && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || extra.contains(c))
    };
    let mut parts = id.split('.');
    parts.next().is_some_and(|w| word(w, "")) && id.contains('.') && parts.all(|w| word(w, "_"))
}

/// A path that stays inside the app.
fn safe(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\\', ':', '\0']) && !name.starts_with('/') && name.split('/').all(|p| p != "..")
}

/// The app's azulejo.json, checked. The error lists every problem.
pub fn manifest(folder: &Path) -> Result<Manifest> {
    let text = fs::read_to_string(folder.join("azulejo.json")).map_err(|e| Invalid(format!("azulejo.json: {e}")))?;
    let m: Manifest = serde_json::from_str(&text).map_err(|e| Invalid(format!("azulejo.json: {e}")))?;
    let mut bad = Vec::new();
    if !valid_id(&m.id) {
        bad.push("id: lower-case words with dots, such as \"org.example.notes\"".to_string());
    }
    for (key, v) in [("name", &m.name), ("version", &m.version)] {
        // One line: both go into a desktop entry or a file name.
        if v.trim().is_empty() || v.chars().any(char::is_control) || (key == "version" && v.contains(['/', '\\', ':'])) {
            bad.push(format!("{key}: missing, or not one line of plain text"));
        }
    }
    for (l, v) in &m.names {
        if l.is_empty() || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '@') || v.trim().is_empty() || v.chars().any(char::is_control) {
            bad.push(format!("names: {l:?} is not a language such as \"pt\" with one line of text"));
        }
    }
    if m.exec.is_empty() || !m.exec.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bad.push("exec: the program's name: letters, digits, - and _".into());
    }
    for (i, k) in m.permissions.iter().enumerate() {
        if Permission::from_key(k).is_none() {
            bad.push(format!("permissions: {k:?} is not one of {}", Permission::ALL.map(Permission::key).join(", ")));
        } else if m.permissions[..i].contains(k) {
            bad.push(format!("permissions: {k:?} is there twice"));
        }
    }
    if !safe(&m.icon) || !folder.join(&m.icon).is_file() {
        bad.push(format!("icon: no such file in the app: {}", m.icon));
    }
    if bad.is_empty() { Ok(m) } else { Err(Invalid(bad.join("\n"))) }
}

/// The system's own ids. Nothing that is installed may have one: it would get
/// what a built-in app stored, and take its place.
fn reserved(id: &str) -> bool { id == "azulejo" || id.starts_with("azulejo.") }

/// Built-in apps that run inside `azulejo-sandbox`.
const SANDBOXED_BUILT_INS: &[&str] = &["azulejo.browser"];

/// Whether the app in this folder came with the system. Every other one runs
/// in the sandbox, or not at all.
pub fn built_in(folder: &Path) -> bool { folder.starts_with(paths::system_apps()) && !folder.starts_with(paths::apps()) }

/// How `azulejo-sandbox` ends when it started nothing.
pub const NOT_STARTED: i32 = 70;

/// How an app is started: a built-in one by itself (unless it runs in the
/// sandbox), any other by `azulejo-sandbox`, which starts nothing when it can't
/// close the app in.
pub fn command(id: &str, m: &Manifest, folder: &Path) -> std::process::Command {
    let id = canonical_id(id);
    if built_in(folder) && !SANDBOXED_BUILT_INS.contains(&id) {
        return std::process::Command::new(folder.join("bin").join(&m.exec))
    }
    let mut c = std::process::Command::new("azulejo-sandbox");
    c.arg(id);
    c
}

/// An app the owner installed.
pub fn outside(id: &str) -> Option<(Manifest, PathBuf)> {
    if !valid_id(id) || reserved(id) { return None }
    let dir = paths::apps().join(id);
    manifest(&dir).ok().filter(|m| m.id == id).map(|m| (m, dir))
}

/// An app that runs inside `azulejo-sandbox`: any app the owner installed, or a
/// built-in app that is sandboxed. Built-in IDs are loaded only from the system
/// apps folder so an installed app can never take their place.
pub fn sandboxed(id: &str) -> Option<(Manifest, PathBuf)> {
    let id = canonical_id(id);
    if !valid_id(id) { return None }
    if SANDBOXED_BUILT_INS.contains(&id) {
        return fs::read_dir(paths::system_apps()).into_iter().flatten().flatten()
            .map(|d| d.path())
            .find_map(|dir| manifest(&dir).ok().filter(|m| m.id == id).map(|m| (m, dir)));
    }
    outside(id)
}

/// Makes a signed package from an app folder and its built program.
pub fn package(folder: &Path, program: &Path, arch: &str, out: Option<&Path>) -> Result<PathBuf> {
    signing::public_key()?; // before the work
    let mut m = manifest(folder)?;
    m.arch = Some(arch.into());
    let out = out.map(Path::to_path_buf).unwrap_or_else(|| format!("{}-{}-{arch}.azl", m.id, m.version).into());
    let mut z = zip::ZipWriter::new(fs::File::create(&out)?);
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file("azulejo.json", plain)?;
    z.write_all(serde_json::to_string_pretty(&m).unwrap().as_bytes())?;
    z.start_file(m.icon.as_str(), plain)?;
    z.write_all(&fs::read(folder.join(&m.icon))?)?;
    z.start_file(format!("bin/{}", m.exec), plain.unix_permissions(0o755))?;
    z.write_all(&fs::read(program)?)?;
    z.finish()?.sync_all()?;
    signing::sign(&out)?;
    Ok(out)
}

fn unpack(azl: fs::File, dest: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(azl)?;
    if z.len() > MAX_FILES {
        return Err(Invalid("the package has too many files".into()));
    }
    let mut left = MAX_BYTES;
    for i in 0..z.len() {
        let f = z.by_index(i)?;
        let name = f.name()?.to_string();
        if !safe(&name) || f.is_symlink() {
            return Err(Invalid(format!("unsafe path in the package: {name}")));
        }
        let to = dest.join(&name);
        if f.is_dir() {
            fs::create_dir_all(to)?;
            continue;
        }
        fs::create_dir_all(to.parent().unwrap())?;
        // Counted while unpacking: the sizes a zip claims can't be trusted.
        let n = io::copy(&mut f.take(left + 1), &mut fs::File::create_new(to)?)?;
        left = left.checked_sub(n).ok_or_else(|| Invalid("the package is too big".into()))?;
    }
    Ok(())
}

/// The desktop entry of an installed app: it never names the program itself.
pub fn outside_entry(m: &Manifest, folder: &Path) -> String {
    desktop_entry(m, folder).lines().map(|l| if l.starts_with("Exec=") { format!("Exec=azulejo-sandbox {}\n", m.id) } else { format!("{l}\n") }).collect()
}

pub fn desktop_entry(m: &Manifest, folder: &Path) -> String {
    let dir = folder.to_string_lossy().replace('\\', "/");
    // Quoted as the desktop entry format asks, so any folder name works.
    let exec: String = format!("{dir}/bin/{}", m.exec).chars().flat_map(|c| match c {
        '"' | '`' | '$' => vec!['\\', '\\', c],
        '%' => vec!['%', '%'],
        c => vec![c],
    }).collect();
    let line = |v: &str| v.trim().replace('\\', "\\\\");
    let names: String = m.names.iter().map(|(l, v)| format!("Name[{l}]={}\n", line(v))).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName={}\n{names}Exec=\"{exec}\"\nIcon={dir}/{}\nStartupWMClass={}\nTerminal=false\nCategories=Utility;\n",
        line(&m.name), m.icon, m.id
    )
}

/// Installs a `.azl` for this user, once its signature is right.
pub fn install(azl: &Path) -> Result<Manifest> {
    let apps = paths::apps();
    fs::create_dir_all(&apps)?;
    let tmp = tempfile::Builder::new().prefix(".new-").tempdir_in(&apps)?;
    let new = tmp.path().join("app");
    let mut zip = tempfile::tempfile_in(&apps)?;
    let key = signing::verified(azl, &mut zip)?;
    unpack(zip, &new)?;
    let m = manifest(&new)?;
    if reserved(&m.id) {
        return Err(Invalid(format!("{}: ids that start with \"azulejo.\" are the system's own", m.id)));
    }
    signing::check_pin(&m.id, &key)?;
    if m.arch.as_deref() != Some(std::env::consts::ARCH) {
        return Err(Invalid(format!("made for {}, and this is {}", m.arch.as_deref().unwrap_or("no processor"), std::env::consts::ARCH)));
    }
    let program = new.join("bin").join(&m.exec);
    if !program.is_file() {
        return Err(Invalid(format!("the package has no bin/{}", m.exec)));
    }
    #[cfg(unix)]
    fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    broker::stop(&m.id)?; // what runs is the old one, with what that was allowed
    // Before the app is there, so that it is never there without its key.
    signing::set_pin(&m.id, &key)?;
    let (dest, old) = (apps.join(&m.id), tmp.path().join("old"));
    if dest.exists() {
        fs::rename(&dest, &old)?;
    }
    if let Err(e) = fs::rename(&new, &dest) {
        if old.exists() {
            fs::rename(&old, &dest)?;
        }
        return Err(e.into());
    }
    paths::write_atomic(&desktop_file(&m.id), &outside_entry(&m, &dest))?;
    Ok(m)
}

fn desktop_file(id: &str) -> PathBuf { paths::data().join("applications").join(format!("{id}.desktop")) }

/// Uninstalls an app and forgets what it was allowed. What it stored is kept,
/// with the key it was signed with.
pub fn remove(id: &str) -> Result<()> {
    let dir = if canonical_id(id) == id { existing_path(id, |key| paths::apps().join(key)) } else { paths::apps().join(id) };
    if !valid_id(id) || !dir.is_dir() {
        return Err(Invalid(format!("not installed: {id}")));
    }
    let installed_id = dir.file_name().and_then(|s| s.to_str()).ok_or_else(|| Invalid("invalid app folder".into()))?;
    if canonical_id(installed_id) == installed_id { broker::stop(installed_id)? }
    let mut answers = Answers::load().unwrap_or_default();
    if answers.forget(installed_id) { answers.save()? }
    fs::remove_dir_all(&dir)?;
    for f in [desktop_file(installed_id), paths::tiles().join(format!("{installed_id}.json"))] {
        match fs::remove_file(f) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

/// Erases what an app stored, and whose it was. The app must be gone.
pub fn erase_data(id: &str) -> Result<()> {
    if !valid_id(id) || reserved(id) || paths::apps().join(id).exists() {
        return Err(Invalid(format!("not a removed app: {id}")));
    }
    match fs::remove_dir_all(paths::app_data().join(id)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    Ok(signing::forget_pin(id)?)
}

/// Every app. One the owner installed never takes the place of the system's.
pub fn installed() -> BTreeMap<String, (Manifest, PathBuf)> {
    let mut found = BTreeMap::new();
    for (base, own) in [(paths::system_apps(), false), (paths::apps(), true)] {
        for dir in fs::read_dir(base).into_iter().flatten().flatten().map(|d| d.path()) {
            if let Ok(m) = manifest(&dir) {
                if own && (reserved(&m.id) || dir.file_name().is_none_or(|n| n != m.id.as_str()) || found.contains_key(&m.id)) { continue }
                let id = canonical_id(&m.id).to_owned();
                if m.id == id {
                    found.insert(id, (m, dir));
                } else {
                    found.entry(id).or_insert((m, dir));
                }
            }
        }
    }
    found
}
