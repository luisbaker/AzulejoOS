// SPDX-License-Identifier: MIT
//! The phone's storage: where our space is, what is on it, and installing.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Chain, Cursor, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use sha2::{Digest, Sha256};

use crate::gpt::{Slot, Table};

/// The label of the base's system images, checked before anything is erased.
const LABEL: &[u8] = b"omamobile-root";
/// ext4's superblock is inside this much of the start of a system.
const HEAD: usize = 4096;

/// Where to look: `/` on the phone, a folder in tests.
#[derive(Clone)]
pub struct Phone { pub root: PathBuf }

pub struct Disk { pub path: PathBuf, pub bytes: u64, pub read_only: bool }

/// What an install needs to know first.
pub struct Incoming<R: Read> { body: Chain<Cursor<Vec<u8>>, Body<R>>, head: Vec<u8>, pub bytes: u64, hash: Arc<Mutex<Sha256>>, count: Arc<Mutex<u64>> }

enum Body<R: Read> { Plain(Hashing<R>), Zstd(Box<ruzstd::decoding::StreamingDecoder<Chain<Cursor<Vec<u8>>, Hashing<R>>, ruzstd::decoding::FrameDecoder>>) }
impl<R: Read> Read for Body<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { match self { Body::Plain(r) => r.read(b), Body::Zstd(r) => r.read(b) } }
}

/// Hashes and counts what comes from the computer.
struct Hashing<R> { from: R, hash: Arc<Mutex<Sha256>>, count: Arc<Mutex<u64>> }
impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.from.read(b)?;
        self.hash.lock().unwrap().update(&b[..n]);
        *self.count.lock().unwrap() += n as u64;
        Ok(n)
    }
}

fn wrong(why: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, why.into()) }

fn read_up_to(r: &mut impl Read, n: usize) -> io::Result<Vec<u8>> {
    let mut v = Vec::with_capacity(n);
    r.take(n as u64).read_to_end(&mut v)?;
    Ok(v)
}

impl<R: Read> Incoming<R> {
    /// Reads just the start, and refuses anything but a system image.
    pub fn open(from: R) -> io::Result<Self> {
        let (hash, count) = (Arc::new(Mutex::new(Sha256::new())), Arc::new(Mutex::new(0)));
        let mut from = Hashing { from, hash: hash.clone(), count: count.clone() };
        let magic = read_up_to(&mut from, 4)?;
        let (mut body, mut head) = if magic == [0x28, 0xb5, 0x2f, 0xfd] {
            let d = ruzstd::decoding::StreamingDecoder::new(Cursor::new(magic).chain(from)).map_err(|e| wrong(format!("zstd: {e}")))?;
            (Body::Zstd(Box::new(d)), Vec::new())
        } else {
            (Body::Plain(from), magic)
        };
        let more = read_up_to(&mut body, HEAD - head.len())?;
        head.extend(more);
        if head.len() < HEAD || head[1080..1082] != [0x53, 0xef] {
            return Err(wrong("Este ficheiro não é uma imagem do sistema"));
        }
        if head[1144..1160].split(|c| *c == 0).next() != Some(LABEL) {
            return Err(wrong("Esta imagem não é um sistema que este telemóvel arranque"));
        }
        let word = |at: usize| u64::from(u32::from_le_bytes(head[at..at + 4].try_into().unwrap()));
        let shift = word(1024 + 24); let bytes = if shift <= 6 { word(1024 + 4) << (10 + shift) } else { 0 };
        if bytes < (64 << 10) {
            return Err(wrong("A imagem do sistema está estragada"));
        }
        Ok(Incoming { body: Cursor::new(Vec::new()).chain(body), head, bytes, hash, count })
    }
    pub fn received(&self) -> u64 { *self.count.lock().unwrap() }
}

impl Phone {
    fn at(&self, path: &str) -> PathBuf { self.root.join(path) }

    /// A partition, by the name the phone's own table gives it.
    pub fn disk(&self, name: &str) -> Option<Disk> {
        let mut found = fs::read_dir(self.at("sys/class/block")).ok()?.flatten().filter(|e| {
            fs::read_to_string(e.path().join("uevent")).is_ok_and(|u| u.lines().any(|l| l.strip_prefix("PARTNAME=") == Some(name)))
        });
        let e = found.next()?;
        if found.next().is_some() {
            return None; // two of that name: never guess
        }
        let number = |f: &str| fs::read_to_string(e.path().join(f)).ok()?.trim().parse::<u64>().ok();
        Some(Disk { path: self.at("dev").join(e.file_name()), bytes: number("size")? * 512, read_only: number("ro")? != 0 })
    }
    fn space(&self) -> io::Result<Disk> {
        let d = self.disk("userdata").ok_or_else(|| wrong("Não encontrei o espaço do sistema neste telemóvel"))?;
        if d.read_only { Err(wrong("O espaço do sistema está protegido contra escrita")) } else { Ok(d) }
    }

