// SPDX-License-Identifier: MIT
//! Records the build date: the clock is never set earlier than that.

use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    let given = std::env::var("SOURCE_DATE_EPOCH").ok().map(|s| s.trim().parse::<u64>().expect("SOURCE_DATE_EPOCH isn't a number"));
    let at = given.unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).expect("this computer's clock is wrong").as_secs());
    println!("cargo:rustc-env=AZULEJO_BUILT={at}");
}
