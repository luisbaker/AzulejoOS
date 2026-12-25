// SPDX-License-Identifier: MIT
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use azulejo_image::bootimg::{Boot, VendorBoot};
use azulejo_image::{add, avb, conf::Conf, cpio, hook, info, lz4, make, ramdisk};

const INIT: &str = include_str!("fixtures/init");
const BOARD: &str = "google,gs201-cheetah";
const PARTITION: usize = 0x800000;
/// What avbtool keeps for the metadata and the footer.
const RESERVED: usize = 69632;

fn conf_text() -> String {
    format!(
        "# comment\nCODENAME=cheetah\nCOMPATIBLE=\"{BOARD}\"\nOS_VERSION=17.0.0\nOS_PATCH_LEVEL=2026-07\n\n\
         AVB_FOOTERS=\"boot:0x4000000 init_boot:0x800000\"\nAVB_ROLLBACK_INDEX=1783209600\n\
         AVB_SECURITY_PATCH=2026-07-05\nBOOT_IMAGES=\"boot init_boot vendor_boot\"\n\
         UFS_RW=\"boot_b init_boot_b vendor_boot_b vendor_kernel_boot_b dtbo_b userdata\"\n"
    )
}

fn conf() -> Conf {
    Conf::parse(&conf_text()).unwrap()
}

/// One key for the whole run: making one is slow.
fn pem() -> &'static str {
    static PEM: OnceLock<String> = OnceLock::new();
    PEM.get_or_init(|| avb::Key::generate().unwrap().to_pem().unwrap())
}

fn key() -> azulejo_image::Result<avb::Key> {
    avb::Key::from_pem(pem())
}

/// Bytes that look random but are always the same.
fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let step = |_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 32) as u8
    };
    (0..len).map(step).collect()
}

/// The start of a static aarch64 ELF, with `body` after it.
fn program(body: &[u8]) -> Vec<u8> {
    let mut p = b"\x7fELF\x02\x01\x01".to_vec();
    p.resize(120, 0);
    p[16] = 2;
    p[18] = 183;
    p[32] = 64;
    p[54] = 56;
    p[56] = 1;
    p[64] = 1; // PT_LOAD
    p.extend_from_slice(body);
    p
}

fn plain(name: &str, data: &[u8]) -> cpio::Entry {
    cpio::Entry {
        mode: 0o100644,
        ..cpio::Entry::file(name, data)
    }
}

fn base_cpio(init: &str) -> Vec<u8> {
    cpio::write(&[
        cpio::Entry::dir("."),
        cpio::Entry::file("./init", init.as_bytes()),
        cpio::Entry::dir("etc"),
        plain("etc/omamobile-compatible", format!("{BOARD}\n").as_bytes()),
    ])
    .unwrap()
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn padded(data: &[u8], page: usize) -> Vec<u8> {
    let mut v = data.to_vec();
    v.resize(v.len().next_multiple_of(page), 0);
    v
}

/// A vendor boot image; ramdisks are (type, bytes).
fn vendor(version: u32, page: usize, ramdisks: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let section: Vec<u8> = ramdisks.iter().flat_map(|r| r.1.clone()).collect();
    let dtb = noise(5000);
    let mut h = b"VNDRBOOT".to_vec();
    for v in [
        version,
        page as u32,
        0x8000,
        0x1000000,
        section.len() as u32,
    ] {
        h.extend(v.to_le_bytes());
    }
    assert_eq!(h.len(), 28);
    h.extend(padded(b"console=tty0", 2048));
    h.extend(0u32.to_le_bytes());
    h.extend(padded(b"board", 16));
    h.extend((if version == 4 { 2128u32 } else { 2112 }).to_le_bytes());
    h.extend((dtb.len() as u32).to_le_bytes());
    h.extend(0x1f00000u64.to_le_bytes());
    let mut table = Vec::new();
    if version == 4 {
        let mut offset = 0;
        for (kind, data) in ramdisks {
            for v in [data.len() as u32, offset, *kind] {
                table.extend(v.to_le_bytes());
            }
            table.extend([0; 32 + 64]);
            offset += data.len() as u32;
        }
        for v in [table.len() as u32, ramdisks.len() as u32, 108, 0] {
            h.extend(v.to_le_bytes());
        }
    }
    [
        padded(&h, page),
        padded(&section, page),
        padded(&dtb, page),
        padded(&table, page),
    ]
    .concat()
}

fn base_vendor() -> Vec<u8> {
    vendor(4, 2048, &[(1, lz4::compress(&base_cpio(INIT)).unwrap())])
}

/// Checks a finished image and returns the /init in it.
fn check_output(image: &[u8], program: &[u8]) -> String {
    assert_eq!(image.len(), PARTITION);
    let boot = Boot::parse(image).unwrap();
    assert_eq!(
        (boot.version, boot.kernel_size, boot.signature_size),
        (4, 0, 0)
    );
    assert_eq!(
        (boot.os_version, boot.os_patch_level),
        ((17, 0, 0), (2026, 7))
    );
    let entries = ramdisk::unpack(boot.ramdisk).unwrap();
    let list: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.mode)).collect();
    assert_eq!(
        list,
        [
            ("azulejo", 0o040755),
            ("azulejo/recovery", 0o100755),
            ("init", 0o100755)
        ]
    );
    assert_eq!(
        cpio::last_file(&entries, "azulejo/recovery").unwrap(),
        program
    );

    let footer = avb::Footer::parse(image).unwrap().unwrap();
    let meta = avb::VbMeta::parse(image, &footer).unwrap();
    assert!(meta.signature_ok);
    assert_eq!(meta.descriptors[0].hash_ok, Some(true));
    assert_eq!(meta.rollback_index, 1783209600);
    String::from_utf8(cpio::last_file(&entries, "init").unwrap().to_vec()).unwrap()
}

