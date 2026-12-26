// SPDX-License-Identifier: MIT
//! Verifies that all 7 AzulejoOS system daemon units in `system/files/units/`
//! enforce least-privilege systemd hardening without breaking IPC or hardware
//! access.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Parsed systemd unit file grouped by section name.
#[derive(Debug, Default)]
struct UnitFile {
    sections: BTreeMap<String, Vec<(String, String)>>,
}

impl UnitFile {
    fn parse(path: &Path) -> Self {
        let content = fs::read_to_string(path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
        let mut unit = UnitFile::default();
        let mut current_section: Option<String> = None;

        for (idx, raw_line) in content.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let name = line[1..line.len() - 1].trim().to_string();
                assert!(
                    !name.is_empty(),
                    "{}:{}: empty section header",
                    path.display(),
                    idx + 1
                );
                unit.sections.entry(name.clone()).or_default();
                current_section = Some(name);
                continue;
            }
            let (key, value) = line.split_once('=').unwrap_or_else(|| {
                panic!(
                    "{}:{}: expected key=value directive, got {line:?}",
                    path.display(),
                    idx + 1
                )
            });
            let section = current_section.as_ref().unwrap_or_else(|| {
                panic!(
                    "{}:{}: directive {key:?} outside any section",
                    path.display(),
                    idx + 1
                )
            });
            unit.sections
                .entry(section.clone())
                .or_default()
                .push((key.trim().to_string(), value.trim().to_string()));
        }

        unit
    }

    fn values(&self, section: &str, key: &str) -> Vec<&str> {
        self.sections
            .get(section)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|(k, _)| k == key)
                    .map(|(_, v)| v.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn single(&self, section: &str, key: &str, unit_name: &str) -> Option<&str> {
        let vals = self.values(section, key);
        assert!(
            vals.len() <= 1,
            "{unit_name}: expected at most one {key}= in [{section}], found {}",
            vals.len()
        );
        vals.into_iter().next()
    }
}

fn units_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("system/files/units")
}

fn parse_memory_mib(raw: &str) -> Option<u64> {
    let digits = raw.strip_suffix('M')?;
    let mib: u64 = digits.parse().ok()?;
    (mib > 0).then_some(mib)
}

fn token_set(raw: &str) -> BTreeSet<&str> {
    raw.split_whitespace().collect()
}

struct ExpectedDaemonPolicy {
    unit: &'static str,
    runtime_dir: &'static str,
    state_dir: Option<&'static str>,
    wheel_group: bool,
    private_devices: bool,
    protect_kernel_tunables: bool,
    capabilities: &'static [&'static str],
    address_families: &'static [&'static str],
    max_memory_mib: u64,
}

const DAEMON_POLICIES: &[ExpectedDaemonPolicy] = &[
    ExpectedDaemonPolicy {
        unit: "azulejo-modemd.service",
        runtime_dir: "azulejo-modem",
        state_dir: Some("azulejo"),
        wheel_group: true,
        private_devices: false,
        protect_kernel_tunables: true,
        capabilities: &["CAP_NET_ADMIN", "CAP_NET_RAW"],
        address_families: &["AF_UNIX", "AF_NETLINK", "AF_PACKET", "AF_INET", "AF_INET6"],
        max_memory_mib: 128,
    },
    ExpectedDaemonPolicy {
        unit: "azulejo-audiod.service",
        runtime_dir: "azulejo-audio",
        state_dir: Some("azulejo-audio"),
        wheel_group: true,
        private_devices: false,
        protect_kernel_tunables: true,
        capabilities: &["CAP_SETUID", "CAP_SETGID", "CAP_DAC_READ_SEARCH"],
        address_families: &["AF_UNIX"],
        max_memory_mib: 64,
    },
    ExpectedDaemonPolicy {
        unit: "azulejo-btd.service",
        runtime_dir: "azulejo-bluetooth",
        state_dir: Some("azulejo-bluetooth"),
        wheel_group: true,
        private_devices: true,
        protect_kernel_tunables: true,
        capabilities: &[],
        address_families: &["AF_UNIX", "AF_BLUETOOTH"],
        max_memory_mib: 64,
    },
    ExpectedDaemonPolicy {
        unit: "azulejo-sensord.service",
        runtime_dir: "azulejo-sensors",
        state_dir: None,
        wheel_group: true,
        private_devices: false,
        protect_kernel_tunables: false,
        capabilities: &[],
        address_families: &["AF_UNIX"],
        max_memory_mib: 64,
    },
    ExpectedDaemonPolicy {
        unit: "azulejo-alarmd.service",
        runtime_dir: "azulejo-alarms",
        state_dir: Some("azulejo"),
        wheel_group: true,
        private_devices: true,
        protect_kernel_tunables: false,
        capabilities: &[],
        address_families: &["AF_UNIX"],
        max_memory_mib: 64,
    },
    ExpectedDaemonPolicy {
        unit: "azulejo-notifyd.service",
        runtime_dir: "azulejo-notifications",
        state_dir: Some("azulejo"),
        wheel_group: true,
        private_devices: true,
        protect_kernel_tunables: true,
        capabilities: &[],
        address_families: &["AF_UNIX"],
        max_memory_mib: 64,
    },
    ExpectedDaemonPolicy {
        unit: "azulejo-updated.service",
        runtime_dir: "azulejo-updater",
        state_dir: Some("azulejo-updater"),
        wheel_group: false,
        private_devices: true,
        protect_kernel_tunables: true,
        capabilities: &[],
        address_families: &["AF_UNIX"],
        max_memory_mib: 128,
    },
];

