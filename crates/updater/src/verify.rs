// SPDX-License-Identifier: MIT
//! Streaming SHA-256 verification for staged OTA images.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use sha2::{Digest, Sha256};

/// Computes the lowercase hexadecimal SHA-256 digest and total byte size of a file.
pub fn hash_file(path: &Path) -> io::Result<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok((hex, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn computes_known_sha256() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(b"azulejo-ota-image").unwrap();
        f.flush().unwrap();
        let (hex, size) = hash_file(f.path()).unwrap();
        assert_eq!(size, 17);
        assert_eq!(hex.len(), 64);

        // Verify against sha2 directly for empty input too.
        let empty = tempfile::NamedTempFile::new().unwrap();
        let (empty_hex, empty_size) = hash_file(empty.path()).unwrap();
        assert_eq!(empty_size, 0);
        assert_eq!(
            empty_hex,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
