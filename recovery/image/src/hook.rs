// SPDX-License-Identifier: MIT
//! Edits the base's `/init` so that it starts the recovery.
//!
//! Each edit needs its place in the script to be there exactly once. If the
//! base changes, this fails instead of making an image that does not work.

use crate::Result;

/// Defines `azulejo_main`, which never returns.
pub const SCRIPT: &str = include_str!("../hook.sh");

/// Set by the recovery: the script must not crash the phone while it shows.
const GUARD: &str = "[ -e /run/azulejo-recovery ] && exit 0\n";

const ROOT_COMMENT: &str = "# A requested NFS root must not silently fall through";
const ROOT_IF: &str = "\nif [ -s /etc/omamobile-nfsroot ]; then\n  boot_nfs\n";
const ROOT_CALL: &str = "\nelse\n  boot_root\nfi\n";
const USB_LOOP: &str = "\n  for i in $(seq 1 45); do\n";
const USB_CRASH: &str = "\n  echo c > /proc/sysrq-trigger\n) &\n";

/// Where `anchor` is, if it is there exactly once.
fn once(text: &str, anchor: &str, what: &str) -> Result<usize> {
    let mut places = text.match_indices(anchor);
    match (places.next(), places.next()) {
        (Some((at, _)), None) => Ok(at),
        (None, _) => Err(format!(
            "cannot hook this /init: {what} is not there (the base changed?)"
        )),
        _ => Err(format!(
            "cannot hook this /init: {what} is there more than once (the base changed?)"
        )),
    }
}

pub fn hook(init: &str) -> Result<String> {
    hook_with(init, SCRIPT)
}

/// `hook` with another script, for tests.
pub fn hook_with(init: &str, script: &str) -> Result<String> {
    // A Windows checkout may have added carriage returns, which sh rejects
    let script = script.replace("\r\n", "\n");
    once(&script, "azulejo_main()", "azulejo_main() in hook.sh")?;
    if init.contains('\r') {
        return Err("this /init has Windows line endings, so it cannot run: the base was packed from a Windows checkout".into());
    }
    if init.contains("azulejo") {
        return Err("this /init already has the hook: give the base's own image".into());
    }

    let usb_loop = once(init, USB_LOOP, "the loop that waits for a USB host")?;
    let crash = once(init, USB_CRASH, "the crash after no USB host")?;
    once(init, "/proc/sysrq-trigger", "the use of sysrq-trigger")?;
    let comment = once(init, ROOT_COMMENT, "the comment before the final boot_root")?;
    let root_if = once(init, ROOT_IF, "the test for an NFS root")?;
    let call = once(init, ROOT_CALL, "the final boot_root call")?;
    if !(usb_loop < crash && crash < comment && comment < root_if && root_if < call) {
        return Err(
            "cannot hook this /init: its parts are in another order (the base changed?)".into(),
        );
    }
    if init[usb_loop..crash].contains("\n)") {
        return Err(
            "cannot hook this /init: the USB wait and the crash are not in one subshell".into(),
        );
    }

    // The script goes on the line of the comment, which must start one
    if !init[..comment].ends_with('\n') {
        return Err("cannot hook this /init: the comment before the final boot_root moved".into());
    }
    let in_loop = usb_loop + USB_LOOP.len();
    let before_crash = crash + 1;
    let call_line = call + "\nelse\n".len();
    let after_call = call_line + "  boot_root\n".len();
    Ok([
        &init[..in_loop],
        "    ",
        GUARD,
        &init[in_loop..before_crash],
        "  ",
        GUARD,
        &init[before_crash..comment],
        script.trim_end(),
        "\n",
        &init[comment..call_line],
        "  azulejo_main\n",
        &init[after_call..],
    ]
    .concat())
}