#[test]
fn all_seven_daemons_have_required_systemd_hardening() {
    let dir = units_dir();
    assert_eq!(DAEMON_POLICIES.len(), 7);

    let baseline_yes = [
        "NoNewPrivileges",
        "ProtectHome",
        "PrivateTmp",
        "ProtectKernelModules",
        "ProtectKernelLogs",
        "ProtectControlGroups",
        "ProtectHostname",
        "ProtectClock",
        "RestrictRealtime",
        "RestrictSUIDSGID",
        "RestrictNamespaces",
        "LockPersonality",
        "MemoryDenyWriteExecute",
    ];

    for policy in DAEMON_POLICIES {
        let path = dir.join(policy.unit);
        let unit = UnitFile::parse(&path);

        assert!(
            unit.sections.contains_key("Unit")
                && unit.sections.contains_key("Service")
                && unit.sections.contains_key("Install"),
            "{}: missing standard [Unit]/[Service]/[Install] section",
            policy.unit
        );

        assert_eq!(
            unit.single("Service", "ProtectSystem", policy.unit),
            Some("strict"),
            "{}: ProtectSystem must be strict",
            policy.unit
        );
        assert_eq!(
            unit.single("Service", "SystemCallArchitectures", policy.unit),
            Some("native"),
            "{}: SystemCallArchitectures must be native",
            policy.unit
        );

        for directive in baseline_yes {
            assert_eq!(
                unit.single("Service", directive, policy.unit),
                Some("yes"),
                "{}: {directive}=yes is required",
                policy.unit
            );
        }

        let expected_tunables = if policy.protect_kernel_tunables {
            "yes"
        } else {
            "no"
        };
        assert_eq!(
            unit.single("Service", "ProtectKernelTunables", policy.unit),
            Some(expected_tunables),
            "{}: ProtectKernelTunables must be {expected_tunables}",
            policy.unit
        );

        if policy.private_devices {
            assert_eq!(
                unit.single("Service", "PrivateDevices", policy.unit),
                Some("yes"),
                "{}: PrivateDevices=yes is required",
                policy.unit
            );
        } else {
            assert_ne!(
                unit.single("Service", "PrivateDevices", policy.unit),
                Some("yes"),
                "{}: PrivateDevices=yes would hide required /dev nodes",
                policy.unit
            );
        }

        assert_eq!(
            unit.single("Service", "RuntimeDirectory", policy.unit),
            Some(policy.runtime_dir),
            "{}: RuntimeDirectory mismatch",
            policy.unit
        );
        assert_eq!(
            unit.single("Service", "RuntimeDirectoryMode", policy.unit),
            Some("0755"),
            "{}: RuntimeDirectoryMode must be 0755",
            policy.unit
        );
        assert_eq!(
            unit.single("Service", "StateDirectory", policy.unit),
            policy.state_dir,
            "{}: StateDirectory mismatch",
            policy.unit
        );

        if policy.wheel_group {
            assert_eq!(
                unit.single("Service", "SupplementaryGroups", policy.unit),
                Some("wheel"),
                "{}: SupplementaryGroups=wheel is required for IPC socket group ownership",
                policy.unit
            );
        }

        assert_eq!(
            unit.single("Service", "AmbientCapabilities", policy.unit),
            Some(""),
            "{}: AmbientCapabilities must be empty",
            policy.unit
        );

        let cap_raw = unit
            .single("Service", "CapabilityBoundingSet", policy.unit)
            .unwrap_or_else(|| panic!("{}: CapabilityBoundingSet must be set", policy.unit));
        let expected_caps: BTreeSet<&str> = policy.capabilities.iter().copied().collect();
        assert_eq!(
            token_set(cap_raw),
            expected_caps,
            "{}: CapabilityBoundingSet mismatch",
            policy.unit
        );

        let af_raw = unit
            .single("Service", "RestrictAddressFamilies", policy.unit)
            .unwrap_or_else(|| panic!("{}: RestrictAddressFamilies must be set", policy.unit));
        let expected_af: BTreeSet<&str> = policy.address_families.iter().copied().collect();
        assert_eq!(
            token_set(af_raw),
            expected_af,
            "{}: RestrictAddressFamilies mismatch",
            policy.unit
        );

        let syscall_filters = unit.values("Service", "SystemCallFilter");
        assert!(
            syscall_filters.contains(&"@system-service"),
            "{}: SystemCallFilter=@system-service is required",
            policy.unit
        );

        let mem_raw = unit
            .single("Service", "MemoryMax", policy.unit)
            .unwrap_or_else(|| panic!("{}: MemoryMax must be set", policy.unit));
        let mem_mib = parse_memory_mib(mem_raw)
            .unwrap_or_else(|| panic!("{}: invalid MemoryMax={mem_raw:?}", policy.unit));
        assert!(
            mem_mib <= policy.max_memory_mib,
            "{}: MemoryMax={mem_mib}M exceeds expected cap {}M",
            policy.unit,
            policy.max_memory_mib
        );

        // ReadWritePaths pointing into /sys breaks systemd-nspawn where /sys is read-only.
        for rw in unit.values("Service", "ReadWritePaths") {
            for entry in rw.split_whitespace() {
                let clean = entry.trim_start_matches('-');
                assert!(
                    !clean.starts_with("/sys"),
                    "{}: ReadWritePaths={entry} breaks read-only /sys in systemd-nspawn",
                    policy.unit
                );
            }
        }
    }
}
