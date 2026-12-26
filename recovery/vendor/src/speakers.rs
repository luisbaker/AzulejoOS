// SPDX-License-Identifier: MIT
//! Stage the Pixel 7 Pro protection firmware without loading the amplifier driver.

use crate::{bytes::bad, sha256_hex};
use std::io;

const VERIFIED: &str = include_str!("../../../base/packages/omamobile-audio/verified-firmware");
// fw_digest hashes the firmware, top tuning and bottom tuning in this order.
const FILES: [(&str, &str); 3] = [
    ("firmware/cs35l41-dsp1-spk-prot.wmfw", "cs35l41-dsp1-spk-prot-cheetah.wmfw"),
    ("firmware/cs35l41-dsp1-spk-prot.bin", "cs35l41-dsp1-spk-prot-cheetah-top.bin"),
    ("firmware/R-cs35l41-dsp1-spk-prot.bin", "cs35l41-dsp1-spk-prot-cheetah-bottom.bin"),
];

type Set = [Vec<u8>; 3];

fn digest(data: &Set) -> String {
    let lines = data.each_ref().map(|bytes| sha256_hex(bytes) + "\n").concat();
    sha256_hex(lines.as_bytes())
}

fn verified(mut read: impl FnMut(&str) -> io::Result<Vec<u8>>, list: &str) -> io::Result<Set> {
    let data = [read(FILES[0].0)?, read(FILES[1].0)?, read(FILES[2].0)?];
    let sum = digest(&data);
    if !list.lines().any(|line| {
        let mut words = line.split('#').next().unwrap_or_default().split_whitespace();
        words.next() == Some("cheetah") && words.next() == Some(sum.as_str())
    }) {
        return Err(bad("unverified speaker protection firmware or tunings"));
    }
    Ok(data)
}

#[cfg(target_os = "linux")]
fn publish(out: &std::path::Path, data: Set) -> io::Result<()> {
    use std::{fs, os::unix::fs::DirBuilderExt};
    fs::create_dir_all(out)?;
    let dest = out.join("cirrus");
    if dest.try_exists()? {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "cirrus already exists"));
    }
    // Keep incomplete sets outside the driver search path.
    let staging = out.join(format!(".azulejo-speakers-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&staging)?;
    let result = (|| {
        for ((_, name), bytes) in FILES.into_iter().zip(data) {
            fs::write(staging.join(name), bytes)?;
        }
        fs::rename(&staging, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Read a complete verified set from a single vendor partition into a trusted staging root.
#[cfg(target_os = "linux")]
pub fn speakers(super_path: &std::path::Path, out: &std::path::Path) -> io::Result<()> {
    use crate::{linux::{read, Mount}, Super};
    let back = std::fs::File::open(super_path)?;
    let mut errors = Vec::new();
    for region in Super::open(&back)?.vendors()? {
        let result = Mount::new(&back, &region)
            .and_then(|mount| verified(|name| read(mount.root(), name), VERIFIED));
        match result {
            Ok(data) => return publish(out, data),
            Err(e) => errors.push(format!("{}: {e}", region.name)),
        }
    }
    Err(bad(format!("no verified speaker set: {}", errors.join("; "))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Set {
        [b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]
    }

    #[test]
    fn matches_the_three_sha256sum_lines_in_order() {
        let lines = concat!(
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb\n",
            "3e23e8160039594a33894f6564e1b1348bbd7a0088d42c4acb73eeaed59c009d\n",
            "2e7d2c03a9507ae265ecf5b5356885a53393a2029d241394997265a1a25aefc6\n",
        );
        assert_eq!(digest(&sample()), sha256_hex(lines.as_bytes()));
        assert!(VERIFIED.lines().any(|line| line.starts_with("cheetah ")));
    }

    #[test]
    fn accepts_only_a_complete_matching_set() {
        let sum = digest(&sample());
        let list = format!("cheetah {sum} reference");
        let from = |data: Set, list: &str| {
            let mut files = data.into_iter();
            verified(|_| Ok(files.next().unwrap()), list)
        };
        assert_eq!(from(sample(), &list).unwrap(), sample());
        assert!(from(sample(), &format!("# {list}\nother {sum}")).is_err());
        assert!(from(sample(), VERIFIED).is_err());
        let mut swapped = sample();
        swapped.swap(1, 2);
        assert!(from(swapped, &list).is_err());
        assert!(verified(|_| Err(io::ErrorKind::NotFound.into()), &list).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn publishes_both_tunings_once() {
        use std::fs;
        let out = std::env::temp_dir().join(format!("azulejo-speaker-test-{}", std::process::id()));
        fs::create_dir(&out).unwrap();
        publish(&out, sample()).unwrap();
        assert_eq!(publish(&out, sample()).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        let files = out.join("cirrus");
        assert_eq!(fs::read(files.join("cs35l41-dsp1-spk-prot-cheetah.wmfw")).unwrap(), b"a");
        assert_eq!(fs::read(files.join("cs35l41-dsp1-spk-prot-cheetah-top.bin")).unwrap(), b"b");
        assert_eq!(fs::read(files.join("cs35l41-dsp1-spk-prot-cheetah-bottom.bin")).unwrap(), b"c");
        fs::remove_dir_all(out).unwrap();
    }
}
