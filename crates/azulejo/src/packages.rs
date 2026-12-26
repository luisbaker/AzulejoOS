// SPDX-License-Identifier: MIT
//! App folders and `.azl` packages (a zip of the app, as a .xap was).

use std::{collections::BTreeMap, fmt, fs, io::{self, Read, Write}, path::{Path, PathBuf}};

use serde::{Deserialize, Serialize};

use crate::{lang, paths};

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
    /// The processor the program is for; set when packaging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
}
impl Manifest {
    /// The name in the phone's language.
    pub fn local_name(&self) -> &str {
        lang::pick(&lang::locale(), self.names.keys().map(String::as_str)).map_or(&self.name, |l| &self.names[l])
    }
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
    if !safe(&m.icon) || !folder.join(&m.icon).is_file() {
        bad.push(format!("icon: no such file in the app: {}", m.icon));
    }
    if bad.is_empty() { Ok(m) } else { Err(Invalid(bad.join("\n"))) }
}

/// Makes a package from an app folder and its built program.
pub fn package(folder: &Path, program: &Path, arch: &str, out: Option<&Path>) -> Result<PathBuf> {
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
    z.finish()?;
    Ok(out)
}

fn unpack(azl: &Path, dest: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(fs::File::open(azl)?)?;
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
        let n = io::copy(&mut f.take(left + 1), &mut fs::File::create(to)?)?;
        left = left.checked_sub(n).ok_or_else(|| Invalid("the package is too big".into()))?;
    }
    Ok(())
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

/// Installs a `.azl` for this user.
pub fn install(azl: &Path) -> Result<Manifest> {
    let apps = paths::apps();
    fs::create_dir_all(&apps)?;
    let tmp = tempfile::Builder::new().prefix(".new-").tempdir_in(&apps)?;
    let new = tmp.path().join("app");
    unpack(azl, &new)?;
    let m = manifest(&new)?;
    if m.arch.as_deref() != Some(std::env::consts::ARCH) {
        return Err(Invalid(format!("made for {}, and this is {}", m.arch.as_deref().unwrap_or("no processor"), std::env::consts::ARCH)));
    }
    let program = new.join("bin").join(&m.exec);
    if !program.is_file() {
        return Err(Invalid(format!("the package has no bin/{}", m.exec)));
    }
    #[cfg(unix)]
    fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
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
    paths::write_atomic(&desktop_file(&m.id), &desktop_entry(&m, &dest))?;
    Ok(m)
}

fn desktop_file(id: &str) -> PathBuf { paths::data().join("applications").join(format!("{id}.desktop")) }

/// Uninstalls an app. What it stored is kept.
pub fn remove(id: &str) -> Result<()> {
    let dir = if canonical_id(id) == id { existing_path(id, |key| paths::apps().join(key)) } else { paths::apps().join(id) };
    if !valid_id(id) || !dir.is_dir() {
        return Err(Invalid(format!("not installed: {id}")));
    }
    let installed_id = dir.file_name().and_then(|s| s.to_str()).ok_or_else(|| Invalid("invalid app folder".into()))?;
    fs::remove_dir_all(&dir)?;
    for f in [desktop_file(installed_id), paths::tiles().join(format!("{installed_id}.json"))] {
        match fs::remove_file(f) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

/// Every app, with the user's own copy before the system's.
pub fn installed() -> BTreeMap<String, (Manifest, PathBuf)> {
    let mut found = BTreeMap::new();
    for base in [paths::system_apps(), paths::apps()] {
        for dir in fs::read_dir(base).into_iter().flatten().flatten().map(|d| d.path()) {
            if let Ok(m) = manifest(&dir) {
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
