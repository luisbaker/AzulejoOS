// SPDX-License-Identifier: MIT
//! Local, single-number vCards. Imported cards stay read-only.
use crate::{paths, phone::{contact_files, Contact}};
use std::{fs, io::{self, Write}, path::PathBuf};

pub struct Card {
    contact: Contact,
    path: PathBuf,
}

fn encode(contact: &Contact) -> String {
    let name = contact.name.replace('\\', "\\\\").replace(',', "\\,").replace(';', "\\;");
    format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nN:{name};;;;\r\nTEL:{}\r\nEND:VCARD\r\n", contact.number)
}

pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.chars().any(char::is_control)
}

pub fn valid_number(number: &str) -> bool {
    let digits = number.trim().strip_prefix('+').unwrap_or(number.trim());
    digits.chars().any(|c| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || " ()-.".contains(c))
}

fn checked(name: &str, number: &str) -> io::Result<Contact> {
    if !valid_name(name) || !valid_number(number) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Contact { name: name.trim().into(), number: number.trim().into() })
}

fn local() -> PathBuf { paths::data().join("contacts/azulejo") }

pub fn list() -> Vec<Card> {
    contact_files(&paths::data().join("contacts")).into_iter()
        .map(|(path, contact)| Card { path, contact }).collect()
}

pub fn add(name: &str, number: &str) -> io::Result<()> {
    let contact = checked(name, number)?;
    let dir = local();
    fs::create_dir_all(&dir)?;
    let mut tmp = tempfile::Builder::new().prefix("contact-").tempfile_in(&dir)?;
    tmp.write_all(encode(&contact).as_bytes())?;
    let path = tmp.path().with_extension("vcf");
    tmp.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}

impl Card {
    pub fn contact(&self) -> &Contact { &self.contact }

    // Never overwrite extra fields, multiple numbers or an external edit.
    pub fn editable(&self) -> bool {
        self.path.parent() == Some(local().as_path())
            && self.path.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(b"contact-"))
            && fs::read_to_string(&self.path).is_ok_and(|s| s == encode(&self.contact))
    }

    pub fn update(&self, name: &str, number: &str) -> io::Result<()> {
        if !self.editable() { return Err(io::ErrorKind::PermissionDenied.into()); }
        paths::write_atomic(&self.path, &encode(&checked(name, number)?))
    }

    pub fn remove(&self) -> io::Result<()> {
        if !self.editable() { return Err(io::ErrorKind::PermissionDenied.into()); }
        fs::remove_file(&self.path)
    }
}
