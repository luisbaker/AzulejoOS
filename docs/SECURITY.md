# Security architecture and roadmap

AzulejoOS is currently in early bring-up. This document states honestly what is *not* protected yet, and the concrete architecture required before daily use.

## Current state (honest baseline)

- **Storage:** unencrypted ext4. Anyone with physical access or recovery access can read user files.
- **Apps:** those the owner installs run in a sandbox (section 2). Those that come with the system run as the owner's Linux user with full access to `~/.config`, `~/.local`, and the services' sockets.
- **Boot:** the phone's bootloader is unlocked; boot images use a public test signature that verifies nothing.
- **Rootfs:** writable system image.
- **Debugging:** root SSH over USB (`azulejo-debug.socket`) is off by default and activates only if the owner places an authorized SSH key in `/home/.azulejo/debug/authorized_keys` ([DEBUG.md](DEBUG.md)). Never ship pre-installed keys, and disable USB debug while the screen is locked in release builds.

## Security milestones before daily use

### 1. Storage encryption unlocked by PIN

- Encrypt user data (LUKS2 / fscrypt) with a key derived from the owner's PIN and bound to the phone's hardware security chip (Titan M2 on Pixel 7 Pro) where supported.
- Enforce wrong-PIN rate limiting in hardware so a reboot cannot reset the retry counter.
- Keep only what is needed before first unlock (boot, emergency calls, lock screen, alarms) outside encrypted user storage.

### 2. App sandbox and permissions

**Written, and tried in the real image on a computer; not yet on the phone.** It covers apps the owner installs (`~/.local/share/azulejo/apps`). The apps that come with the system still run as the owner, with everything the owner has.

**What an app may ask for** is a fixed list in [`azulejo.json`](SDK.md#permissions). An app that declares nothing gets nothing, and a word that isn't on the list makes the package invalid.

**How an installed app starts**

1. Start runs `azulejo-sandbox ID`, never the app's program. So does its desktop entry.
2. That asks `azulejo-system` what the app may have. Pictures, files, camera and microphone are part of the sandbox, so the owner is asked about them now, before the app runs.
3. It becomes [bubblewrap](https://github.com/containers/bubblewrap), which builds a file system for the app in new namespaces and starts the program there.

If any step fails (no bubblewrap, no permission service, no Landlock, a compositor that can't keep an app apart) it ends with an error and **the app doesn't start**. There is no second way.

Why bubblewrap: it is small, does this one job, needs no root here and is used by many systems. A launcher of our own would have to get the same dozen steps right, with nobody else looking.

| What keeps the app in | What it does |
| --- | --- |
| Mount namespace | It sees `/usr` read only, a few files of `/etc`, its own program, its own data and an empty home. The modem's files and firmware are covered. The rest isn't there |
| User, process, IPC, host name and cgroup namespaces | It sees only its own processes, has no capabilities, and can't make more namespaces |
| Network namespace | Without "internet" there is no network at all, not even the phone's own address |
| `no_new_privs` | No program gives it more rights, `setuid` ones included |
| Landlock (scopes) | No sockets that have a name but no file, and no signals to others. These matter when the internet is allowed |
| seccomp | No `ptrace`, `mount`, `bpf`, `io_uring`, kernel keys, new namespaces, raw or unusual sockets, and no typing into a terminal |
| `wp_security_context_v1` | labwc gives it a window and touch, but no pictures of the screen, no pretended keys, no list of windows and nothing that covers the others |
| Devices | Only the graphics chip's drawing node. Camera and recording nodes when allowed |

The kernel in our image has all of these (`USER_NS`, `SECCOMP_FILTER`, `SECURITY_LANDLOCK` in the settings of the build that `system.yml` uses, and Landlock's scopes since Linux 6.12).

**Who is asking.** All apps share the owner's user id, so that says nothing. `azulejo-system` makes a new socket for each run of an app and puts it into that sandbox alone. What comes in there is from that app; a request has no field for a name, and one that sends a name is refused. The socket for the owner's programs is in no sandbox.

**The owner's answer.** Start draws the question, over everything, with the app's id under its name. A touch in the first 0.7 seconds doesn't count. The answer is kept in `~/.local/share/azulejo/permissions.json`, which no app sees, and is read again for every request. Settings > Privacy & security > App permissions shows and changes it. Taking back something that is part of the sandbox (internet, pictures, files, camera, microphone) ends the app at once. Without an answer for a minute it is a no, but only for that run.

**What remains open**

- **The built-in Browser is sandboxed.** Other built-in apps still run outside the sandbox under the owner account and can reach owner-session services directly. [Built-in sandbox selection](../crates/azulejo/src/packages.rs)
- Declared but not possible yet for installed apps: calls, texts, position and alarms. The service refuses them.
- **Background isn't enforced:** an app goes on until it is closed, also without that permission.
- The internet is all or nothing, and includes the local network and the phone's own TCP ports. Only debugging over the cable has one (off until the owner turns it on), and it wants a key.
- Pictures and files are all or nothing: there is no picker that gives an app one file.
- An app with the microphone gets the recording device itself. There is no light that says it is in use, and no sound out of an installed app.
- An app can draw a window that looks like another app, or like a question. It gets no permission that way, but it can ask for a password.
- The kernel is a large thing to trust: a hole in it, or in the graphics driver, leads out.
- There is no limit on memory, processor or storage.
- Alarms, notifications, audio, Bluetooth and the modem still believe the name a program sends them. Only the owner's own programs reach them.

### 3. Signed packages and verified updates

**Written.** A `.azl` is a zip with the developer's public key and an Ed25519ph signature after it, made with [ed25519-dalek](https://docs.rs/ed25519-dalek).

- `azulejo key` makes the key, once, in the developer's own settings folder (`developer.key`, readable only by them). `azulejo package` refuses to work without one, or with one others can read (on Windows the folder's own rights protect it, and that isn't checked).
- `azulejo install` copies the package, checks the signature of the copy, and only then reads the zip. It refuses paths that lead out, links, more than 2000 files and more than 200 MB, counted while unpacking.
- The first key of an app is remembered, also after it is removed, because what it stored stays. Another key is refused; `azulejo remove ID --data` erases the app, its data and its key.
- Ids that start with `azulejo.` are the system's and can't be installed.

**What remains open:** a signature says that two packages come from the same developer, not who that is. There is no list of known developers, no way to replace a lost or stolen key, and an older version can be installed over a newer one. System updates are verified with AzulejoOS release keys before flashing ([UPDATES.md](UPDATES.md)); a store index isn't there yet.

### 4. Hardened system services and boot

- **Read-only system partition** (dm-verity / squashfs or read-only ext4) with writable state isolated to the user/data partition.
- **Least-privilege daemons:** drop root capabilities (`CapabilityBoundingSet`, `NoNewPrivileges`, `ProtectSystem=strict`, dedicated service users) in `azulejo-modemd` and future system daemons.
- **Verified boot with owner-enrolled keys** on phones that support custom AVB keys (such as Pixel devices).
- **Network & lock-screen privacy:** randomized Wi-Fi MAC per network, DNS-over-TLS option, hiding sensitive notification text on the lock screen, and blocking USB data access while locked.

### 5. Independent review

Before recommending AzulejoOS for everyday personal use, run an external security review covering recovery, encryption, IPC boundaries, modem parsing, and update verification.