    pub fn table(&self) -> Option<Table> {
        let d = self.disk("userdata")?;
        Table::read(&mut File::open(d.path).ok()?, d.bytes).ok()?
    }
    /// Whether that slot holds a system that could start.
    pub fn installed(&self, slot: Slot) -> bool {
        let look = || -> io::Result<bool> {
            let t = self.table().ok_or(io::ErrorKind::NotFound)?;
            let p = t.part(slot.partition()).ok_or(io::ErrorKind::NotFound)?.offset();
            let mut f = File::open(self.space()?.path)?;
            f.seek(SeekFrom::Start(p))?;
            let mut head = [0; HEAD];
            f.read_exact(&mut head)?;
            Ok(head[1080..1082] == [0x53, 0xef])
        };
        look().unwrap_or(false)
    }

    /// The slot an install would write, and whether it erases everything:
    /// the first one lays out the space; later ones keep `data` and the
    /// system in use.
    pub fn plan(&self) -> (Slot, bool) {
        match self.table() {
            Some(t) => (t.active().map(Slot::other).unwrap_or(Slot::A), false),
            None => (Slot::A, true),
        }
    }

    /// Writes a system. Its start goes in last, once the whole of it matches
    /// `sha256` (of the file as sent), so a broken install never looks whole.
    pub fn install<R: Read>(&self, mut from: Incoming<R>, sha256: &str, mut progress: impl FnMut(u64, u64)) -> io::Result<Slot> {
        let space = self.space()?;
        let (slot, fresh) = self.plan();
        let mut dev = OpenOptions::new().read(true).write(true).open(&space.path)?;
        let mut table = match self.table() {
            Some(t) => t,
            None => Table::new(space.bytes, &mut Cursor::new(crate::random_bytes::<64>()?))?,
        };
        let part = table.part(slot.partition()).unwrap().clone();
        if from.bytes > part.bytes() {
            return Err(wrong("O sistema é maior do que o espaço dele"));
        }
        if fresh {
            // Whatever was here must not be found again in the new layout.
            let data = table.part("data").unwrap().offset();
            for at in [0, part.offset(), table.part("system_b").unwrap().offset(), data] {
                dev.seek(SeekFrom::Start(at))?;
                dev.write_all(&vec![0; 1 << 20])?;
            }
            table.write(&mut dev)?;
        }
        dev.seek(SeekFrom::Start(part.offset()))?;
        dev.write_all(&[0; HEAD])?;
        dev.sync_all()?;

        let (mut done, mut buffer) = (HEAD as u64, vec![0; 4 << 20]);
        loop {
            let n = match from.body.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(io::Error::new(e.kind(), format!("A transferência parou: {e}"))),
            };
            if done + n as u64 > part.bytes() {
                return Err(wrong("O sistema é maior do que o espaço dele"));
            }
            dev.write_all(&buffer[..n])?;
            done += n as u64;
            progress(done, from.bytes);
        }
        if done < from.bytes {
            return Err(wrong("Faltou parte do sistema. Tenta outra vez"));
        }
        let got: String = from.hash.lock().unwrap().clone().finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !got.eq_ignore_ascii_case(sha256.trim()) {
            return Err(wrong("A soma de verificação não coincide. O ficheiro está estragado ou não é o certo"));
        }
        dev.sync_all()?;
        dev.seek(SeekFrom::Start(part.offset()))?;
        dev.write_all(&from.head)?;
        dev.sync_all()?;
        Ok(slot)
    }

    /// Starts from this slot from now on.
    pub fn activate(&self, slot: Slot) -> io::Result<()> {
        if !self.installed(slot) {
            return Err(wrong(format!("Não há sistema no lado {}", slot.letter())));
        }
        let mut t = self.table().ok_or_else(|| wrong("O AzulejoOS não está instalado"))?;
        t.set_active(Some(slot));
        let mut dev = OpenOptions::new().write(true).open(self.space()?.path)?;
        t.write(&mut dev)?;
        dev.sync_all()
    }

    /// Puts the owner's account in a system just written, for its first start.
    pub fn finish(&self, slot: Slot, conf: &str) -> io::Result<()> {
        self.mounted(slot, |root| write_private(&root.join("etc/omamobile/firstboot.conf"), conf))
    }

    #[cfg(target_os = "linux")]
    fn mounted(&self, slot: Slot, f: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        let dir = self.at("run/azulejo-system");
        if self.root != Path::new("/") {
            return f(&dir); // a made-up phone, in tests
        }
        let map = self.map(slot)?;
        fs::create_dir_all(&dir)?;
        let must = |program: &str, args: &[&str]| -> io::Result<()> {
            let o = std::process::Command::new(program).args(args).output()?;
            if o.status.success() { Ok(()) } else { Err(wrong(format!("{program}: {}", String::from_utf8_lossy(&o.stderr).trim()))) }
        };
        let (dev, at) = (map.system.to_string_lossy(), dir.to_string_lossy());
        let done = must("mount", &["-t", "ext4", &dev, &at]).and_then(|_| {
            let r = f(&dir);
            must("umount", &[&at]).and(r)
        });
        crate::linux::unmap(&map)?;
        done
    }
    #[cfg(not(target_os = "linux"))] // tests on a PC: no mounting
    fn mounted(&self, _: Slot, f: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> { f(&self.at("run/azulejo-system")) }

    /// Loop devices over a slot's system and the owner's data.
    #[cfg(target_os = "linux")]
    pub fn map(&self, slot: Slot) -> io::Result<crate::linux::Map> {
        let t = self.table().ok_or_else(|| wrong("O AzulejoOS não está instalado"))?;
        let part = |n| t.part(n).ok_or_else(|| wrong("partições em falta"));
        crate::linux::map(&self.space()?.path, part(slot.partition())?, part("data")?)
    }

    /// Checks both systems and the data, and mends what is safe to mend.
    pub fn repair(&self) -> io::Result<String> {
        #[cfg(target_os = "linux")]
        {
            let mut out = String::new();
            for slot in [Slot::A, Slot::B].into_iter().filter(|s| self.installed(*s)) {
                let map = self.map(slot)?;
                out += &format!("Sistema {}\n{}\n", slot.letter(), self.run("e2fsck", &["-f", "-p", &map.system.to_string_lossy()])?);
                if !out.contains("Os teus dados") { out += &format!("Os teus dados\n{}\n", self.run("e2fsck", &["-f", "-p", &map.data.to_string_lossy()])?) }
                crate::linux::unmap(&map)?;
            }
            if !out.is_empty() { return Ok(out) }
        }
        Ok("Não há nada instalado para reparar.".into())
    }

    pub fn logs(&self) -> String {
        let mut out = String::new();
        let mut add = |title: &str, text: String| if !text.is_empty() { out += &format!("== {title}\n{text}\n") };
        let crash: String = fs::read_dir(self.at("sys/fs/pstore")).into_iter().flatten().flatten()
            .filter_map(|e| fs::read(e.path()).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).collect();
        add("arranque anterior", crash);
        add("arranque atual", self.run("dmesg", &[]).unwrap_or_else(|e| e.to_string()));
        out
    }
    pub fn info(&self) -> String {
        let read = |p: &str| fs::read_to_string(self.at(p)).unwrap_or_default().replace('\0', " ").trim().to_string();
        let disk = self.disk("userdata").map(|d| format!("{} GB", d.bytes / 1_000_000_000)).unwrap_or("não encontrado".into());
        let side = |s| match (self.installed(s), self.table().and_then(|t| t.active()) == Some(s)) { (true, true) => "em uso", (true, false) => "instalado", _ => "vazio" };
        let battery = fs::read_dir(self.at("sys/class/power_supply")).into_iter().flatten().flatten()
            .filter_map(|e| fs::read_to_string(e.path().join("capacity")).ok()).next().map(|c| format!("{}%", c.trim())).unwrap_or("desconhecida".into());
        format!("Telemóvel: {}\nKernel: {}\nBateria: {battery}\nEspaço: {disk}\nSistema A: {}\nSistema B: {}\nPartições do rádio protegidas: {}",
            read("proc/device-tree/model"), read("proc/sys/kernel/osrelease"), side(Slot::A), side(Slot::B),
            if self.radio().iter().all(|d| d.1.read_only) { "sim" } else { "NÃO" })
    }

    /// The parts that can't be made again if lost. Only ever read.
    pub fn radio(&self) -> Vec<(&'static str, Disk)> {
        ["efs", "efs_backup", "modem_userdata", "persist", "modem_a", "modem_b", "devinfo"].into_iter().filter_map(|n| Some((n, self.disk(n)?))).collect()
    }

    pub fn run(&self, program: &str, args: &[&str]) -> io::Result<String> {
        let o = std::process::Command::new(program).args(args).output()?;
        Ok(String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned())
    }
}

