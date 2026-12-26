// SPDX-License-Identifier: MIT
//! `azulejo-web FILE`: draws web pages for an app. FILE is the memory the
//! pictures go through; the rest is said in lines (`lib.rs`).
//!
//! The engine is the system's WPE WebKit, loaded while running: an image
//! without it still builds and starts, and the browser reads pages as text.

#[cfg(target_os = "linux")]
mod engine;

fn main() {
    #[cfg(target_os = "linux")]
    {
        let Some(file) = std::env::args_os().nth(1) else {
            eprintln!("azulejo-web: started by the browser, with the file its pictures go in");
            std::process::exit(2)
        };
        if let Err(e) = engine::run(std::path::Path::new(&file)) {
            eprintln!("azulejo-web: {e}");
            std::process::exit(1)
        }
    }
    #[cfg(not(target_os = "linux"))]
    std::process::exit(1)
}
