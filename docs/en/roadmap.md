# Active roadmap

**Language:** English · [Русский](../ru/roadmap.md)

> Scope: current source tree · Updated: 2026-12-09

This is the single plan for the current source tree. [Current status](status.md) describes implemented capabilities and readiness boundaries. Opening the source repository as an experimental project and publishing a supported device image are separate milestones.

Package versions come from APKBUILD through the shared metadata reader. The single CI workflow uses one runner with sequential stages; full package, VM and Hello acceptance is an explicit manual mode. Keep those constraints while completing the work below. See [building](building.md), [packaging](packaging.md) and [testing](testing.md).

**Next Atomic check — OCI update and recovery in a disposable aarch64 VM.** Then verify warm reboot, rollback and FAT recovery on a powered standard v5. A fresh installation on a spare microSD remains a separate hardware check. Test the file chooser in OpenGalaxy once the game uses the portal.

## apk-ostree and rpm-ostree feature parity

The goal is to cover the full rpm-ostree workflow on Alpine, from composing a release to updating, customizing and recovering a device. The reference is [rpm-ostree v2026.3](https://github.com/coreos/rpm-ostree/tree/v2026.3). Alcard uses APK packages and repositories, OpenRC, mkinitfs and U-Boot. The Rust client and the build recipes implement all five workflows below. The command and API mappings and the acceptance fixture for each stage are listed in the [compatibility reference](apk-ostree.md). The aarch64 QEMU guest installs signed APKs, boots the layered release, upgrades and rolls back. Alpine x86_64 KVM additionally exercises two kernel ABIs, live changes, the system bus, offline sysroots and signed OCI updates over HTTPS. Stage 5 includes a separate builder fixture for package locks, signatures and the resulting images. The device checks below cover selected operations on one standard v5.

On one standard v5, the U-Boot menu, keyboard selection and both the ext4 and FAT boot paths have been verified. The tested Atomic installation boots the selected deployment from ext4. One-shot firmware trials also booted both OSTree deployments. See [boot and recovery](boot-updates.md).

- [x] Compose two versions from signed APKs in the Alpine aarch64 builder. The local OSTree refs designate roles: `0` is active and `1` is reserve. The verified commits differ only in `/usr/lib/os-release` and each contains the APK database and the same kernel and initramfs. See [the compose command](building.md#compose-the-first-two-ostree-releases).
- [x] In the Alpine initramfs, mount ext4, run `ostree-prepare-root` for the deployment selected by `ostree=`, then switch root and start OpenRC. Populate the U-Boot menu from deployment boot entries and retain FAT recovery.
- [x] Boot `0 → 1 → 0` with the same kernel in an aarch64 VM. Verify release IDs, commit checksums, OpenRC and a persistent home file. See [the VM test](testing.md#ostree-boot-in-qemu).
- [x] Verify the installed Graphics Minimal Hello setup and a saved NetworkManager profile across pre-existing deployments in the VM, including a DNS edit made on the reserve.
- [x] Boot `0 → 1 → 0` on one standard v5 using one-shot `tryboot`, the LCD and keypad, and return to the independent conventional installation. Verify each booted commit and default status.
- [x] Verify ROOT expansion on an undersized p2 and the same active 4 GiB swap file across `0 → 1 → 0` in QEMU.
- [x] Ship the signed Rust client and check `apk-ostree status` and `apk-ostree status --json` as the ordinary Hello user on both installed deployments in QEMU. The client reports entry `1` as booted and `0` as default during a reserve boot.
- [x] **Implement and verify the five apk-ostree workflows against rpm-ostree v2026.3 on Alpine.** Scope includes deployment management and rollback, APK package operations, inspection and automation through the API, boot configuration and live changes, and composing and delivering releases through OSTree and OCI.
- [x] Build separate classic and Atomic v5 images. Exercise all three signed Atomic profiles on the finished card image in offline aarch64 QEMU, including Hello retry, base → Foot → Shell, rollback to Foot and the pinned factory recovery.

### Implementation order and acceptance

| Verified software stage | Capability | Acceptance scenario |
| --- | --- | --- |
| 1. Deployment transactions | Add `upgrade` / `update`, deployment by version or checksum, `rebase`, `rollback`, staged finalization, cancellation and cleanup. Support preview, download-only and cached/offline operation. | Starting from a signed update source, stage a different release while the booted root stays usable. Boot it, roll back and verify the checksums. Exercise interruption, retry, invalid signatures and selection of reserve. Use Alcard release IDs such as `3.24.4-rc2` and `3.24.4-r1` independently of roles `0` and `1`. |
| 2. Package changes | Implement `apk-ostree install <package>` with dependency resolution in a new deployment, then add uninstall, local APK inputs, inactive requests for packages already in the base, base package overrides (`remove`, `replace`, `reset`) and reset of local changes. Persist the requested changes and resolve them against each new base. | Choose a package absent from the original deployment. Check the APK database and verify that the package is available after booting the new deployment, absent after rollback to the original, and retained on the next base upgrade while explicitly requested. Exercise a package moving into and out of the base, a local replacement, a dependency conflict and an interrupted transaction. |
| 3. Inspection and automation | Package search, metadata refresh, package lists and diffs between commits, database version, deployment history and available security advisories. Cover machine-readable queries, exit codes, daemon reload, transaction progress and cancellation through a documented API, authorization and automatic update policies under OpenRC. | A script can check for updates, inspect the package diff, stage an update and observe its result. Exercise offline queries, concurrent requests, permission denial and the scheduled update policy. |
| 4. Boot and live changes | Per-deployment kernel arguments, local initramfs regeneration and selected files from `/etc`, live application and reset of supported changes, and a temporary writable `/usr` overlay. Define how local configuration and new vendor defaults are merged. | Boot two different kernels with their own arguments, modules and initramfs. Verify a live change before reboot, temporary overlay expiry and configuration preservation across upgrade and rollback. |
| 5. Compose and delivery | Declarative treefiles and client rebuilds, package locks, separate rootfs installation, postprocessing and commit, extensions, signed OSTree publication, native OCI images and chunked OCI builds. Cover image-based customization, deployment and switching update sources. | Compose a release from declared APK inputs, publish it, verify its origin, then deploy, customize, update and roll back through the supported OSTree and OCI paths. |

Track coverage against the pinned [command reference](https://github.com/coreos/rpm-ostree/blob/v2026.3/man/rpm-ostree.xml), [daemon API](https://github.com/coreos/rpm-ostree/blob/v2026.3/src/daemon/org.projectatomic.rpmostree1.xml) and [compose and integration documentation](https://github.com/coreos/rpm-ostree/tree/v2026.3/docs). Before closing a stage, map each upstream command, option, API operation and configuration behavior in that stage to its Alcard equivalent and acceptance test. Include aliases, experimental features and distribution-specific integrations such as CLI wrappers and repository counting. Record differences that need a design decision and keep them open. Recheck the mapping when advancing the upstream reference. Report source checks, installed-package/VM results and physical Cardputer verification separately. See the [versioned compatibility inventory](apk-ostree.md).

### After apk-ostree implementation — fresh installation and updates on Cardputer

- [ ] Install on a fresh card with room beyond the original p2. Verify ROOT expansion on first boot, then boot `0 → 1 → 0` and compare the shared swap file identity. On a fresh 8 GiB virtual card, pinned-series `3.25.0-r1` and dev `3.25.0-rc2` booted in order `0 → 1 → 0`. ROOT expanded from 4 GiB and the active 4 GiB swap kept its inode and UUID. The shipped rc4 image also passed offline Hello Console, Foot, Shell, rollback and factory recovery in QEMU.
- [x] Upgrade an enrolled standard v5 over public HTTPS and boot the new signed base with its requested APK layer. Verify the previous checkout and pinned factory entry in the inventory.
- [ ] On hardware, boot the rollback target and compare checksums and package sets. Interrupt preparation and retry. Repeat with different kernels and verify the matching initramfs and modules.
- [ ] Complete Hello offline in a fresh aarch64 VM, enroll the dev channel in Settings, and update with a requested APK. Interrupt the download and retry, then test download-only and offline apply, a skipped release and channel switching. Reject an invalid signature and a signed image for the other board. Verify the home directory and package state after rollback and FAT recovery.
- [ ] On a powered standard v5, verify a warm reboot into the signed default, close graphical Settings back to Shell, boot the reserve and FAT recovery using the built-in keyboard, and return to the default. On Lite, verify boot and recovery when a physical board is available.
- [ ] For a stable release, verify the signed history and matching OCI digest for each target before promoting its stable and numbered series tags. Retain previous objects for rollback and interrupted downloads.
- [x] Include OpenSSH in both images and all current Atomic profiles. Hello offers an unchecked **Enable SSH** checkbox. Graphics includes the Flatpak client and discovers exported application launchers.
- [ ] On two fresh physical installations verify the SSH checkbox states, distinct generated host keys and SSH persistence across profile changes.
- [x] Enroll a release key and a signed channel at the installed rc2 base, publish the next RC as its child, then measure the upgrade on the card. Record the starting profile, layered packages, cold/warm cache, elapsed download and staging time, CPU, available RAM, swap and card I/O. Compare the booted and default commit before and after restart and record the labels displayed by U-Boot.
- [x] Run the aarch64 OpenGalaxy bundle as a user Flatpak on standard v5 Graphics with Freedesktop Platform and GL.default 26.08. The GoF2 engine opened the VC4 render node. The operator confirmed the picture, keyboard input and music on the device.
- [x] On standard v5, verify the Camera and both OpenGalaxy icons in Applications and launch Galaxy on Fire 2 there after the rc3 → rc4 upgrade. The Flatpak commit and game settings survived the reboot.
- [x] After rollback from rc12 to rc10 on standard v5, the installed OpenGalaxy Flatpak loaded a copy of the existing GoF2 autosave into the hangar on a virtual Wayland display.

### Next Atomic and desktop integration milestones

**Alpine 3.25 transition and unified system update.** In aarch64 QEMU the installed Settings application staged the signed Shell upgrades from `3.24.4-rc12` to the `3.24.4-rc13` bridge and then to `3.25.0-rc1`. The second upgrade resolved the existing `fastfetch` layer against Alpine 3.25 and armed U-Boot 2026.10. The VM confirmed the trial, retained the pinned factory system and rolled back to the original layered rc13 commit. A separate boot through the previous loader exercised fallback and a bootloader-only update by the Hello administrator. The CM0 mailbox and menu receipt were simulated. All three profiles passed signed delta pulls. A physical standard v5 booted the new deployment and confirmed U-Boot 2026.10 in slot A. Graphics login required the matching CM0 DTB on FAT. After the DTB replacement the operator saw Shell and GLES reported `VC4 V3D 2.1`.

- [x] Publish signed `dev`, `stable` and `3.25` refs for all three profiles. Verify the signed Shell heads on standard v5. In the installed Settings check cancellation with 8, the empty-channel message and transfer counters. Settings switched the running Shell profile to `stable`. After reboot the default was r1 and the reserve was rc2. On the card, a stalled localhost transfer failed after 26 seconds and succeeded on retry.
- [x] On standard v5, disable the Wi-Fi radio during a check in Settings. The installed UI reported the network error after 30 seconds. NetworkManager reconnected to the original profile and a repeated check completed.
- [ ] On a spare physical card boot the pinned `3.25` channel and apply a subsequent maintenance release. An isolated signed-repository test covers stable rollover and a 3.25 backport, and QEMU booted the published 3.25 branch.
- [x] Handle both CM0 V3D bindings in the normal Atomic boot script. Both fixture trees passed in QEMU. A standard v5 with the updated FAT DTB confirmed the new slot, opened Shell and reported hardware rendering.
- [ ] Exercise the original factory DTB on a physical spare card through normal boot, reserve and direct recovery. Add versioned updates and a recovery trial for changes to the complete firmware-loaded DTB.
- [ ] Show metadata-transfer progress during a cold update check, including the first upgrade from the 3.24 bridge. In 3.25, targeted pulls read the repository configuration and installed APK database without downloading full static delta parts. On the same Shell base, fetching those two paths transferred 620,428 bytes instead of 224,765,512 bytes. These counts exclude APK indexes, install traffic and other requests from Settings.

1. **Layered APK updates — verified in KVM and on standard v5.** On a fixed signed r1 base, Settings detected an available update. The CLI preview identified the explicitly requested package and its dependency. After download, the card applied both from cache with only a disconnected loopback interface, booted both new versions and rolled back to the exact original test deployment with both old versions. `fastfetch` and the factory deployment persisted.
2. **Status and progress — implemented in r11.** Text and JSON distinguish booted, default, reserve and factory deployments, layer requests and signed bases. KVM exercised transfer reporting. Menu roles and the retained layer were checked on standard v5. For a layer-only update the Settings screen currently shows the running OS version again as available. Show the changed package names and versions there.
3. **Release channel and Atomic updates in Settings — in progress.**
   - [x] Preserve the unversioned `alcard-keys` world entry in Classic and all three Atomic profiles. Check the installed verification keys in the image and after Classic Hello Console provisioning.
   - [x] In aarch64 QEMU, complete Hello Graphics offline, enroll twice with the packaged keys, verify the APK index and all three signed OSTree heads, rebase to public Shell and boot it offline.
   - Repeat fresh enrollment on a spare physical card and inspect the U-Boot menu.
   - [x] In aarch64 QEMU interrupt a public content transfer, boot the original rc5 offline, retry the upgrade to rc6 and boot rc5 after rollback. Check the commits, reserve, factory pin and home file.
   - [x] On a disposable Shell channel in aarch64 QEMU, use the installed client to reach the new release via a retained transition ref. Verify old, overlapping and new APK/OSTree trust, cold signed history, the reserve entry and the pinned FAT recovery path.
   - [x] Connect System → OS updates to the transaction service. Show the available version, transaction phase, transferred bytes, static delta size when reported, errors and both reboot choices. [Acceptance procedure](testing.md#fresh-card-channel-acceptance) aarch64 QEMU verified a deferred reboot to the signed release, its reserve and the factory pin. The operator confirmed the update workflow on rc10.
   - [x] Verified the original save, backup and preview from inside the Flatpak across rc12 → rc10 → rc12. Both normal deployment checksums, their `fastfetch` layers and the pinned factory deployment were preserved.
4. **Flatpak inventory in Settings.** The rc10 OS update and app inventory worked on the operator’s device. In rc11 the optional Flatpak list is in the main menu.
5. **Graphics portal — implemented.** An independent Flatpak exercised open, save, overwrite, cancellation and document access on Alpine with headless labwc at 320×170. Physical controls, device measurements and OpenGalaxy integration remain open until the game implements its portal call.
6. **Application access controls — implemented.** Seven groups support per-user sandbox overrides, stored portal decisions and per-app document revocation. The isolated integration test checks inheritance, scoped resets and two apps sharing a document. The operator confirmed the permission controls worked on standard v5 with rc12. Add AppChooser and wlroots capture when an application needs them.
7. **Flatpak updates — console until an app store is available.** Run `flatpak update --user` for user-installed apps and runtimes. Revisit the update interface when designing the store.
8. **U-Boot and FAT updater — implemented.** The signed APK and Settings provide inventory, staging, one-shot trial, confirmation and cancellation. On a disposable QEMU card the installed APK staged, cancelled and confirmed a candidate across reboots. Alpine U-Boot read both the factory script and candidate from FAT. The CM0 mailbox and physical menu receipt were simulated. On physical standard v5 the rc12 candidate ran from slot A, displayed the menu and booted entry 0. An ordinary reboot without confirmation selected the factory loader. Cancellation restored direct recovery, which booted pinned rc1 from FAT and returned to rc12 on restart. On a spare card, test permanent promotion, a candidate that fails before Linux, and an interrupted FAT selector write.

The [status page](status.md) records the scope of device and VM checks. The [client reference](apk-ostree.md) documents status fields, layer operations and the transaction API.

**Stage 3 completed so far.** The public server publishes three signed profiles and the APK repository. All three published rc6 profiles explicitly retain the key package in their APK world. A previously enrolled standard v5 upgraded through the public channel. [Channel layout and key management](packaging.md)

## 1. Finish source-publication preparation

- [x] Review tracked source and reachable Git history for credentials, private signing material and unintended files. The [publication audit CI](https://github.com/IncubusElster/alcard/actions/runs/45108772145) passed with no high-confidence secret matches, sensitive tracked paths or literal-credential assignment candidates. `tools/check-publication.py` checks all reachable Git blobs and paths on each CI run; remote caches, unreachable objects, forks and secrets outside Git are outside its scope. Revoke any live exposed credential independently of Git history rewriting.
- [ ] Review license scope and distributed source inputs against [licensing](licensing.md) and [third-party notices](../../THIRD_PARTY_NOTICES.md), retaining the separate GPL-2.0, BSD and CC0 terms.
- [ ] Define a private security-reporting contact and verify that the documented channel is available.
- [ ] Review the repository description, first source tag/release notes and branch safeguards.
- [ ] Mark the initial source publication experimental and link current verification scope and outstanding physical/image limitations.

**Completion:** a contributor can identify the license, current source, build path and tested/untested behavior from the repository. Repository visibility changes are a separate publication action.

## 2. Accept the installed NetworkManager/Settings integration

Run a bounded acceptance pass on the final SHA and actual APKs after relevant fixes. Preserve one-runner economy and avoid rebuilding a different package set between native and VM stages.

**Completed on the accepted software baseline:** [CI run 45096681285](https://github.com/IncubusElster/alcard/actions/runs/45096681285), source commit `164878f`, verified all seven sequential acceptance stages with the same nine signed APKs. Private D-Bus tested NetworkManager and BlueZ protocol lifecycle against simulated peers. Installed Settings used real NetworkManager and isolated virtual Ethernet; all 26 scenarios, persistent Hello, reboot and all three login modes passed. Physical radio, live bluetoothd policy and Cardputer hardware are explicitly outside this result. The [Hello continuation](testing.md#hello-continuation-from-accepted-apkruntimelogin-stages) remains available when only eligible harness/documentation inputs change.

- [x] Console retains functional Settings/networking after graphical package removal (installed VM).
- [x] Test doas and root-password/su paths, denial/cancel, and terminal restoration after external prompts (installed VM).
- [x] Exercise NetworkManager profile creation/application, unavailable service, saved profile and reboot persistence (real NetworkManager on virtual Ethernet); simulated Wi-Fi cancellation is separately covered by private-bus tests. Wi-Fi connectivity was observed on v5. Repeat protected-network setup and reconnect on a fresh card.
- [x] Test static IPv4/DHCP transitions and read back the applied state (real NetworkManager on virtual Ethernet).
- [x] Check the single system-language setting in Settings, live Shell and newly opened polkit dialog; actual physical-device locker localization remains hardware-level work.

**Completion:** the [acceptance receipt](https://github.com/IncubusElster/alcard/actions/runs/45096681285) separates real services, simulated peers and physical-adapter work. Parser/argument/render tests remain complementary; this software milestone is closed. Hardware Wi-Fi/Bluetooth and real bluetoothd policy belong to physical/service acceptance, not this software milestone.

## 3. Prepare the next graphical application

Graphical Settings uses a dedicated Wayland executable and shares navigation and operations with the existing Settings frontend. First boot still enters through `alcard-settings --hello`.

- [x] Package `alcard-settings-gui` with the Shell session and launch it from the Settings menu entry.
- [x] Share navigation, validation and cancellation with the terminal frontend. Graphical administrator operations invoke the session polkit agent.
- [ ] Verify navigation, service errors, audio-device selection and an authorized change on the physical Cardputer.

Reuse the common `alcard_l10n::Locale` and settings operations. Keep feature-specific translations with their owning UI, preserve EN/RU/ES and small-screen label constraints, and follow the existing [module responsibilities](overview.md#rust-implementation-map). Independent authentication/lock processes and the five intentional lockfiles remain architecture boundaries.

**Completion:** one shared system operation has the same validated behavior from TUI and GUI, with the correct authorization UI for each environment. Then extend the remaining forms using that established contract.

## 4. Prepare a distributable device image

The following are release-image requirements, not claims that the current default image has an unlocked root account:

- [x] Correct [the root-state verifier](../../tools/verify-image-deep-zero.py): absent/empty root credentials are rejected, and normal images require locked root.
- [x] Distinguish explicit `ALCARD_DEV_ROOT=1` images using `-dev.img`, a manifest mode and the corresponding root-state check.
- [x] Add guarded automatic expansion of partition 2/ext4, first-boot diagnostics and one-command sequential profile builds. Expansion to card capacity was observed on v5; recovery after interruption remains open.
- [ ] Ensure complete applicable licence texts/notices accompany distributed source and binary artifacts. Record the source commit, lockfiles, toolchain/container identity, installed package list and output hashes for each distributed build.
- [x] Publish the experimental signed APK repository, matching Atomic branches, public key fingerprints and key package. Fresh-card enrollment and rotation are tracked in stage 3 above.
- [ ] Define normal application updates and the coordinated kernel/BSP update unit; review exact-version pins in `world` accordingly.
- [ ] Validate single-BOOT updates and recovery from a separate card.
- [x] Build standard v5 Classic and Atomic from a clean source tree on Alpine 3.25. Verify the signed package set, image manifests, SHA-256, FAT, ext4 and initramfs. Boot Hello Console from both images in aarch64 QEMU.
- [ ] Write the verified images to a spare microSD and test first boot, Graphics login and recovery on standard v5.

**Completion:** the published image is identifiable, contains the intended first-run state, has a defined update/recovery path and reports its actual physical test coverage. See [boot and updates](boot-updates.md).

## 5. Physical Cardputer acceptance

Follow the [hardware matrix](hardware.md), recording the actual SKU/revision. The minimum bring-up result is cold boot into the built-in DRM/fbcon display with built-in keyboard input. Continue with:

- correct v5 versus v5-lite device population and no competing resource owners;
- automatic ROOT expansion on a larger card, retry after interrupted expansion, persistent data and unchanged BOOT partition;
- first-run setup and all selected login/session behavior;
- LCD orientation/offset, reset, backlight and reliable input/soft keys;
- physical 5% battery warning, visible 5→1 countdown at 3%, charger cancellation, orderly shutdown and power-fail behavior;
- Wi-Fi, Bluetooth, Ethernet USB identity/mode and USB host/gadget constraints;
- audio codec/routes, RTC, sensors/camera/IR where present and expansion port safe states;
- actual elogind brightness/suspend operations, kernel/firmware sleep-wake and recovery of screen/input/audio;
- device PSS/CPU and energy measurements with stated conditions;
- compatible kernel/BSP and BOOT update/recovery tests before calling the updater supported.

A v5 software result does not accept an untested v3 board; missing hardware on Lite is handled by the profile, not by fabricated test success. Alpine x86_64 is a separate software acceptance target and cannot substitute for Cardputer hardware.

## 6. Future Alcairn images for Retroid Pocket Nova and PC

The following targets are agreed for a later development phase. Each target still needs an installable image and verification on its own hardware.

- [ ] **Retroid Pocket Nova — `alcairn-plasma-mobile` (aarch64).** Install Plasma Mobile on internal UFS as the sole OS, removing Android and booting through OpenABL. Use microSD for installation and recovery. Once a Nova is available, record its factory firmware and partition layout, back up the original ABL and device-specific data, and verify recovery before repartitioning. Test boot from UFS, touch and gamepad input, and deployment rollback on the handheld.
- [ ] **UEFI PC — `alcairn-cosmic` (x86_64).** Provide a live ISO with a Calamares installer that deploys a signed OSTree commit and sets up the user for COSMIC. Offer optional LUKS2 encryption of the system partition. Test both installation paths in a UEFI VM, including startup, update and rollback. Verify unlocking the encrypted installation at boot and repeat acceptance on a physical PC.
- [ ] **Packages and updates.** Use Alpine 3.25 packages and the shared Alcairn Atomic components (`alcairn-atomic-init`, `apk-ostree`, `apk-ostree-oci`) with release keys and a target descriptor for each image. Alcard Shell, Hello, Settings and the Cardputer board packages remain specific to Alcard. For Nova, use hardware components from ROCKNIX or ArmadaOS where Alpine needs additional device support. Deliver signed OSTree updates via OCI on the `dev`, `stable` and `3.25` channels.
- [ ] **Applications and containers.** Include Flatpak with Flathub configured system-wide and Distrobox with rootless Podman in both installed systems. Verify that an ordinary user can launch a Flathub app and re-enter a Distrobox container after an OS update and rollback.

## Deferred scope decisions

After the settings foundation, agree on the initial base-application set and UX before implementing it. Factory reset and changing a classic installation's session/package mode require their own state/recovery design. A graphical application installer, possible manufacturer-app ports, home encryption through standard Linux facilities and optional expansion modules remain separate proposals. Implement each only after its scope and acceptance criteria are agreed; none is a dependency of the current desktop.

Update this roadmap when code or verification changes. Remove completed tasks, update current status and retain the applicable acceptance boundary. Keep one current plan.