/// `/etc/omamobile/firstboot.conf`: the base makes the owner's account from it.
pub fn first_start(user: &str, password: &str, zone: &str) -> Result<String, String> {
    let name = |s: &str| s.starts_with(|c: char| c.is_ascii_lowercase()) && s.len() <= 32 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c));
    if !name(user) || ["root", "alarm", "admin", "omamobile", "omarchy", "sddm", "builder", "bin", "mail", "http", "git"].contains(&user) {
        return Err("Nome: letras minúsculas, números, - e _, a começar por uma letra".into());
    }
    if password.chars().count() < 4 || password.chars().any(char::is_control) {
        return Err("O PIN ou palavra-passe precisa de pelo menos 4 caracteres".into());
    }
    if zone.is_empty() || !zone.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c)) {
        return Err("Fuso horário inválido".into());
    }
    let credential = if password.chars().all(|c| c.is_ascii_digit()) { "pin" } else { "password" };
    let hash = crate::hash_password(password)?;
    Ok(format!("USERNAME={user}\nPASSWORD_HASH={hash}\nHOSTNAME=azulejo\nTIMEZONE={zone}\nCREDENTIAL={credential}\n"))
}

pub fn write_private(path: &Path, text: &str) -> io::Result<()> {
    if let Some(d) = path.parent() { fs::create_dir_all(d)? }
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}
