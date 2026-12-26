# System architecture comparison with AOSP

This comparison follows an operation from an app to a service, a device backend and the hardware. It uses Android Open Source Project (AOSP) as a reference for interface boundaries and test coverage. The proposed steps use the existing AzulejoOS stack and refer to tasks in the [engineering backlog](TASKS/BACKLOG.md).

## What the evidence covers

The AzulejoOS source baseline is `f3a2dae`. **Implemented** means there is a path in that revision. **CI-tested** means a linked run exercised the named path. **Hardware-verified** applies only to the device and operation in a cited report. **Proposed** describes work still to be done.

The [system run for the final code changes](https://github.com/luisbaker/AzulejoOS/actions/runs/52020666056) passed the workspace test jobs and booted the ARM64 system image in a container with a virtual display. The two commits through the source baseline changed Markdown. The [device log](../device/cheetah/README.md) records physical boot, display and touch on the Pixel 7 Pro. The [modem report](../docs/MODEM.md) records mobile data on a physical SIM and registration on an eSIM, with other profile and network combinations still open. Keep container boot, physical boot and subsystem results separate when reporting support.

## 1. Boot, kernel, device profile and artifacts

**AOSP.** Product builds separate common system software from device and vendor components. GKI moves board and SoC support into modules where applicable and defines the kernel module interface. VINTF manifests describe what a device supplies, and compatibility matrices describe what the framework requires. Those contracts are checked when pairing system and vendor software, including during updates. [Partitions](https://source.android.com/docs/core/architecture/partitions) · [GKI](https://source.android.com/docs/core/architecture/kernel/generic-kernel-image) · [VINTF](https://source.android.com/docs/core/architecture/vintf)

**AzulejoOS.** The current boot chain includes the phone bootloader, kernel and recovery, systemd provisioning, and the owner session. [The build](../system/build) consumes a kernel artifact, and [the image recipe](../system/build-inside) assembles the reference device's filesystem. [The workflow](../.github/workflows/system.yml) selects a specific kernel run and publishes a target-named image with a checksum and package list. [The device descriptor](../device/cheetah/device.json) records identity and shell sizing. [The audio profile](../device/cheetah/audio.json) is installed by the image recipe. The complete device profile is proposed in the [multi-device contract](MULTI_DEVICE_ARCHITECTURE.md).

**First increment.** Give the build a single target input that resolves the board identity, kernel revision, required modules and device tree, firmware extraction rules, and boot and recovery formats. Emit that identity and the matched artifact revisions in the build output. Start with the reference target and exercise a second profile as a validation fixture. Keep per-device configuration separate from reusable SoC drivers and daemon backends. [TSK-020 and TSK-036](TASKS/BACKLOG.md#milestone-3-m3--true-multi-device-architecture--hardware-parity)

**Acceptance.** The reference image still builds. Missing profile fields and mismatched boot or kernel artifacts fail before image assembly or installing. A second fixture resolves without changes in shared crates. Physical boot, display, touch and recovery each get a result on every device claimed as supported.

## 2. GPU, display and shell

**AOSP.** The EGL loader selects a rendering implementation, with hardware properties among its inputs. SurfaceFlinger composes layers and connects to the declared Composer service for display composition. These are separate contracts for rendering and scanout. [EGL loader](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/opengl/libs/EGL/Loader.cpp) · [Composer client](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/services/surfaceflinger/DisplayHardware/AidlComposerHal.cpp) · [Hardware Composer](https://source.android.com/docs/core/graphics/implement-hwc)

**AzulejoOS.** Mesa supplies user-space GPU drivers. The kernel supplies DRM/KMS, and labwc presents Wayland to the shell and apps. [The session](../system/files/bin/azulejo-session) handles display handoff and a software-rendering fallback. [The desktop launcher](../system/files/bin/azulejo-desktop) currently sets the display scale in the shared script. The CI compositor runs on a virtual output.

**First increment.** Move panel mode, scale and orientation into the device integration contract. Record whether the compositor chose the accelerated or software renderer. Keep app and SDK behavior behind their existing Wayland and Slint interfaces.

**Acceptance.** CI verifies profile application and shell usability with a virtual display. Device tests record named renderer, panel mode, touch alignment, lock and wake. A software compositor result and a hardware-accelerated result each have their own status.

## 3. Service lifecycle and IPC

**AOSP.** Native services can start under `init`. `SystemServer` starts framework services in phases, and the Binder service manager handles service registration and lookup. Stable AIDL and VINTF provide the compatibility boundary for relevant vendor HALs. [init source](https://android.googlesource.com/platform/system/core/+/refs/heads/main/init/) · [SystemServer](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/java/com/android/server/SystemServer.java) · [Binder service manager](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/cmds/servicemanager/ServiceManager.cpp) · [AIDL HALs](https://source.android.com/docs/core/architecture/aidl/aidl-hals)

**AzulejoOS.** [Systemd units](../system/files/units/) control the privileged daemons and provisioning. [The desktop launcher](../system/files/bin/azulejo-desktop) runs the shell, power service and permission broker in the owner session. [Service protocols](../docs/SERVICES.md) use Unix sockets with subsystem-specific framing and state. [The system test](../system/test) exercises shell restart while the compositor and an app remain alive.

**First increment.** Use the [service ownership guide](../docs/SERVICES.md#service-ownership-and-boot) to record the owner, client, privilege, protocol version, restart behavior and unavailable state for each service being ported. Use the existing IPC and expose a small capabilities response where the current protocol needs one. Place board detection in the integration layer or its backend.

**Acceptance.** A fake backend can announce an unavailable resource and a supported capability. A client gets a stable error for an unsupported operation, reconnects after service restart and refreshes its state. Startup dependencies and the shell restart regression pass in the container.

## 4. App permissions and isolation

**AOSP.** Applications run under per-app Linux UIDs inside an application sandbox, and framework services check permission to perform privileged operations. [Application sandbox](https://source.android.com/docs/security/app-sandbox)

**AzulejoOS.** [The sandbox](../crates/sandbox/src/lib.rs) uses Linux restrictions and the [permission broker](../crates/system/src/broker.rs) identifies a sandboxed app from its per-run socket. [Package dispatch](../crates/azulejo/src/packages.rs) places third-party apps and the built-in Browser behind this path. Other built-in apps retain direct owner-session access. Some declared permissions still lack broker operations. [Current contract](../docs/SECURITY.md) · [TSK-012 and TSK-013](TASKS/BACKLOG.md#milestone-2-m2--ux-craft-core-apps--cross-app-platform)

**First increment.** Add one missing broker operation with a clear app-facing SDK method and one resource owner. Move one consumer through that path before expanding coverage.

**Acceptance.** Test an allowed request, a denied request, an undeclared permission, and revocation where the operation can be granted. A sandboxed app has access to its app socket, and the owner socket and devices outside its policy remain inaccessible. Start with fake service data and repeat the user flow in the image.

## 5. Modem, SIM subscriptions and eSIM

**AOSP.** `SubscriptionManagerService` keeps settings by subscription and exposes defaults for data, voice and SMS. The radio client talks to the device radio HAL. The Local Profile Assistant (LPA) manages eUICC profiles through a separate management path. Multiple Enabled Profiles (MEP) adds eUICC ports so compatible hardware can keep more than one profile enabled at once. The Pixel 7 Pro product documentation lists dual eSIM with carrier support. [Subscription service](https://android.googlesource.com/platform/frameworks/opt/telephony/+/refs/heads/main/src/java/com/android/internal/telephony/subscription/SubscriptionManagerService.java) · [Radio client](https://android.googlesource.com/platform/frameworks/opt/telephony/+/refs/heads/main/src/java/com/android/internal/telephony/RIL.java) · [eSIM management](https://source.android.com/docs/core/connect/esim-overview) · [MEP](https://source.android.com/docs/core/connect/esim-mep) · [Pixel dual SIM](https://support.google.com/pixelphone/answer/9449293)

**AzulejoOS.** [The service](../crates/modem/src/service.rs) selects and stores SIM preferences by modem index. [Settings](../shell/ui/settings.slint) switches lines on or off, selects a data line, and has a shared choice for calls and texts. The [modem trait](../crates/modem/src/modem.rs) abstracts the radio, with [Shannon](../crates/modem/src/shannon/mod.rs) as the current implementation. [The eSIM report](../docs/ESIM.md) records profile operations through `lpac`. The Settings eSIM page shows a placeholder for profile management. Phone results cover specific profiles and networks. Simultaneous lines with switching, persistence and recovery still need end-to-end verification.

**First increment.** Model the physical slot or eUICC port, the subscription and the active modem line as distinct objects. Keep a stable local subscription reference and migrate saved preferences only where their mapping is known. Then put profile listing and switching behind a modem-owned transport so the modem daemon and profile management cannot compete for the same channel. Add display names and prompts for operations that switch an active line before extending provisioning. Report MEP support from a verified backend capability. [Existing eSIM UX plan](../docs/ESIM.md#the-screen)

**Acceptance.** A simulator covers card replacement in the same slot, slot changes, service restart, a missing or disabled preferred line, and loss of registration during a switch. On test hardware, record physical SIM plus eSIM standby, switching data, disabling either line, and persistence across a restart. Profile management tests use controlled test profiles. Only claim dual eSIM after two profiles are enabled and both register concurrently under the tested hardware and carrier conditions.

## 6. NFC

**AOSP.** The NFC service receives controller events via the device stack and dispatches NDEF tags to apps. A separate path supports card emulation and secure-element routing. [NfcService source](https://android.googlesource.com/platform/packages/modules/Nfc/+/refs/heads/main/NfcNci/src/com/android/nfc/NfcService.java) · [NDEF dispatch](https://developer.android.com/develop/connectivity/nfc/nfc) · [Card emulation](https://developer.android.com/develop/connectivity/nfc/hce)

**AzulejoOS.** The [reference device overlay](../base/device/cheetah/overlays/nfc-test.dtso) records controller bring-up work. [Settings](SETTINGS_SPEC.md) and [the roadmap](../docs/ROADMAP.md) list NFC control and tag reading as pending. The overlay is source evidence for bring-up, with no integrated tag or card-emulation result.

**First increment.** Select a device profile and kernel backend that exposes the controller. Give controller access to a single system service. Expose availability, enable state and a read-only NDEF event path to the owner session. Display or offer to open recognized text and URL tags through the shell, with application access routed through the broker if added.

**Acceptance.** Unknown hardware reports unavailable. Disabling NFC stops polling and tag events. On the reference phone, a known text tag and URL tag each show a correctly parsed result, and an unreadable or unsupported tag shows a normal error. Track tag writing and card emulation as separate capabilities. [TSK-038](TASKS/BACKLOG.md#milestone-3-m3--true-multi-device-architecture--hardware-parity)

## 7. Audio and power

**AOSP.** The audio framework uses an Audio HAL to reach device drivers. Audio policy changes stream and route behavior when the phone enters or leaves call mode. Power management separates platform state and idle policy from hardware-specific controls. [Audio HAL](https://source.android.com/docs/core/audio/implement) · [Audio routing policy](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/services/audiopolicy/managerdefault/AudioPolicyManager.cpp) · [Power service](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/services/core/java/com/android/server/power/PowerManagerService.java) · [Idle policy](https://source.android.com/docs/core/power/platform_mgmt)

**AzulejoOS.** [The audio daemon](../crates/audio/src/service.rs) and [the device profile](../device/cheetah/audio.json) work with PipeWire and ALSA routing. The [audio report](../docs/AUDIO.md) records loudspeaker playback and remaining call-route work. [The power service](../crates/power/src/main.rs) and [its contract](../docs/POWER.md) cover display blanking and sleep policy. The container exercises screen off and on with a virtual output.

**First increment.** Define the call route transitions between the modem and audio services and implement one usable earpiece and microphone route with the reference audio backend. Keep the hardware controls in the profile or backend. Track display blanking, suspend and wake as distinct events with separate recorded causes.

**Acceptance.** A fake audio backend checks route selection and restores media routing after a call. Device testing confirms both directions of call audio, microphone mute and route restoration. Power tests record suspend and timed wake separately from display blanking, with modem and alarm wake results tracked independently.

## 8. Recovery and updates

**AOSP.** The update engine applies OS updates, and Virtual A/B snapshots dynamic partitions and merges the update after a successful boot. The platform and vendor compatibility checks also apply when combining updated images. [Update engine](https://android.googlesource.com/platform/system/update_engine/+/refs/heads/main/) · [Virtual A/B](https://source.android.com/docs/core/ota/virtual_ab)

**AzulejoOS.** [Recovery](../recovery/README.md) installs over USB and checks the image digest. [The updater](../crates/updater/src/verify.rs) hashes staged images, while [the update design](../docs/UPDATES.md) describes authenticated release metadata, boot confirmation, automatic rollback and migrations as target work.

**First increment.** Tie image metadata to the selected device profile and release identity before installation. Use established signature verification for release metadata. Document who owns boot confirmation and the known-good system selection before enabling automatic update installation. Start with a recovery or virtual image workflow that preserves test user data.

**Acceptance.** Wrong-target, unsigned and altered test updates are rejected before writes. An interrupted update leaves the last known-good image bootable. CI can simulate an unconfirmed boot, rollback and data retention, with a matching hardware result recorded before release. [TSK-018, TSK-022 and TSK-025](TASKS/BACKLOG.md#milestone-4-m4--v10-ecosystem-signed-ota--persistence)

## Implementation order

1. Make one reference-device build resolve and publish its complete artifact pairing. Record a repeatable physical baseline for boot, recovery, display and touch.
2. Verify dual-line basics, call audio, and suspend and wake. Keep the service contracts shared while separating device behavior into backends and profiles.
3. Use those contracts for local eSIM management and read-only NFC. Add broker operations and app isolation a resource at a time.
4. Repeat the boot and service acceptance tests on a second real device. Report unsupported features per device and treat signed update and rollback as separate release gates.
