// SPDX-License-Identifier: MIT
//! Installing over Wi-Fi: a thread does the slow parts, and the screen
//! follows its `Stage`.

use std::{io::{self, Read}, sync::{mpsc, Arc}, thread, time::Duration};

use crate::{install, system::{Incoming, Phone}, Shared, Stage};

#[derive(Clone, Debug, PartialEq)]
pub struct Network { pub name: String, /** Its security and signal. */ pub note: String, pub password: bool, /** Whether this phone can join it. */ pub usable: bool }

pub enum Refused { WrongPassword, Other(String) }

pub struct Image { pub sha256: String, pub body: Box<dyn Read + Send> }

/// The phone's Wi-Fi, or a made-up one in tests.
pub trait Net: Send {
    /// Starts Wi-Fi if needed. The strongest network comes first.
    fn networks(&mut self) -> io::Result<Vec<Network>>;
    fn join(&mut self, network: &Network, password: &str) -> Result<(), Refused>;
    /// The newest system, ready to be read.
    fn image(&mut self) -> io::Result<Image>;
}

pub enum Job { Look, Join(Network, String), Install(String) }

pub fn start(mut net: Box<dyn Net>, phone: Phone, shared: Arc<Shared>) -> mpsc::Sender<Job> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || while let Ok(job) = rx.recv() {
        let work = |words: &str| shared.set(Stage::Working(words.into()));
        let next = match job {
            Job::Look => {
                work("Looking for Wi-Fi networks...");
                net.networks().map(Stage::Networks)
            }
            Job::Join(network, password) => {
                work(&format!("Connecting to {}...", network.name));
                match net.join(&network, &password) {
                    Ok(()) => Ok(Stage::Joined),
                    Err(Refused::WrongPassword) => Ok(Stage::WrongPassword(network)),
                    Err(Refused::Other(why)) => Err(io::Error::other(why)),
                }
            }
            Job::Install(owner) => {
                work("Looking for the newest system...");
                let got = net.image().and_then(|i| Ok((Incoming::open(i.body)?, i.sha256)));
                match got {
                    // Shows how it ends by itself.
                    Ok((image, sum)) => { let _ = install(&phone, &shared, image, &sum, Some(&owner), Duration::from_secs(180)); continue }
                    Err(e) => Err(e),
                }
            }
        };
        shared.set(next.unwrap_or_else(|e| Stage::Failed(e.to_string())));
    });
    tx
}
