# Active roadmap

**Language:** English · [Русский](../ru/roadmap.md)

> Scope: current source tree · Updated: 2026-12-09

The operator confirmed that a clean installation of Atomic `3.25.0-rc7` works on a standard Cardputer Zero v5. This is the board used for physical Cardputer testing. Lite has its own board APK, boot configuration and signed image. Its documented hardware omits the IMX219 camera and BMI270/BMM150 sensors. There is no Lite test device and none is planned. Lite coverage comes from package, image and signed OCI checks. [Current status](status.md) · [Hardware variants](hardware.md)

## Next development work

- [ ] Verify the coordinated kernel/BSP update on a spare standard v5 starting with the factory DTB. The development bootctl package stages the DTB, overlay map, active overlays and board configuration in the inactive boot slot. After updating, check the Linux device tree, graphics and peripheral detection, then exercise reserve and direct factory recovery. [Boot updates](boot-updates.md)
- [ ] On a spare standard v5 microSD, verify permanent U-Boot promotion, fallback when a candidate fails before Linux and recovery after an interrupted FAT selector write. Boot the default, reserve and direct FAT recovery with the built-in keyboard. After rollback across kernel versions, check the booted commit, installed packages, module ABI and initramfs.
- [ ] Show metadata download progress in Settings during a cold update check, including the first check from the 3.24 bridge.
- [ ] When only layered APKs have updates, show the changed package names and their old and new versions in Settings. On standard v5, check keyboard navigation on the built-in display, audio output selection, an authorized change and return to Shell.

## Release preparation

- [ ] Review the licenses and corresponding source for all distributed components. Include the applicable texts and notices in distributed artifacts. Record the source revision, lockfiles, toolchain/container identity, installed APKs and output hashes with each release. [Licensing](licensing.md) · [Third-party notices](../../THIRD_PARTY_NOTICES.md)
- [ ] Establish a reachable private security-reporting channel. [Security policy](../../SECURITY.md)
- [ ] Review the repository description, initial source tag, release notes and branch safeguards. Make the experimental status and verified device scope visible at the source and binary download entry points.

Before promoting `stable` or a numbered series tag, verify the signed history and OCI digest for each target. Retain the previous objects needed for rollback and interrupted transfers. Check series pinning and maintenance updates in the signed test repository and VM. Schedule a standard v5 hardware pass when the kernel, BSP, bootloader or partition layout changes. [Testing](testing.md) · [Release channels](packaging.md)

## Remaining standard v5 hardware work

- [ ] Verify orderly low-battery shutdown and cancellation when power returns. Exercise suspend and resume with functioning screen, keyboard and audio.
- [ ] Verify protected Wi-Fi reconnect, Bluetooth pairing and headset routing on the physical adapters. Use the hardware guide for outstanding USB, Grove and peripheral checks. Measure device PSS, CPU or energy when investigating a specific performance or power issue. [Hardware matrix](hardware.md) · [Power and audio](power-audio.md)

The [testing guide](testing.md) keeps the regression procedures for ROOT growth and interruption, shared swap and home, SSH provisioning, channel enrollment, OCI rejection and rollback. The [apk-ostree reference](apk-ostree.md) records the implemented workflows. The [status page](status.md) records the installed NetworkManager/Settings baseline.

## Desktop integrations with external dependencies

Exercise the file chooser on the handheld with OpenGalaxy once the game calls the portal. Add AppChooser or wlroots capture when an application needs them. Revisit Flatpak updates in Settings when designing the application store. [Desktop](desktop.md)

## Future Alcairn images for Retroid Pocket Nova and PC

The following targets are agreed for a later development phase. Each target still needs an installable image and verification on its own hardware.

- [ ] **Retroid Pocket Nova — `alcairn-plasma-mobile` (aarch64).** Install Plasma Mobile on internal UFS as the sole OS, removing Android and booting through OpenABL. Use microSD for installation and recovery. Once a Nova is available, record its factory firmware and partition layout, back up the original ABL and device-specific data, and verify recovery before repartitioning. Test boot from UFS, touch and gamepad input, and deployment rollback on the handheld.
- [ ] **UEFI PC — `alcairn-cosmic` (x86_64).** Provide a live ISO with a Calamares installer that deploys a signed OSTree commit and sets up the user for COSMIC. Offer optional LUKS2 encryption of the system partition. Test both installation paths in a UEFI VM, including startup, update and rollback. Verify unlocking the encrypted installation at boot and repeat acceptance on a physical PC.
- [ ] **Packages and updates.** Use Alpine 3.25 packages and the shared Alcairn Atomic components (`alcairn-atomic-init`, `apk-ostree`, `apk-ostree-oci`) with release keys and a target descriptor for each image. Alcard Shell, Hello, Settings and the Cardputer board packages remain specific to Alcard. For Nova, use hardware components from ROCKNIX or ArmadaOS where Alpine needs additional device support. Deliver signed OSTree updates via OCI on the `dev`, `stable` and `3.25` channels.
- [ ] **Applications and containers.** Include Flatpak with Flathub configured system-wide and Distrobox with rootless Podman in both installed systems. Verify that an ordinary user can launch a Flathub app and re-enter a Distrobox container after an OS update and rollback.

## Deferred scope decisions

After the settings foundation, agree on the initial base-application set and UX before implementing it. Factory reset and changing a classic installation's session/package mode require their own state/recovery design. A graphical application installer, possible manufacturer-app ports, home encryption through standard Linux facilities and optional expansion modules remain separate proposals. Implement each only after its scope and acceptance criteria are agreed; none is a dependency of the current desktop.

Update this roadmap when code or verification changes. Remove completed tasks, update current status and retain the applicable acceptance boundary. Keep one current plan.
