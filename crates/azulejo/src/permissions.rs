// SPDX-License-Identifier: MIT
//! What an app may ask for, and what the owner answered. The list is fixed:
//! an app that declares nothing in its azulejo.json gets nothing.

use std::{collections::BTreeMap, fs, io, path::PathBuf};

use crate::paths;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Permission { Internet, Calls, Texts, Contacts, Calendar, Photos, Files, Camera, Microphone, Position, Notifications, Alarms, Background }
use Permission::*;

impl Permission {
    pub const ALL: [Permission; 13] = [Internet, Calls, Texts, Contacts, Calendar, Photos, Files, Camera, Microphone, Position, Notifications, Alarms, Background];

    /// Its name in azulejo.json.
    pub fn key(self) -> &'static str {
        match self {
            Internet => "internet",
            Calls => "calls",
            Texts => "texts",
            Contacts => "contacts",
            Calendar => "calendar",
            Photos => "photos",
            Files => "files",
            Camera => "camera",
            Microphone => "microphone",
            Position => "position",
            Notifications => "notifications",
            Alarms => "alarms",
            Background => "background",
        }
    }
    pub fn from_key(key: &str) -> Option<Permission> { Self::ALL.into_iter().find(|p| p.key() == key) }

    /// What it means, for `azulejo check` and `azulejo install`.
    pub fn about(self) -> &'static str {
        match self {
            Internet => "use the network, the local one too",
            Calls => "make calls",
            Texts => "send text messages",
            Contacts => "read the names and numbers of the contacts",
            Calendar => "read the calendar",
            Photos => "see the pictures in the folder Pictures",
            Files => "read and change what is in Documents, Downloads, Music, Pictures and Videos",
            Camera => "take pictures and film",
            Microphone => "record sound",
            Position => "know where the phone is",
            Notifications => "show notifications",
            Alarms => "set alarms that wake the phone",
            Background => "go on working when it isn't on the screen",
        }
    }

    /// The owner is asked before the first use. The others are given with the
    /// app, and can be taken back in Settings.
    pub fn sensitive(self) -> bool { !matches!(self, Internet | Notifications | Alarms | Background) }

    /// Whether an installed app can use it already. The rest is declared and
    /// remembered, but nothing answers for it yet.
    pub fn served(self) -> bool { !matches!(self, Calls | Texts | Position | Alarms | Background) }

    /// Part of the sandbox itself, so it is decided when the app starts.
    pub fn at_start(self) -> bool { matches!(self, Internet | Photos | Files | Camera | Microphone) }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State { NotDeclared, Ask, Denied, Allowed }

/// What the owner answered, by app. Read again for every question, so that a
/// change counts at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answers(BTreeMap<String, BTreeMap<String, bool>>);

fn file() -> PathBuf { paths::data().join("azulejo/permissions.json") }

impl Answers {
    /// An error when they are there and can't be read: then nothing is allowed.
    pub fn load() -> io::Result<Answers> {
        match fs::read_to_string(file()) {
            Ok(text) => serde_json::from_str(&text).map(Answers).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Answers::default()),
            Err(e) => Err(e),
        }
    }
    pub fn save(&self) -> io::Result<()> { paths::write_atomic(&file(), &serde_json::to_string(&self.0)?) }

    pub fn state(&self, app: &str, declared: &[Permission], p: Permission) -> State {
        if !declared.contains(&p) { return State::NotDeclared }
        match self.0.get(app).and_then(|a| a.get(p.key())) {
            Some(true) => State::Allowed,
            Some(false) => State::Denied,
            None if p.sensitive() => State::Ask,
            None => State::Allowed,
        }
    }
    pub fn set(&mut self, app: &str, p: Permission, allow: bool) { self.0.entry(app.into()).or_default().insert(p.key().into(), allow); }
    /// As if the app had never asked. Says whether there was something.
    pub fn forget(&mut self, app: &str) -> bool { self.0.remove(app).is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_allowed_that_was_not_declared() {
        let mut a = Answers::default();
        assert!(Permission::ALL.into_iter().all(|p| a.state("a.b", &[], p) == State::NotDeclared));
        a.set("a.b", Contacts, true);
        assert_eq!(a.state("a.b", &[], Contacts), State::NotDeclared, "an old answer isn't enough");
        assert_eq!(a.state("a.b", &[Contacts], Contacts), State::Allowed);
        assert_eq!(a.state("a.c", &[Contacts], Contacts), State::Ask, "it was another app's");
        a.set("a.b", Contacts, false);
        assert_eq!(a.state("a.b", &[Contacts], Contacts), State::Denied);
        assert_eq!(a.state("a.b", &[Internet], Internet), State::Allowed);
        a.set("a.b", Internet, false);
        assert_eq!(a.state("a.b", &[Internet], Internet), State::Denied);
        assert!(a.forget("a.b") && !a.forget("a.b"));
        assert_eq!(a.state("a.b", &[Contacts], Contacts), State::Ask);
    }

    #[test]
    fn keys() {
        for p in Permission::ALL { assert_eq!(Permission::from_key(p.key()), Some(p)) }
        for k in ["", "Internet", "root", "internet "] { assert_eq!(Permission::from_key(k), None) }
    }
}
