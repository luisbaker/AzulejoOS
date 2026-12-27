// SPDX-License-Identifier: MIT
//! The AzulejoOS recovery. It runs from the phone's boot memory, so it works
//! with no system installed or a broken one.

pub mod gpt;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod menu;
pub mod online;
pub mod server;
pub mod system;
#[cfg(target_os = "linux")]
pub mod wireless;

use std::{sync::{Arc, Condvar, Mutex}, time::{Duration, Instant}};

slint::include_modules!();

/// Where an install stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Idle,
    /// Preparation, up to `Ask`.
    Working(String),
    Networks(Vec<online::Network>),
    WrongPassword(online::Network),
    Joined,
    /// Waits for the owner's answer on the phone itself.
    Ask { erases_all: bool },
    Writing { done: u64, total: u64 },
    Done,
    Setup,
    Failed(String),
}

/// Shared by the screen and the USB page.
pub struct Shared {
    pub code: String,
    stage: Mutex<(Stage, Option<bool>)>,
    answered: Condvar,
    usb: Mutex<Option<(Instant, String)>>,
}

impl Shared {
    pub fn new(code: String) -> Arc<Self> { Arc::new(Shared { code, stage: Mutex::new((Stage::Idle, None)), answered: Condvar::new(), usb: Mutex::new(None) }) }
    pub fn stage(&self) -> Stage { self.stage.lock().unwrap().0.clone() }
    pub fn set(&self, s: Stage) { *self.stage.lock().unwrap() = (s, None) }
    pub fn busy(&self) -> bool { matches!(self.stage(), Stage::Working(_) | Stage::Ask { .. } | Stage::Writing { .. }) }
    fn begin(&self, next: Stage) -> bool {
        let mut stage = self.stage.lock().unwrap();
        if matches!(stage.0, Stage::Working(_) | Stage::Ask { .. } | Stage::Writing { .. }) { return false }
        *stage = (next, None);
        true
    }
    fn arm_usb(&self) -> std::io::Result<()> {
        let token = random_bytes::<32>()?.iter().map(|b| format!("{b:02x}")).collect();
        *self.usb.lock().unwrap() = Some((Instant::now() + Duration::from_secs(180), token));
        Ok(())
    }
    fn cancel_usb(&self) { self.usb.lock().unwrap().take(); }
    fn usb_token(&self) -> Option<String> {
        self.usb.lock().unwrap().as_ref().filter(|(until, _)| Instant::now() < *until).map(|(_, token)| token.clone())
    }
    fn accept_usb(&self, token: &str) -> bool {
        let mut grant = self.usb.lock().unwrap();
        let matches = grant.as_ref().is_some_and(|(until, issued)| Instant::now() < *until && issued == token);
        if matches { grant.take(); }
        matches
    }
    /// Starts an install, unless one is on already.
    fn ask(&self, erases_all: bool, wait: std::time::Duration) -> bool {
        let mut s = self.stage.lock().unwrap();
        *s = (Stage::Ask { erases_all }, None);
        s = self.answered.wait_timeout_while(s, wait, |s| s.1.is_none()).unwrap().0;
        let yes = s.1 == Some(true);
        *s = (if yes { Stage::Writing { done: 0, total: 1 } } else { Stage::Idle }, None);
        yes
    }
    pub fn answer(&self, yes: bool) {
        self.stage.lock().unwrap().1 = Some(yes);
        self.answered.notify_all();
    }
}

/// Asks the owner on the phone, writes the system and makes it the one that starts.
fn install<R: std::io::Read>(phone: &system::Phone, shared: &Shared, image: system::Incoming<R>, sha256: &str, owner: Option<&str>, wait: Duration) -> std::io::Result<()> {
    if !shared.ask(phone.erases_all(), wait) { return Err(std::io::Error::other("It wasn't confirmed on the phone")) }
    let (total, mut last) = (image.bytes, 0);
    let done = phone.install(image, sha256, |done, _| if done - last > 8 << 20 {
        last = done;
        shared.set(Stage::Writing { done, total });
    }).and_then(|()| match owner {
        Some(conf) => phone.finish(conf).and_then(|()| phone.ready()),
        None => phone.defer_setup(),
    });
    shared.set(match &done {
        Ok(()) if owner.is_none() => Stage::Setup,
        Ok(()) => Stage::Done,
        Err(e) => Stage::Failed(e.to_string()),
    });
    done
}

fn random_bytes<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut b = [0; N];
    #[cfg(unix)]
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut b)?;
    #[cfg(not(unix))] // tests on a PC only
    b.iter_mut().enumerate().for_each(|(i, x)| *x = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), i) as u8);
    Ok(b)
}

/// Six digits, new each time the recovery starts.
pub fn new_code() -> std::io::Result<String> {
    Ok(format!("{:06}", u32::from_le_bytes(random_bytes()?) % 1_000_000))
}

fn hash_password(password: &str) -> Result<String, String> {
    use sha_crypt::{PasswordHasher, ShaCrypt};
    let salt: [u8; 12] = random_bytes().map_err(|e| e.to_string())?;
    ShaCrypt::SHA512.hash_password_with_salt(password.as_bytes(), &salt).map(|h| h.to_string()).map_err(|e| e.to_string())
}