#[test]
fn round_trip_v4_and_v3() {
    let program = program(&noise(100_000));
    let lz4 = lz4::compress(&base_cpio(INIT)).unwrap();
    for image in [
        vendor(4, 2048, &[(1, lz4.clone())]),
        vendor(4, 4096, &[(1, gzip(&base_cpio(INIT)))]),
        vendor(3, 4096, &[(0, lz4)]),
        vendor(3, 2048, &[(0, base_cpio(INIT))]),
    ] {
        let made = make(&image, &program, Vec::new(), &conf(), key).unwrap();
        assert_eq!(
            check_output(&made.image, &program),
            hook::hook(INIT).unwrap()
        );
        assert_eq!(made.free, Some(PARTITION - RESERVED - made.content));
    }
}

#[test]
fn the_last_normal_boot_ramdisk_wins() {
    let old = base_cpio("#!/bin/sh\necho old\n");
    let recovery = base_cpio("#!/bin/sh\necho android recovery\n");
    let one = lz4::compress(&old).unwrap();
    let two = lz4::compress(&base_cpio(INIT)).unwrap();
    // As three fragments; the recovery one is not part of a normal boot
    let table = vendor(
        4,
        2048,
        &[
            (1, one.clone()),
            (3, two.clone()),
            (2, lz4::compress(&recovery).unwrap()),
        ],
    );
    // Two lz4 streams back to back, two archives in one stream, and a
    // stream of each kind with padding between
    let streams = vendor(3, 2048, &[(0, [one.clone(), two.clone()].concat())]);
    let archives = vendor(
        3,
        2048,
        &[(
            0,
            lz4::compress(&[old.clone(), base_cpio(INIT)].concat()).unwrap(),
        )],
    );
    let mixed = vendor(
        3,
        2048,
        &[(
            0,
            [gzip(&old), vec![0; 9], one, vec![0; 8], base_cpio(INIT)].concat(),
        )],
    );
    let program = program(b"x");
    for image in [table, streams, archives, mixed] {
        let made = make(&image, &program, Vec::new(), &conf(), key).unwrap();
        assert!(check_output(&made.image, &program).contains("azulejo_main"));
    }
}

#[test]
fn hook_edits_the_real_init() {
    let hooked =
        hook::hook_with(INIT, "azulejo_main() { while true; do sleep 1; done; }\r\n").unwrap();
    assert!(!hooked.contains('\r'));
    assert!(hooked.contains("\nelse\n  azulejo_main\nfi\n"));
    assert!(!hooked.contains("\n  boot_root\n"));
    assert!(
        hooked.contains("in $(seq 1 45); do\n    [ -e /run/azulejo-recovery ] && exit 0\n    grep")
    );
    assert!(hooked.contains(
        "\n  [ -e /run/azulejo-recovery ] && exit 0\n  echo c > /proc/sysrq-trigger\n) &\n"
    ));
    let defined = hooked.find("azulejo_main() {").unwrap();
    assert!(
        defined
            < hooked
                .find("\nif [ -s /etc/omamobile-nfsroot ]; then\n  boot_nfs")
                .unwrap()
    );
    // Nothing else changes: taking the additions out gives the base's file
    let back: String = hooked
        .split_inclusive('\n')
        .filter(|l| !l.contains("azulejo-recovery") && !l.starts_with("azulejo_main"))
        .map(|l| {
            if l == "  azulejo_main\n" {
                "  boot_root\n"
            } else {
                l
            }
        })
        .collect();
    assert_eq!(back, INIT);
}

