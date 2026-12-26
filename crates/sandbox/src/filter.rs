// SPDX-License-Identifier: MIT
//! The calls to the kernel an app can't make. Those it has no use for and that
//! were behind most ways out of a sandbox; the namespaces do the rest.

use std::{collections::BTreeMap, io};

use seccompiler::{BpfProgram, SeccompAction, SeccompCmpArgLen::Dword, SeccompCmpOp::{Eq, MaskedEq, Ne}, SeccompCondition, SeccompFilter, SeccompRule};

type Rules = BTreeMap<i64, Vec<SeccompRule>>;

/// Two programs: one refuses, the other says that `clone3` doesn't exist, as
/// its flags can't be looked at. The C library then uses `clone`.
pub fn programs(internet: bool) -> io::Result<Vec<Vec<u8>>> {
    let not_there: Rules = [(libc::SYS_clone3, vec![])].into();
    [(refused(internet).map_err(io::Error::other)?, libc::EPERM), (not_there, libc::ENOSYS)].into_iter().map(|(rules, error)| {
        let arch = std::env::consts::ARCH.try_into().map_err(io::Error::other)?;
        let filter = SeccompFilter::new(rules, SeccompAction::Allow, SeccompAction::Errno(error as u32), arch).map_err(io::Error::other)?;
        let program: BpfProgram = filter.try_into().map_err(io::Error::other)?;
        // As the kernel's struct sock_filter.
        Ok(program.iter().flat_map(|i| [&i.code.to_ne_bytes()[..], &[i.jt, i.jf], &i.k.to_ne_bytes()].concat()).collect())
    }).collect()
}

fn refused(internet: bool) -> Result<Rules, seccompiler::BackendError> {
    let mut r: Rules = [
        libc::SYS_ptrace, libc::SYS_process_vm_readv, libc::SYS_process_vm_writev, libc::SYS_kcmp, libc::SYS_pidfd_getfd,
        libc::SYS_keyctl, libc::SYS_add_key, libc::SYS_request_key,
        libc::SYS_bpf, libc::SYS_perf_event_open, libc::SYS_userfaultfd,
        libc::SYS_io_uring_setup, libc::SYS_io_uring_enter, libc::SYS_io_uring_register, // goes around this filter
        libc::SYS_mount, libc::SYS_umount2, libc::SYS_pivot_root, libc::SYS_chroot, libc::SYS_unshare, libc::SYS_setns,
        libc::SYS_open_tree, libc::SYS_move_mount, libc::SYS_fsopen, libc::SYS_fsconfig, libc::SYS_fsmount, libc::SYS_fspick, libc::SYS_mount_setattr,
        libc::SYS_open_by_handle_at, libc::SYS_name_to_handle_at,
        libc::SYS_init_module, libc::SYS_finit_module, libc::SYS_delete_module, libc::SYS_kexec_load,
        libc::SYS_reboot, libc::SYS_swapon, libc::SYS_swapoff, libc::SYS_acct, libc::SYS_quotactl, libc::SYS_syslog,
    ].into_iter().map(|n| (n, vec![])).collect();
    let is = |arg, op, value| SeccompCondition::new(arg, Dword, op, value);
    // No new namespaces.
    r.insert(libc::SYS_clone, [libc::CLONE_NEWNS, libc::CLONE_NEWCGROUP, libc::CLONE_NEWUTS, libc::CLONE_NEWIPC, libc::CLONE_NEWUSER, libc::CLONE_NEWPID, libc::CLONE_NEWNET].into_iter()
        .map(|flag| SeccompRule::new(vec![is(0, MaskedEq(flag as u64), flag as u64)?])).collect::<Result<_, _>>()?);
    // Typing into the terminal it was started from.
    r.insert(libc::SYS_ioctl, vec![SeccompRule::new(vec![is(1, Eq, 0x5412)?])?, SeccompRule::new(vec![is(1, Eq, 0x541c)?])?]);
    // Kinds of sockets. Netlink is for the C library to find its addresses.
    let kinds: &[i32] = if internet { &[libc::AF_UNIX, libc::AF_INET, libc::AF_INET6, libc::AF_NETLINK] } else { &[libc::AF_UNIX] };
    let mut sockets = vec![SeccompRule::new(kinds.iter().map(|k| is(0, Ne, *k as u64)).collect::<Result<_, _>>()?)?];
    if internet { sockets.push(SeccompRule::new(vec![is(0, Eq, libc::AF_NETLINK as u64)?, is(2, Ne, 0)?])?) }
    r.insert(libc::SYS_socket, sockets);
    Ok(r)
}

#[cfg(test)]
mod tests {
    #[test]
    fn they_compile() {
        for internet in [false, true] {
            let p = super::programs(internet).unwrap();
            assert!(p.len() == 2 && p.iter().all(|p| !p.is_empty() && p.len() % 8 == 0));
        }
    }
}
