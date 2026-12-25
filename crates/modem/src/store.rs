// SPDX-License-Identifier: MIT
//! The messages, on the disk: one private file for each part that came in and
//! for each message sent. A part is safely there before the network hears
//! that it arrived.

use std::{fs::{self, OpenOptions}, io::{self, Write}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

use serde_json::{json, Value};

use crate::sms::{self, Text};

/// How long a long message may miss a part before it's shown without it.
const PART_WAIT: u64 = 24 * 3600;
/// How long it's remembered what became of a sent message.
const SENT_WAIT: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);

/// The whole file or nothing, even if the phone goes off.
pub fn replace(path: &Path, text: &[u8], mode: u32) -> io::Result<()> {
    let new = path.with_extension("new");
    let _ = fs::remove_file(&new);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(&new)?;
    file.write_all(text)?;
    #[cfg(unix)]
    fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(mode))?;
    file.sync_all()?;
    drop(file);
    fs::rename(&new, path)?;
    #[cfg(unix)]
    if let Some(folder) = path.parent() { fs::File::open(folder)?.sync_all()? }
    Ok(())
}

pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs()) }

/// "2026-12-25T10:20:30+00:00"
fn utc(at: u64) -> String {
    let (days, second) = ((at / 86400) as i64 + 719_468, at % 86400);
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    format!("{}-{month:02}-{:02}T{:02}:{:02}:{:02}+00:00", era * 400 + year + (month < 3) as i64, of_year - (153 * m + 2) / 5 + 1, second / 3600, second / 60 % 60, second % 60)
}

/// `text` is missing for a part that can't be read; it's kept all the same.
struct Kept { file: String, sim: u64, at: u64, pdu: String, text: Option<Text> }

pub struct Store { folder: PathBuf, kept: Vec<Kept> }

fn hex(data: &[u8]) -> String { data.iter().map(|b| format!("{b:02x}")).collect() }
fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