#[test]
fn hooked_init_is_valid_shell() {
    let Ok(mut sh) = Command::new("sh").arg("-n").stdin(Stdio::piped()).spawn() else {
        eprintln!("no sh here: syntax not checked");
        return;
    };
    sh.stdin
        .take()
        .unwrap()
        .write_all(hook::hook(INIT).unwrap().as_bytes())
        .unwrap();
    assert!(sh.wait().unwrap().success());
}

#[test]
fn hook_refuses_a_changed_base() {
    for anchor in [
        "\nelse\n  boot_root\nfi\n",
        "\n  for i in $(seq 1 45); do\n",
        "\n  echo c > /proc/sysrq-trigger\n) &\n",
        "\n# A requested NFS root must not silently fall through",
        "\nif [ -s /etc/omamobile-nfsroot ]; then\n  boot_nfs\n",
    ] {
        assert_eq!(INIT.matches(anchor).count(), 1);
        let gone = hook::hook(&INIT.replace(anchor, "\n")).unwrap_err();
        assert!(gone.contains("is not there"), "{gone}");
        let twice = hook::hook(&INIT.replace(anchor, &anchor.repeat(2))).unwrap_err();
        assert!(twice.contains("more than once"), "{twice}");
    }
    let again = hook::hook(&hook::hook(INIT).unwrap()).unwrap_err();
    assert!(again.contains("already has the hook"), "{again}");
    assert!(hook::hook("").is_err());
    assert!(hook::hook(&INIT.replace('\n', "\r\n"))
        .unwrap_err()
        .contains("Windows line endings"));
    assert!(hook::hook_with(INIT, "echo no function\n").is_err());
}

#[test]
fn damaged_input_gives_errors_not_panics() {
    let good = base_vendor();
    let made = make(&good, &program(b"x"), Vec::new(), &conf(), key)
        .unwrap()
        .image;
    let boot_end = Boot::parse(&made).unwrap().ramdisk.len() + 4096;
    let ramdisk_end = 4096 + VendorBoot::parse(&good).unwrap().ramdisks[0].data.len();
    let entries = |image: &[u8]| VendorBoot::parse(image).and_then(|v| v.normal_boot_entries());

    // Cut anywhere up to the end of the ramdisk
    for cut in (0..ramdisk_end).step_by(37) {
        assert!(entries(&good[..cut]).is_err(), "cut at {cut}");
        assert!(info::describe(&good[..cut]).is_err(), "cut at {cut}");
    }
    for cut in (0..boot_end).step_by(37) {
        assert!(info::describe(&made[..cut]).is_err(), "cut at {cut}");
    }
    // Any single header byte wrong, and bytes all over the ramdisk: an
    // error or a result, but no panic
    let ramdisk = (2128..ramdisk_end).step_by(5);
    for at in (0..2128).chain(ramdisk) {
        for value in [0x00, 0x7f, 0xff] {
            let mut bad = good.clone();
            bad[at] = value;
            let _ = entries(&bad);
        }
    }
    // The same for the AVB metadata and footer
    let footer = avb::Footer::parse(&made).unwrap().unwrap();
    let meta_at = footer.vbmeta_offset as usize;
    for at in (meta_at..meta_at + footer.vbmeta_size as usize).chain(PARTITION - 64..PARTITION) {
        let mut bad = made.clone();
        bad[at] ^= 0xff;
        let Ok(Some(footer)) = avb::Footer::parse(&bad) else {
            continue;
        };
        if let Ok(meta) = avb::VbMeta::parse(&bad, &footer) {
            // Only the unsigned padding and the footer's own spare bytes
            // may change without the signature going bad
            let padding = at >= meta_at + 256 + 544 && at < meta_at + 256 + 576;
            assert!(
                !meta.signature_ok || padding || at >= PARTITION - 64,
                "byte {at}"
            );
        }
    }
    // A plain cpio with every byte wrong once
    let archive = base_cpio("#!/bin/sh\n");
    for at in 0..archive.len() {
        for value in [0x00, b'f', 0xff] {
            let mut bad = archive.clone();
            bad[at] = value;
            let _ = cpio::read(&bad);
        }
    }
    for junk in [&b""[..], b"VNDRBOOT", b"ANDROID!", b"nothing"] {
        assert!(make(junk, &program(b"x"), Vec::new(), &conf(), key).is_err());
        assert!(info::describe(junk).is_err());
    }
}

