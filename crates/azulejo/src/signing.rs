// SPDX-License-Identifier: MIT
//! Signed packages. A `.azl` is a zip with 104 bytes after it: the developer's
//! public key (32), an Ed25519ph signature of the whole zip (64) and "AZLSIG01".
//! The signature is checked before anything reads the zip.

use std::{fs::{self, File}, io::{self, Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}};

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use sha2::{Digest, Sha512};

use crate::{packages::Invalid, paths};

const MAGIC: &[u8; 8] = b"AZLSIG01";
const TAIL: u64 = 32 + 64 + 8;
/// So that a signature made for something else is never one of a package.
const CONTEXT: &[u8] = b"AzulejoOS package 1";
/// The most a package may weigh, before it is unpacked.
const MAX_PACKAGE: u64 = 200 * 1024 * 1024;

type Result<T> = std::result::Result<T, Invalid>;
fn bad<T>(why: impl Into<String>) -> Result<T> { Err(Invalid(why.into())) }

fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn unhex(text: &str) -> Option<[u8; 32]> {
    let t = text.trim();
    if t.len() != 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
    let mut out = [0; 32];
    for (i, o) in out.iter_mut().enumerate() { *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()? }
    Some(out)
}

/// The developer's private key. Only on their computer, never in a project.
pub fn key_file() -> PathBuf {
    std::env::var_os("AZULEJO_KEY").filter(|v| !v.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| paths::start_settings().with_file_name("developer.key"))
}

/// Makes the key, once. Gives its public half and where it is.
pub fn new_key() -> Result<(String, PathBuf)> {
    let file = key_file();
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).map_err(|e| Invalid(format!("no random numbers: {e}")))?;
    let public = hex(SigningKey::from_bytes(&secret).verifying_key().as_bytes());
    if let Some(dir) = file.parent() { fs::create_dir_all(dir)? }
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true); // never over another key: apps signed with it couldn't be updated
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = match o.open(&file) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return bad(format!("there is a key already: {}", file.display())),
        f => f?,
    };
    f.write_all((hex(&secret) + "\n").as_bytes())?;
    f.sync_all()?;
    Ok((public, file))
}

fn developer() -> Result<SigningKey> {
    let file = key_file();
    let text = match fs::read_to_string(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return bad("a package must be signed, and there is no key yet: make one with \"azulejo key\""),
        t => t?,
    };
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file)?.permissions()) & 0o077 != 0 {
        return bad(format!("others can read your key: chmod 600 {}", file.display()));
    }
    unhex(&text).map(|s| SigningKey::from_bytes(&s)).ok_or_else(|| Invalid(format!("not a key: {}", file.display())))
}

/// The public half of the developer's key.
pub fn public_key() -> Result<String> { Ok(hex(developer()?.verifying_key().as_bytes())) }

/// Signs a finished zip, in its place.
pub fn sign(zip: &Path) -> Result<()> {
    let key = developer()?;
    let mut f = fs::OpenOptions::new().read(true).append(true).open(zip)?;
    let mut all = Sha512::new();
    let mut b = [0; 1 << 16];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 { break }
        all.update(&b[..n]);
    }
    let s = key.sign_prehashed(all, Some(CONTEXT)).map_err(|e| Invalid(e.to_string()))?;
    let tail = [key.verifying_key().as_bytes().as_slice(), &s.to_bytes(), MAGIC].concat();
    f.write_all(&tail)?;
    Ok(f.sync_all()?)
}

/// Copies the zip of a signed package into `to` and gives the key it is signed
/// with. What is checked is the copy, so the file can't change in between.
pub(crate) fn verified(azl: &Path, to: &mut File) -> Result<String> {
    const UNSIGNED: &str = "this package isn't signed, so nobody can tell who made it. It was not installed";
    let mut f = File::open(azl)?;
    let size = f.seek(SeekFrom::End(0))?;
    if size <= TAIL { return bad(UNSIGNED) }
    if size > MAX_PACKAGE { return bad("the package is too big") }
    f.seek(SeekFrom::Start(size - TAIL))?;
    let mut tail = [0; TAIL as usize];
    f.read_exact(&mut tail)?;
    if &tail[96..] != MAGIC { return bad(UNSIGNED) }
    f.rewind()?;
    let mut left = f.take(size - TAIL);
    let mut all = Sha512::new();
    let mut b = [0; 1 << 16];
    loop {
        let n = left.read(&mut b)?;
        if n == 0 { break }
        all.update(&b[..n]);
        to.write_all(&b[..n])?;
    }
    let public: [u8; 32] = tail[..32].try_into().unwrap();
    let signature = Signature::from_bytes(tail[32..96].try_into().unwrap());
    let fits = left.limit() == 0 && VerifyingKey::from_bytes(&public).is_ok_and(|k| k.verify_prehashed_strict(all, Some(CONTEXT), &signature).is_ok());
    if !fits { return bad("the signature is wrong: the package was changed after it was made, or is damaged. It was not installed") }
    to.rewind()?;
    Ok(hex(&public))
}

/// Whose app this is. Kept with what the app stored, also after it is removed:
/// otherwise another developer's app with the same id would get that.
fn pin(id: &str) -> PathBuf { paths::data().join("azulejo/keys").join(id) }

pub(crate) fn check_pin(id: &str, key: &str) -> Result<()> {
    let forget = format!("If you trust it, erase the old app and all it stored first: azulejo remove {id} --data");
    match fs::read_to_string(pin(id)) {
        Ok(k) if k.trim() == key => Ok(()),
        Ok(_) => bad(format!("{id} is signed with another key than the one installed before: it may come from someone else. It was not installed.\n{forget}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if paths::apps().join(id).exists() || paths::app_data().join(id).exists() {
                return bad(format!("{id} was installed before without a signature, so nobody can tell if this one is from the same developer. It was not installed.\n{forget}"));
            }
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}
pub(crate) fn set_pin(id: &str, key: &str) -> io::Result<()> { paths::write_atomic(&pin(id), &format!("{key}\n")) }
pub(crate) fn forget_pin(id: &str) -> io::Result<()> {
    match fs::remove_file(pin(id)) { Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e), _ => Ok(()) }
}

/// The key an installed app is signed with.
pub fn key_of(id: &str) -> Option<String> { fs::read_to_string(pin(id)).ok().map(|k| k.trim().into()) }