impl Store {
    pub fn open(folder: PathBuf) -> io::Result<Store> {
        fs::create_dir_all(&folder)?;
        #[cfg(unix)]
        fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        let mut store = Store { folder, kept: vec![] };
        for entry in fs::read_dir(&store.folder)? {
            let entry = entry?;
            let file = entry.file_name().to_string_lossy().into_owned();
            let old = || entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t > SENT_WAIT);
            if file.ends_with(".out") && old() {
                fs::remove_file(entry.path())?;
                continue;
            }
            let Some(saved) = store.read(&file) else { continue };
            if file.ends_with(".in") {
                let pdu = saved["pdu"].as_str().unwrap_or("").to_string();
                let text = unhex(&pdu).and_then(|p| sms::deliver(&p));
                store.kept.push(Kept { file, sim: saved["sim"].as_u64().unwrap_or(0), at: saved["at"].as_u64().unwrap_or(0), pdu, text });
            } else if file.ends_with(".out") && saved["state"] == "sending" {
                store.write(&file, &json!({ "digest": saved["digest"], "completed": saved["completed"], "state": "unknown",
                    "error": "Delivery uncertain after service restart; check with the recipient" }))?;
            }
        }
        store.kept.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(store)
    }

    fn read(&self, file: &str) -> Option<Value> { serde_json::from_slice(&fs::read(self.folder.join(file)).ok()?).ok() }
    fn write(&self, file: &str, value: &Value) -> io::Result<()> { replace(&self.folder.join(file), value.to_string().as_bytes(), 0o600) }

    /// Only once this says yes may the network hear that it arrived.
    pub fn keep(&mut self, sim: usize, pdu: &[u8]) -> io::Result<()> {
        let hex = hex(pdu);
        // The network sends one again when it didn't hear that.
        if self.kept.iter().any(|k| k.pdu == hex) { return Ok(()) }
        let last = self.kept.last().and_then(|k| k.file.trim_end_matches(".in").parse().ok()).unwrap_or(0u64);
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_micros() as u64);
        let (file, at) = (format!("{:020}.in", time.max(last + 1)), now());
        self.write(&file, &json!({ "sim": sim, "at": at, "pdu": hex }))?;
        self.kept.push(Kept { file, sim: sim as u64, at, pdu: hex, text: sms::deliver(pdu) });
        Ok(())
    }

    /// The parts of each message, in order, for those that may be shown.
    fn messages(&self, now: u64) -> Vec<Vec<&Kept>> {
        let mut out: Vec<Vec<&Kept>> = vec![];
        let part = |k: &Kept| k.text.as_ref().and_then(|t| t.part);
        for k in self.kept.iter().filter(|k| k.text.is_some()) {
            let same = part(k).and_then(|p| out.iter_mut().find(|m| part(m[0]).is_some_and(|q| (q.reference, q.total) == (p.reference, p.total))
                && m[0].sim == k.sim && m[0].text.as_ref().map(|t| &t.number) == k.text.as_ref().map(|t| &t.number)
                && k.at < m[0].at + PART_WAIT && m.iter().all(|o| part(o) != Some(p))));
            match same { Some(m) => m.push(k), None => out.push(vec![k]) }
        }
        for m in &mut out { m.sort_by_key(|k| part(k).map(|p| p.number)) }
        out.retain(|m| part(m[0]).is_none_or(|p| m.len() == p.total as usize || m.iter().all(|k| now >= k.at + PART_WAIT)));
        out
    }

    /// Of a long message, its first part to come.
    fn id(parts: &[&Kept]) -> String { format!("sit:{}", parts.iter().map(|k| k.file.trim_end_matches(".in")).min().unwrap_or("")) }

    pub fn ids(&self, now: u64) -> Vec<String> { self.messages(now).iter().map(|m| Store::id(m)).collect() }

    pub fn list(&self, now: u64) -> Vec<Value> {
        self.messages(now).iter().filter_map(|m| {
            let texts: Vec<&Text> = m.iter().filter_map(|k| k.text.as_ref()).collect();
            let first = texts.first()?;
            Some(json!({
                "id": Store::id(m), "number": first.number, "sim": m[0].sim, "state": "received",
                "text": texts.iter().map(|t| t.text.as_str()).collect::<String>(),
                "timestamp": first.time.clone().unwrap_or_else(|| utc(m[0].at)),
                "data": texts.iter().map(|t| hex(&t.data)).collect::<String>(),
            }))
        }).collect()
    }

    pub fn delete(&mut self, id: &str, now: u64) -> io::Result<()> {
        let files: Vec<String> = self.messages(now).iter().filter(|m| Store::id(m) == id).flat_map(|m| m.iter().map(|k| k.file.clone())).collect();
        for file in files {
            fs::remove_file(self.folder.join(&file))?;
            self.kept.retain(|k| k.file != file);
        }
        Ok(())
    }

    /// What became of a message, by the number its sender gave it.
    pub fn sent(&self, key: &str) -> Option<Value> { self.read(&format!("{key}.out")) }
    pub fn save_sent(&self, key: &str, value: &Value) -> io::Result<()> { self.write(&format!("{key}.out"), value) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_outlives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let open = || Store::open(folder.path().join("texts")).unwrap();
        let (long, short) = ("Olá, ".repeat(60), "Até já");
        let mut store = open();
        let parts = sms::arriving("+12025550123", &long);
        assert!(parts.len() > 1);
        // The last first, one of them twice, and another message between.
        for part in parts.iter().rev().take(parts.len() - 1) { store.keep(1, part).unwrap() }
        store.keep(1, &parts[1]).unwrap();
        store.keep(0, &sms::arriving("+12025550199", short)[0]).unwrap();
        assert_eq!(store.list(now()).len(), 1, "the long one isn't whole yet");
        let mut store = { drop(store); open() };
        store.keep(1, &parts[0]).unwrap();
        let list = store.list(now());
        assert_eq!((list[0]["text"].as_str(), list[0]["sim"].as_u64(), list[1]["text"].as_str()), (Some(long.as_str()), Some(1), Some(short)));
        assert_eq!(list[0]["timestamp"], "2026-12-25T10:20:30+01:00");
        let ids = store.ids(now());
        assert_eq!(ids, [list[0]["id"].as_str().unwrap(), list[1]["id"].as_str().unwrap()]);
        store.delete(&ids[0], now()).unwrap();
        store.delete("sit:../../x", now()).unwrap();
        assert_eq!((store.ids(now()), open().ids(now())), (vec![ids[1].clone()], vec![ids[1].clone()]));
    }

    #[test]
    fn nothing_is_lost() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path().into()).unwrap();
        let parts = sms::arriving("+12025550123", &"ab".repeat(100));
        store.keep(0, &parts[1]).unwrap();
        assert!(store.list(now()).is_empty());
        assert_eq!(store.list(now() + PART_WAIT)[0]["text"].as_str().unwrap().len(), 47, "what came is shown after a day");
        // One that can't be read stays on the disk.
        store.keep(0, &[1, 2, 3]).unwrap();
        assert_eq!((store.list(now()).len(), fs::read_dir(folder.path()).unwrap().count()), (0, 2));
    }

    #[test]
    fn a_message_being_sent_when_it_stopped() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().into()).unwrap();
        store.save_sent("a", &json!({ "state": "sending", "digest": 5, "completed": 1 })).unwrap();
        store.save_sent("b", &json!({ "state": "sent" })).unwrap();
        let store = Store::open(folder.path().into()).unwrap();
        assert_eq!((&store.sent("a").unwrap()["state"], &store.sent("b").unwrap()["state"], store.sent("c")), (&json!("unknown"), &json!("sent"), None));
    }

    #[test]
    fn dates() {
        assert_eq!([utc(0), utc(951_782_400), utc(1_798_194_030)], ["1970-01-01T00:00:00+00:00", "2000-02-29T00:00:00+00:00", "2026-12-25T10:20:30+00:00"]);
    }
}