#[test]
fn wrong_contents_are_refused() {
    let p = program(b"x");
    let pack = |entries: &[cpio::Entry]| vendor(4, 2048, &[(1, cpio::write(entries).unwrap())]);
    let fail = |image: &[u8], p: &[u8]| make(image, p, Vec::new(), &conf(), key).err().unwrap();

    assert!(fail(
        &pack(&[plain("etc/omamobile-compatible", BOARD.as_bytes())]),
        &p
    )
    .contains("no /init"));
    assert!(
        fail(&pack(&[cpio::Entry::file("init", INIT.as_bytes())]), &p)
            .contains("omamobile-compatible")
    );
    let other = [
        cpio::Entry::file("init", INIT.as_bytes()),
        plain("etc/omamobile-compatible", b"google,other\n"),
    ];
    assert!(fail(&pack(&other), &p).contains("google,other"));

    let good = base_vendor();
    assert!(fail(&good, b"MZ not elf").contains("64-bit ELF"));
    let mut intel = p.clone();
    intel[18] = 62;
    assert!(fail(&good, &intel).contains("machine 62"));
    let mut dynamic = p.clone();
    dynamic[64] = 3;
    assert!(fail(&good, &dynamic).contains("dynamic loader"));
    assert!(fail(&good, &p[..100]).contains("program headers"));
}

#[test]
fn too_large_says_by_how_much() {
    let vendor = base_vendor();
    let small = make(&vendor, &program(b"x"), Vec::new(), &conf(), key).unwrap();
    // Noise does not compress, so this is certain to be too large
    let error = make(
        &vendor,
        &program(&noise(9_000_000)),
        Vec::new(),
        &conf(),
        || panic!("no key needed yet"),
    )
    .err()
    .unwrap();
    assert!(error.contains("bytes too large"), "{error}");
    let room = PARTITION - RESERVED;
    assert_eq!(small.free, Some(room - small.content));
    assert_eq!(avb::check_fits(room, PARTITION), Ok(0));
    assert!(avb::check_fits(room + 5, PARTITION)
        .unwrap_err()
        .contains(" 5 bytes too large"));
}

#[test]
fn same_key_same_bytes() {
    let p = program(&noise(50_000));
    let one = make(&base_vendor(), &p, Vec::new(), &conf(), key)
        .unwrap()
        .image;
    let two = make(&base_vendor(), &p, Vec::new(), &conf(), key)
        .unwrap()
        .image;
    assert!(one == two);
}

#[test]
fn lz4_round_trips() {
    let text = INIT.repeat(40);
    let long = [vec![7; 20 << 20], noise(1000), vec![0; 70_000]].concat();
    for data in [
        &b""[..],
        b"a",
        &[0; 12],
        &[0; 13],
        &[1; 300],
        text.as_bytes(),
        &noise(70_000),
        &long,
    ] {
        let packed = lz4::compress(data).unwrap();
        let (back, rest) = lz4::decompress(&packed, 64 << 20).unwrap();
        assert!(back == data && rest.is_empty());
        assert!(data.is_empty() || lz4::decompress(&packed, data.len() - 1).is_err());
    }
    // Better than the quick encoder, or it has no reason to exist
    assert!(
        lz4::compress(INIT.as_bytes()).unwrap().len()
            < lz4_flex::block::compress(INIT.as_bytes()).len()
    );
}

