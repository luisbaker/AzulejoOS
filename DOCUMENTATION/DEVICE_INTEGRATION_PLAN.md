# AzulejoOS device integration plan

This plan follows the AzulejoOS path from an app to a service, its device backend and the hardware. It records the current implementation, the next change and its acceptance checks. Track task ownership and dependencies through the [engineering backlog](TASKS/BACKLOG.md) and [agent board](AI/AGENT_STATUS.md).

## What the evidence covers

The source baseline for this plan is `bd93dbd`. **Implemented** means there is a path in that revision. **CI-tested** means a linked run exercised the named path. **Hardware-verified** applies only to the device and operation in a cited report. **Proposed** describes work still to be done.

The [system run for the image profile change](https://github.com/luisbaker/AzulejoOS/actions/runs/52025187424) passed the workspace test jobs and booted the ARM64 system image in a container with a virtual display. The [device log](../device/cheetah/README.md) records physical boot, display and touch on the Pixel 7 Pro. The [modem report](../docs/MODEM.md) records mobile data on a physical SIM and registration on an eSIM, with other profile and network combinations still open. Keep container boot, physical boot and subsystem results separate when reporting support.

## 1. Boot, kernel, device profile and artifacts

**Current implementation.** The current boot chain includes the phone bootloader, kernel and recovery, systemd provisioning, and the owner session. [The build](../system/build) consumes a kernel artifact, and [the image recipe](../system/build-inside) assembles the reference device's filesystem. [The workflow](../.github/workflows/system.yml) selects a specific kernel run and publishes a target-named image with a checksum and package list. [The device descriptor](../device/cheetah/device.json) records identity, device tree compatibility, the device package and the audio profile. [Profile validation](../system/image-profile) checks the selected target against the kernel artifact before image assembly. [The audio profile](../device/cheetah/audio.json) is installed by the image recipe. The complete device profile is proposed in the [multi-device contract](MULTI_DEVICE_ARCHITECTURE.md).

**First increment.** Extend target selection to resolve the kernel revision, required modules and device tree, firmware extraction rules, and boot and recovery formats. Emit that identity and the matched artifact revisions in the build output. Start with the reference target and exercise a second profile as a validation fixture. Keep per-device configuration separate from reusable SoC drivers and daemon backends. [TSK-020 and TSK-036](TASKS/BACKLOG.md#milestone-3-m3--true-multi-device-architecture--hardware-parity)

**Acceptance.** The reference image still builds. Missing profile fields and mismatched boot or kernel artifacts fail before image assembly or installing. A second fixture resolves without changes in shared crates. Physical boot, display, touch and recovery each get a result on every device claimed as supported.

## 2. GPU, display and shell

**Current implementation.** Mesa supplies user-space GPU drivers. The kernel supplies DRM/KMS, and labwc presents Wayland to the shell and apps. [The session](../system/files/bin/azulejo-session) handles display handoff and a software-rendering fallback. [The desktop launcher](../system/files/bin/azulejo-desktop) currently sets the display scale in the shared script. The CI compositor runs on a virtual output.

**First increment.** Move panel mode, scale and orientation into the device integration contract. Record whether the compositor chose the accelerated or software renderer. Keep app and SDK behavior behind their existing Wayland and Slint interfaces.

**Acceptance.** CI verifies profile application and shell usability with a virtual display. Device tests record named renderer, panel mode, touch alignment, lock and wake. A software compositor result and a hardware-accelerated result each have their own status.

## 3. Service lifecycle and IPC

**Current implementation.** [Systemd units](../system/files/units/) control the privileged daemons and provisioning. [The desktop launcher](../system/files/bin/azulejo-desktop) runs the shell, power service and permission broker in the owner session. [Service protocols](../docs/SERVICES.md) use Unix sockets with subsystem-specific framing and state. [The system test](../system/test) exercises shell restart while the compositor and an app remain alive.

**First increment.** Use the [service ownership guide](../docs/SERVICES.md#service-ownership-and-boot) to record the owner, client, privilege, protocol version, restart behavior and unavailable state for each service being ported. Use the existing IPC and expose a small capabilities response where the current protocol needs one. Place board detection in the integration layer or its backend.

**Acceptance.** A fake backend can announce an unavailable resource and a supported capability. A client gets a stable error for an unsupported operation, reconnects after service restart and refreshes its state. Startup dependencies and the shell restart regression pass in the container.

## 4. App permissions and isolation

**Current implementation.** [The sandbox](../crates/sandbox/src/lib.rs) uses Linux restrictions and the [permission broker](../crates/system/src/broker.rs) identifies a sandboxed app from its per-run socket. [Package dispatch](../crates/azulejo/src/packages.rs) places third-party apps and the built-in Browser behind this path. Other built-in apps retain direct owner-session access. Some declared permissions still lack broker operations. [Current contract](../docs/SECURITY.md) · [TSK-012 and TSK-013](TASKS/BACKLOG.md#milestone-2-m2--ux-craft-core-apps--cross-app-platform)

**First increment.** Add one missing broker operation with a clear app-facing SDK method and one resource owner. Move one consumer through that path before expanding coverage.

**Acceptance.** Test an allowed request, a denied request, an undeclared permission, and revocation where the operation can be granted. A sandboxed app has access to its app socket, and the owner socket and devices outside its policy remain inaccessible. Start with fake service data and repeat the user flow in the image.

## 5. Modem, SIM subscriptions and eSIM

**Current implementation.** [The service](../crates/modem/src/service.rs) selects and stores SIM preferences by modem index. [Settings](../shell/ui/settings.slint) switches lines on or off, selects a data line, and has a shared choice for calls and texts. The [modem trait](../crates/modem/src/modem.rs) abstracts the radio, with [Shannon](../crates/modem/src/shannon/mod.rs) as the current implementation. [The eSIM report](../docs/ESIM.md) records profile operations through `lpac`. The Settings eSIM page shows a placeholder for profile management. Phone results cover specific profiles and networks. Simultaneous lines with switching, persistence and recovery still need end-to-end verification.

**First increment.** Model the physical slot or eUICC port, the subscription and the active modem line as distinct objects. Keep a stable local subscription reference and migrate saved preferences only where their mapping is known. Then put profile listing and switching behind a modem-owned transport so the modem daemon and profile management cannot compete for the same channel. Add display names and prompts for operations that switch an active line before extending provisioning. Report MEP support from a verified backend capability. [Existing eSIM UX plan](../docs/ESIM.md#the-screen)

**Acceptance.** A simulator covers card replacement in the same slot, slot changes, service restart, a missing or disabled preferred line, and loss of registration during a switch. On test hardware, record physical SIM plus eSIM standby, switching data, disabling either line, and persistence across a restart. Profile management tests use controlled test profiles. Only claim dual eSIM after two profiles are enabled and both register concurrently under the tested hardware and carrier conditions.

## 6. NFC

**Current implementation.** The [reference device overlay](../base/device/cheetah/overlays/nfc-test.dtso) records controller bring-up work. [Settings](SETTINGS_SPEC.md) and [the roadmap](../docs/ROADMAP.md) list NFC control and tag reading as pending. The overlay is source evidence for bring-up, with no integrated tag or card-emulation result.

**First increment.** Select a device profile and kernel backend that exposes the controller. Give controller access to a single system service. Expose availability, enable state and a read-only NDEF event path to the owner session. Display or offer to open recognized text and URL tags through the shell, with application access routed through the broker if added.

**Acceptance.** Unknown hardware reports unavailable. Disabling NFC stops polling and tag events. On the reference phone, a known text tag and URL tag each show a correctly parsed result, and an unreadable or unsupported tag shows a normal error. Track tag writing and card emulation as separate capabilities. [TSK-038](TASKS/BACKLOG.md#milestone-3-m3--true-multi-device-architecture--hardware-parity)

## 7. Audio and power

**Current implementation.** [The audio daemon](../crates/audio/src/service.rs) and [the device profile](../device/cheetah/audio.json) work with PipeWire and ALSA routing. The [audio report](../docs/AUDIO.md) records loudspeaker playback and remaining call-route work. [The power service](../crates/power/src/main.rs) and [its contract](../docs/POWER.md) cover display blanking and sleep policy. The container exercises screen off and on with a virtual output.

**First increment.** Define the call route transitions between the modem and audio services and implement one usable earpiece and microphone route with the reference audio backend. Keep the hardware controls in the profile or backend. Track display blanking, suspend and wake as distinct events with separate recorded causes.

**Acceptance.** A fake audio backend checks route selection and restores media routing after a call. Device testing confirms both directions of call audio, microphone mute and route restoration. Power tests record suspend and timed wake separately from display blanking, with modem and alarm wake results tracked independently.

## 8. Recovery and updates

**Current implementation.** [Recovery](../recovery/README.md) installs over USB and checks the image digest. [The updater](../crates/updater/src/verify.rs) hashes staged images, while [the update design](../docs/UPDATES.md) describes authenticated release metadata, boot confirmation, automatic rollback and migrations as target work.

**First increment.** Tie image metadata to the selected device profile and release identity before installation. Use established signature verification for release metadata. Document who owns boot confirmation and the known-good system selection before enabling automatic update installation. Start with a recovery or virtual image workflow that preserves test user data.

**Acceptance.** Wrong-target, unsigned and altered test updates are rejected before writes. An interrupted update leaves the last known-good image bootable. CI can simulate an unconfirmed boot, rollback and data retention, with a matching hardware result recorded before release. [TSK-018, TSK-022 and TSK-025](TASKS/BACKLOG.md#milestone-4-m4--v10-ecosystem-signed-ota--persistence)

## Implementation order

1. Build an AzulejoOS root filesystem from pinned source inputs. Boot the ARM64 base in a virtual machine from our own bootstrap and record its package and source revisions. Track each inherited dependency in the [dependency inventory](../docs/OURS.md).
2. Integrate the Pixel 7 Pro profile with the independent base and publish a matched kernel, boot, recovery and system image. Record a physical baseline for boot, recovery, display and touch.
3. Verify dual-line basics, call audio, and suspend and wake. Keep the service contracts shared while separating device behavior into backends and profiles.
4. Use those contracts for local eSIM management and read-only NFC. Add broker operations and app isolation a resource at a time.
5. Bring up ARM32 as a separate build and boot target. Repeat the boot and service acceptance tests on a second real device. Report unsupported features per device and treat signed update and rollback as separate release gates.