#[test]
fn device_conf_rules() {
    let good = conf_text();
    let fails = |from: &str, to: &str| {
        assert!(good.contains(from), "{from}");
        Conf::parse(&good.replace(from, to))
            .err()
            .unwrap_or_else(|| panic!("{to} was accepted"))
    };
    for name in ["efs", "boot_a", "init_boot_a", "persist", "userdata_b"] {
        assert!(fails("dtbo_b userdata", &format!("dtbo_b userdata {name}")).contains(name));
    }
    assert!(fails("UFS_RW=", "OTHER=").contains("UFS_RW"));
    assert!(
        fails("boot init_boot vendor_boot\"", "boot vendor_boot\"").contains("not supported yet")
    );
    assert!(fails("AVB_ROLLBACK_INDEX=", "OTHER=").contains("AVB_ROLLBACK_INDEX"));
    assert!(fails("=1783209600", "=+1783209600").contains("AVB_ROLLBACK_INDEX"));
    assert!(fails("2026-07-05", "2026-07-99").contains("AVB_SECURITY_PATCH"));
    assert!(fails("17.0.0", "17.0.0.1").contains("OS_VERSION"));
    assert!(fails("17.0.0", "200").contains("OS_VERSION"));
    assert!(fails("LEVEL=2026-07", "LEVEL=2026-13").contains("OS_PATCH_LEVEL"));
    assert!(fails("init_boot:0x800000", "init_boot:big").contains("AVB_FOOTERS"));
    assert!(fails("init_boot:0x800000", "init_boot:1 init_boot:2").contains("twice"));
    assert!(fails("=cheetah", "=$(reboot)").contains("not allowed"));
    assert!(fails("CODENAME=cheetah", "CODENAME=cheetah\nCODENAME=b").contains("twice"));
    assert!(fails("CODENAME=cheetah", "rm -rf").contains("KEY=value"));
    // No footer asked for: none is made, and no key is needed
    let bare = Conf::parse(&good.replace(" init_boot:0x800000", "")).unwrap();
    let made = make(&base_vendor(), &program(b"x"), Vec::new(), &bare, || {
        panic!("no key needed")
    })
    .unwrap();
    assert!(made.free.is_none() && made.image.len() == made.content);
    assert!(info::describe(&made.image)
        .unwrap()
        .contains("AVB footer: none"));
}

#[test]
fn keys() {
    assert!(avb::Key::from_pem("nonsense").is_err());
    assert_eq!(key().unwrap().to_pem().unwrap(), pem());
}

#[test]
fn added_files() {
    let p = program(b"x");
    let mut module = program(b"module");
    module[16] = 1; // ET_REL
    let files = || {
        vec![
            ("wifi/start.sh".to_string(), b"#!/bin/sh\n".to_vec()),
            ("wifi/modules/a-b.ko".into(), module.clone()),
            ("wifi/wpa".into(), p.clone()),
            ("wifi/modules/load".into(), b"a-b\n".to_vec()),
        ]
    };
    let image = |files| {
        make(
            &base_vendor(),
            &p,
            add::entries(files).unwrap(),
            &conf(),
            key,
        )
        .unwrap()
        .image
    };
    let one = image(files());
    let entries = ramdisk::unpack(Boot::parse(&one).unwrap().ramdisk).unwrap();
    let list: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.mode)).collect();
    // A folder always comes before what is in it, or the kernel drops that
    assert_eq!(
        list,
        [
            ("azulejo", 0o040755),
            ("azulejo/recovery", 0o100755),
            ("azulejo/wifi", 0o040755),
            ("azulejo/wifi/modules", 0o040755),
            ("azulejo/wifi/modules/a-b.ko", 0o100644),
            ("azulejo/wifi/modules/load", 0o100644),
            ("azulejo/wifi/start.sh", 0o100755),
            ("azulejo/wifi/wpa", 0o100755),
            ("init", 0o100755)
        ]
    );
    assert_eq!(
        cpio::last_file(&entries, "azulejo/wifi/modules/a-b.ko").unwrap(),
        module
    );
    // The order in which the computer lists them changes nothing
    let mut turned = files();
    turned.reverse();
    assert!(image(turned) == one);
}

#[test]
fn unsafe_added_files_are_refused() {
    let fail = |names: &[&str]| {
        let files = names
            .iter()
            .map(|n| (n.to_string(), b"x".to_vec()))
            .collect();
        add::entries(files)
            .err()
            .unwrap_or_else(|| panic!("{names:?} was accepted"))
    };
    for bad in [
        "",
        "/init",
        "../init",
        "a/../../init",
        "a//b",
        "a/",
        "./a",
        ".git/x",
        "a\\b",
        "c:x",
        "a b",
        "a\nb",
        "a\0b",
        "caf\u{e9}",
    ] {
        assert!(fail(&[bad]).contains("cannot add"), "{bad:?}");
    }
    assert!(fail(&["recovery"]).contains("recovery program's place"));
    assert!(fail(&["recovery/x"]).contains("both a file and a folder"));
    assert!(fail(&["a", "a"]).contains("twice"));
    assert!(fail(&["a", "a/b"]).contains("both a file and a folder"));
    let script = vec![("s".to_string(), b"#!/bin/sh\r\n".to_vec())];
    assert!(add::entries(script)
        .unwrap_err()
        .contains("Windows line endings"));
}

#[test]
fn too_much_added_is_refused() {
    let big = add::entries(vec![("big".into(), noise(9_000_000))]).unwrap();
    let error = make(&base_vendor(), &program(b"x"), big, &conf(), || {
        panic!("no key needed yet")
    })
    .err()
    .unwrap();
    assert!(error.contains("bytes too large"), "{error}");
}
