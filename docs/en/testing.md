# Testing and acceptance

**Language:** English · [Русский](../ru/testing.md)

> Scope: current source tree · Updated: 2026-12-20

Alcard records what a check actually exercised. Source tests, installed packages, a real login in a VM and a physical device are separate levels of evidence. A green result at one level does not imply success at the next.

Read [current status](status.md) for readiness boundaries and the current CI run for the exact source, artifacts and result. This guide describes the available verification routes; a documented check is not an assertion that it has run.

## Choose the smallest relevant check

| Level | What it verifies | Environment and effects | What it does not establish |
| --- | --- | --- | --- |
| Static source | Script syntax, package relationships, declared assets, localization keys and configuration structure | Local Bash/sh/Python; no package installation, cargo build, privilege escalation or network in `audit-build.sh` | Compilation or actual APK dependency resolution |
| Rust source | Formatting, unit tests, Clippy, compilation and dependency boundaries | Native toolchain; writes build/cache files and may fetch dependencies unless offline | Installed package content, real login or device behavior |
| Process fixtures | Supervisor, dispatcher, worker and failure behavior with controlled child processes | Temporary files/processes and isolated test paths | A production login or real system service policy |
| Private D-Bus integration | Production NetworkManager/BlueZ client requests, ownership, replies and cancellation | A private `dbus-daemon` and explicitly simulated service peers; no system bus or radio | Real daemon policy, Wi-Fi authentication or physical Bluetooth interoperability |
| Native installed session | Fresh signed APKs, installed binaries/assets, actual compositor/PAM or isolated audio as defined by each scenario | Disposable native container and dedicated test users/services | Physical GPIO, radio, battery, kernel sleep or an entire booted system |
| Login VM | First-run provisioning, PAM/elogind session, policy and recovery in Shell | One isolated aarch64 QEMU base and disposable credentials | CM0 boot firmware, board drivers, physical input or energy use |
| Physical Cardputer | The actual board, display, keyboard, interfaces, power and update path | Recorded board/SKU, kernel, packages and manual observations | Other hardware revisions or untested kernel versions |

## Static preflight

From the repository root:

```sh
bash build.sh audit
python3 tools/check-docs.py
```

This dispatches to [audit-build.sh](../../scripts/audit-build.sh). It checks Bash and selected POSIX scripts, all APKBUILD syntax, Python parsing, the full-image package contract, required assets, keyboard layouts and EN/RU/ES catalog consistency. It does not install dependencies or build packages.

[package_metadata.py](../../tools/package_metadata.py) reads current recipe versions and kernel identity without executing APKBUILD. The audit checks exact own-package/kernel dependency pins for consistency. The recipes remain the source of version choices; a stale dependency pin fails rather than being silently accepted.

For a documentation-only change, check both language copies, local links/anchors, commands, identifiers and validation boundaries. The documentation checker compares all topic pairs and the root entry points. Generated CI results remain run artifacts.

## OSTree boot in QEMU

Use the result directory printed by `ostree-compose-v5`. Run the following in a disposable Linux container with the same numeric owner mapping as the compose builder. It needs Python 3.11 or later, GNU coreutils, e2fsprogs, dosfstools, `sfdisk`, dtc with `fdtput`, and `qemu-system-aarch64`. Set `COMPOSE` to the result and `VM_WORK` to an existing writable directory under ignored local storage.

```sh
python3 tools/test-ostree-boot.py "$COMPOSE" "$VM_WORK"
```

The test copies the sysroot, adds a check after OpenRC reaches the default runlevel, and boots the same disposable ext4 filesystem three times on QEMU's Raspberry Pi 3 model. The test SD has a FAT BOOT and an initial 4 GiB ext4 ROOT on an 8 GiB disk. After each boot the test checks the FAT checksum, disk ID, partition geometry, ext4 UUID and size. It checks that one 4 GiB swap file is active with the same inode and swap UUID across all three boots. On every boot the Hello user runs the packaged `apk-ostree status` and `apk-ostree status --json`. The host checks the running and default flags, both menu entries, release IDs and commit checksums against the compose. Each time it passes the kernel, initramfs and arguments for the chosen U-Boot entry directly to QEMU. It verifies release IDs, commit checksums, the booted/default relationship, read-only `/usr`, D-Bus and NetworkManager startup, and a shared machine ID saved in a home file. On the first boot the fixture calls the installed Hello backend with a disposable credential on stdin and selects Shell with doas. It saves a manual IPv4 Ethernet profile using `nmcli`. Each boot checks the account, authentication files, keyboard, timezone, session, completion marker and saved profile UUID. It changes DNS on the reserve and verifies the change after returning to the active deployment. This exercises the backend and saved NetworkManager state without a physical link or interactive Hello screen. The finished Atomic image exercises Hello Console separately using a signed rebase. The work directory retains the serial logs and VM disk. The physical pre-Linux display, keypad and FAT recovery require a separate Cardputer check.

Run the signed update scenario in the same isolated Alpine QEMU environment with `python3 tools/test-ostree-boot.py COMPOSE WORK --transactions`. It generates a disposable Ed25519 key pair, rejects an unsigned release and an unprivileged mutation, then boots the signed reserve, its signed successor and the previous commit after rollback. It follows the actual default entry written by the guest at each boot. Both releases in this test use the same kernel.

The layered-update fixture keeps the signed base fixed and publishes a newer jq and dependency index at the same APK repository URL. It checks the package diff, caches the APKs, shuts down the guest-local HTTP mirror, applies from cache and checks both menu roles.

For signed APK layering in the aarch64 guest, pass `--layers APKDIR` with an Alpine repository containing jq, oniguruma and a local pv APK for aarch64. The Alpine x86_64 KVM fixture tests faster client iterations with two different kernel ABIs. Run it inside a disposable Alpine container with KVM access, OSTree, mkinitfs, QEMU, e2fsprogs, GNU coreutils, Python, OpenSSL, patch, Alpine signing keys and access to the official APK mirrors. Supply a native musl client and OCI helper. The compose fixture checks package locks, extensions and both OCI formats. Artifacts and serial logs belong under ignored storage.

```sh
python3 tools/test-apk-ostree-kvm.py "$CLIENT" "$OCI_HELPER" "$VM_WORK"
sh tools/fixtures/ostree-compose.sh "$CLIENT" "$OCI_HELPER" "$VM_WORK"
```

The KVM test substitutes a different signed commit at the requested digest, checks rejection and retries with the original bytes.

The KVM guest verifies the initramfs and kernel selected for each boot, including a quoted kernel argument. It exercises transfer progress, denied/concurrent requests, a signed local HTTPS registry, live apply of the default and an explicitly selected deployment, an independent offline sysroot, and writable state shared across rollback. The build fixture requires skopeo, umoci and yq-go. It needs network access for signed Alpine APKs and uses temporary directories for every output.

The KVM fixture also needs the matching installed `/usr/libexec/apk-ostree/boot`. For focused testing run the [registry and BLS fixture](../../tools/fixtures/registry-bls.sh) as root inside a disposable Alpine aarch64 builder with mount namespaces, OverlayFS, the native OCI importer, skopeo, Cosign 3 and docker-registry. Supply the new client and boot helper. The test uses temporary keys, a local registry, synthetic kernels and a separate sysroot. It checks signature rejection, metadata traffic, cached installation and rollback. It does not boot a kernel or verify firmware.

```sh
bash tools/fixtures/registry-bls.sh "$CLIENT" "$BOOT_HELPER"
```

Use `python3 tools/test-apk-ostree-kvm.py "$CLIENT" --grub "$VM_WORK"` in disposable x86_64 Alpine with KVM, grub-mkrescue, xorriso, mtools and OpenSSL. Seven boots exercise GRUB, kargs, rollback, reboot readiness after cancellation and kargs, D-Bus isolation, malformed state, live overlay cleanup and a signed APK whose mutable defaults survive upgrade, uninstall and rollback. The registry fixture injects interrupted updates on either side of the BLS switch. It limits the OCI cache to an 8 MiB tmpfs and checks that a failed download preserves the previous offline plan. It also accepts x86_64 APKs on x86_64. The separate Cardputer VM runs the packaged U-Boot up to kernel handoff. Its kernel probes emulate firmware state. Only hardware can qualify CM0 tryboot and power cuts. Run `python3 -B scripts/ci/test-oci-history.py` for the offline publication policy tests. The manual acceptance workflow runs them and the Alpine CLI checks in separate stages.

The GRUB guest interrupts first-boot state initialization with a file size limit. It checks atomic directory publication, access and default ACLs, then verifies that a retry preserves a user change.

Set `TEST_APK_DIR` to an absolute directory with one signed native APK each for musl and oniguruma. This optional test removes the input APK after installation, reapplies the local package from cache with the registry stopped and checks the previous layered checkout on rollback. Both modes also switch to a signed file-based OSTree remote without the registry key. The Cardputer case checks the pinned recovery link across a kernel argument edit and rollback with two deployment serials of the same commit.

To check a repository package update with an unchanged OCI base, also set `TEST_OLD_APK_DIR` to a directory with the older oniguruma APK. Both directories must contain the corresponding signed `APKINDEX.tar.gz` for the test architecture. This mode checks the package diff and applies the download offline.

The layer test needs bubblewrap. When running aarch64 under qemu-user on x86_64, set `TEST_BWRAP_ROOT` to a private directory containing the extracted, verified Alpine x86_64 bubblewrap, musl and libcap2 packages. Only namespace setup runs natively. For rootless Podman set `TEST_ROOTLESS_OVERLAY=1` to use `userxattr` in the test checkout. These options apply only to the fixture.

Two focused tests exercise channel publication and transport in disposable local repositories. The first takes the compiled apk-ostree binary and generates a temporary signing key. The second takes the native OSTree helper and runs a slow and stalled HTTP server on loopback. Both can run before preparing APKs or a device update.

```sh
python3 tools/test-update-channels.py "$APK_OSTREE"
python3 tools/test-update-transfer.py "$ALCARD_CONTAINER"
```

To check the VC4 handoff with the packaged boot script and U-Boot binary use the Pi 3 UART-enabled DTB from the QEMU boot fixture. The test builds a temporary SD, runs both historical input bindings, and reads back the handoff and original trees at the U-Boot prompt. Graphics login on the SPI panel is a separate device check.

```sh
python3 tools/test-uboot-v3d.py "$UBOOT_BIN" "$BOOT_SCR" "$PI3_DTB"
```

## Bootloader update

On a disposable copy of the standard Atomic v5 image, the guest uses the installed bootctl and real FAT partition for staging, trial, cancellation, confirmation and ordinary boot. QEMU also runs the packaged Alpine U-Boot and FAT script. The guest supplies a test mailbox, board identity and physical-menu success flag. Repeat on the installed standard v5 card to verify firmware behaviour and physical recovery.

```sh
python3 tools/test-bootctl-vm.py "$ATOMIC_V5_IMAGE" "$NEW_WORK"
python3 tools/test-bootctl-vm.py --recovery "$ATOMIC_V5_IMAGE" "$NEW_RECOVERY_WORK"
```

The separate `--recovery` run starts a trial, boots the FAT kernel and initramfs with the pinned factory command line and tests cancellation. QEMU supplies the kernel directly during guest probes. The two U-Boot handoff tests stop at kernel entry. The mailbox remains simulated.

## Fresh-card channel acceptance

Select these disposable aarch64 VM scenarios when changing apk-ostree, the Settings update flow, enrollment or the image format. Exercise offline Hello, an update with a requested APK, interrupted download and retry, download-only followed by offline apply, skipping a release and switching channels. After rollback and FAT recovery compare the deployment, requested packages and home data. For OCI, check that the client rejects both an invalid signature and a validly signed image for the other board. In both cases verify that the bootable default stays intact.

For SSH provisioning changes, initialize two independent virtual cards. Leave SSH disabled in Hello on one and enable it on the other. Verify the service state, distinct generated host keys and key persistence across a deployment change. Exercise Settings service failures in isolation. On standard v5, include SSH login and host-key continuity in the next relevant update check.

First verify `alcard-keys` is installed and listed in the APK world of the fresh Shell deployment. Then start with a disposable standard v5 Atomic image on its factory remote. Complete Hello offline, enroll the public channel with the packaged keys and repeat enrollment. Verify one APK repository entry, one OSTree remote, the signed index and all three signed profile heads. Stage an update and compare `apk-ostree status --json` before and after reboot. Check the default, booted and reserve checksums, the requested package list and the pinned factory target.

On an enrolled Atomic system, open **System → OS updates** as the administrator created by Hello. Check once against the running version, then publish a signed successor on the test channel and check again. Confirm the available version, choose **Install, reboot later**, and compare the running and next-boot versions with `apk-ostree status --json`. Reboot and check that the installed release is current. On a disposable card, also disconnect the network during a check to inspect the error, and exercise the separate reboot confirmation.

Use a disposable factory build with the packaged keys and a Shell commit different from the public head. The following QEMU probe provisions Graphics with the virtual network disconnected, attaches USB Ethernet for enrollment and boots the selected public deployment offline. It requires outbound HTTPS during the middle boot. A probe on a pre-r12 image supplies the enrollment script from this checkout.

```sh
python3 tools/test-image-hello.py "$ATOMIC_IMAGE" "$NEW_WORK" --enroll-rc
```

To test an interrupted ordinary upgrade, start with a disposable standard v5 Atomic Graphics image. Choose an older signed Shell version still reachable from the public head, with uncached content in the newer release. The probe uses the public verification key from the checkout for a separate VM remote, boots the older public release, and disconnects QEMU USB Ethernet after the client reports a positive system-content transfer. It checks the boot configuration and deployments, reboots offline, retries the same upgrade, boots the new default offline and rolls back through the installed client. It checks the original checksum, the retained newer reserve, the factory pin and the user’s home file across boots. Allow room for the writable 16 GiB sparse SD and the extracted ROOT partition.

```sh
python3 tools/test-image-hello.py "$ATOMIC_IMAGE" "$NEW_WORK" --interrupt-upgrade-from 3.24.4-rc5
```

Use a disposable Alpine 3.25 builder with root inside the container, the checkout and source artifacts mounted read-only, and a writable scratch directory. The rotation probe requires abuild, fakeroot, openssl, ostree, Python 3, Bash, e2fsprogs-extra, mtools, dtc and qemu-system-aarch64. Supply a standard v5 Atomic Graphics image, its adjacent manifest and the matching archive repository. Allow 8 GiB of free scratch space for the package builds, deployments and sparse SD. The test creates disposable RSA and Ed25519 signers. The guest accesses only its loopback HTTP server.

```sh
python3 tools/test-key-rotation.py "$ATOMIC_IMAGE" "$IMAGE_OSTREE_REPO" "$NEW_WORK"
```

The rotation fixture uses the enrollment script from the pinned key package.

The probe builds three versions of the key package and checks signed APK indexes and payloads. It boots the old, overlap and new defaults, then the overlap reserve using the second U-Boot entry and the pinned factory deployment using the FAT kernel and initramfs. Each boot checks the installed trust and the available update path. Each cold pull verifies signed metadata through the parent chain and fetches the key list from the selected commit. QEMU reads the generated U-Boot entries directly. The physical menu and the keys on an existing factory card require a device check. Serial logs remain in the work directory.

## Flatpak access controls

Run this as an ordinary host or guest user with Flatpak, a session D-Bus, the permission store, document portal and usable FUSE. Supply the compiled core unit-test executable from the Cargo output. The fixture creates a temporary user installation and private session bus, exports a local app and runtime, changes real overrides, and grants one document to two application IDs. It checks that resetting one rule restores inheritance and that revoking a document preserves the other grant and the file.

```sh
cargo test --manifest-path rust/Cargo.toml --locked -p alcard-settings-core --features pairing --lib --no-run
bash tools/test-flatpak-access.sh "$SETTINGS_CORE_TEST_BINARY"
```

## Flatpak file chooser

Use a Graphics session at 320×170 with Flatpak, Files and the Alcard portal installed. Verify that the Store icon appears in the Shell menu and the chooser maps with Wayland app ID `alcard-filechooser` without launching Foot. Check live search with 7 and restore the previous filter with Esc. Start a sandboxed application that uses the public FileChooser interface and has no filesystem access to the test directory. Open a known file and check its contents from inside the sandbox through the returned document URI. Cancel a second request with 8. For SaveFile, write a new file, then select it again and verify its contents remain intact until the second Enter confirms replacement. Close a pending request from the application and check that its window disappears. Check the physical keyboard, time to first window and memory separately on the Cardputer. Repeat with OpenGalaxy when the game offers a file dialog.

## Low-battery shutdown

The battery fixture runs with `sh tools/test-battery-guard.sh`. It uses synthetic power-supply events and a mock poweroff to check charging, ambiguous or absent telemetry, 0%, cancellation, all five ticks and a single shutdown request. Check the visible warning, charger cancellation and actual poweroff on a supervised Cardputer.

## Camera framing and shutter

Run `cargo test --locked --manifest-path rust/apps/alcard-camera/Cargo.toml --bin alcard-camera` in the graphical build environment. For both sensor sizes and aspect ratios the synthetic test checks the four corners of the 192×144 or 256×144 preview, the packed luma/chroma crop passed to the JPEG encoder and the handling of short frames.

Source tests reopen per-user settings in a temporary directory and check cancellation, malformed input and write failures. On a standard v5, save 16:9 and 8 MP, switch to video with 7, save 1080p and exit. Reopen Camera and check that video preview is idle at 1080p. Cancel an edit to 720p with Esc and reopen to verify 1080p. Switch back to photo and verify 16:9 and 8 MP.

The ISP tests use synthetic GStreamer video sources. They check that different timestamps cannot be paired and that the shutter can still read the selected frame after a contrasting frame and stream shutdown. On a camera-equipped v5 with Camera closed, run the same test binary with `--ignored --exact isp::tests::measure_cardputer_isp_preview --nocapture` and `LIBCAMERA_RPI_CONFIG_FILE=/usr/share/alcard/camera/still.yaml`. This measures preparation in both aspect ratios using the actual ISP pipeline, discarding frames without saving photos. Measure displayed cadence separately.

On a standard v5, check Z/C on the first settings row in each mode, apply with Enter and verify that 8 cancels an edit. For each photo resolution and aspect ratio, put visible markers near all four edges and move an object while pressing the photo key. Compare the last viewfinder image with the JPEG in the gallery. Check the first shot, several successive shots and switching back from video. Measure preview cadence and time to the saved-file indication on the device.

## ROOT expansion, image identity and keyboard regressions

The focused image/boot helper checks are:

```sh
python3 tools/test-growroot.py
python3 tools/test-image-identity.py
```

The growroot suite checks layout admission, identity preservation and failure/retry behavior. Its real integration cases need `sfdisk`, `growpart`, `mkfs.ext4`, `mkfs.vfat`, `resize2fs`, `dumpe2fs`, `debugfs`, `blkid` and `e2fsck`. Without them, those cases are explicitly skipped. Require the real sparse-file cases in an environment with those tools:

```sh
python3 tools/test-growroot.py --require-tools
python3 tools/test-image-identity.py --require-tools
```

These cases use real partition/ext4 tools on temporary regular files and check the BOOT partition, ROOT UUID and existing ext4 data. They replace mounted-root discovery and the kernel partition-size boundary; they neither mount loop devices nor write a real card. They cannot establish the running Raspberry Pi kernel’s response when enlarging its mounted root partition. The image identity suite covers normal/developer credentials, public-key validation, source identity, a small real FAT/ext4 image and rejection of changed BOOT content. Its integration also requires `mcopy`, `mdir` and `mtype` from mtools; missing tools are explicit skips unless `--require-tools` is set. It does not build or accept the full production image.

The keyboard regression harness compiles the patched M5Stack modifier state machine with a host C compiler and stub input/LED callbacks. Point it at the extracted upstream tree **after** the tracked patches have been applied:

```sh
ALCARD_PATCHED_M5=/absolute/path/to/patched-m5stack-source
python3 tools/test-bsp-keyboard.py "$ALCARD_PATCHED_M5"
```

This checks tap/chord/hold/double-tap ordering, the 300 ms boundary and independent modifier state. It does not load a kernel module or exercise TCA8418 IRQs and physical LEDs. The module builder does not run this harness automatically.

Use `bash build.sh all-v5` to rebuild the complete current package/image inputs and run deep offline image verification. Retain the resulting image, checksum and manifest. Historical acceptance of the nine user/session APKs does not accept a changed kernel, BSP, ROOT expansion helper or full Cardputer image.

## Rust source checks

There are six independent manifests/lockfiles to check:

| Manifest | Scope |
| --- | --- |
| [`rust/Cargo.toml`](../../rust/Cargo.toml) | Console Settings/Hello, setup backend and shared non-GUI crates |
| [`rust/crates/alcard-ui/Cargo.toml`](../../rust/crates/alcard-ui/Cargo.toml) | Shared graphical presentation |
| [`rust/apps/alcard-shell/Cargo.toml`](../../rust/apps/alcard-shell/Cargo.toml) | Shell and radio helper |
| [`rust/apps/alcard-camera/Cargo.toml`](../../rust/apps/alcard-camera/Cargo.toml) | Camera and its native ISP pipeline |
| [`rust/apps/alcard-polkit-agent/Cargo.toml`](../../rust/apps/alcard-polkit-agent/Cargo.toml) | Graphical polkit agent |
| [`rust/apps/alcard-lock/Cargo.toml`](../../rust/apps/alcard-lock/Cargo.toml) | Independent session locker |

Use the native dependencies from [building](building.md). The native source preflight requires Alpine Rust **1.96.1 or newer** and a musl host matching `apk --print-arch`.

A full source pass in an already prepared native environment is:

```sh
for project in rust rust/crates/alcard-ui rust/apps/alcard-shell rust/apps/alcard-polkit-agent rust/apps/alcard-lock rust/apps/alcard-camera; do
  cargo fmt --manifest-path "$project/Cargo.toml" --all --check
  cargo test --manifest-path "$project/Cargo.toml" --locked --all-targets
  cargo clippy --manifest-path "$project/Cargo.toml" --locked --all-targets -- -D warnings
  cargo build --manifest-path "$project/Cargo.toml" --locked
done
cargo test --manifest-path rust/crates/alcard-ui/Cargo.toml --locked --features artwork
python3 tools/audit-shell.py
```

`audit-shell.py` calls `cargo metadata --locked` to inspect resolved dependency graphs. It therefore requires Cargo and available dependencies; it is not a Python-only offline syntax check. It verifies, among other boundaries, that Console remains GUI-free and that Shell does not absorb authentication dependencies.

The existing host-side shortcuts use the prepared Alpine aarch64 Distrobox:

```sh
bash build.sh polkit-check
bash build.sh shell-check
bash build.sh lock-check
```

These commands select distribution `/usr/bin` Rust tools and isolated Cargo directories to avoid shared-home host shims. They do not replace the separate console workspace check. They also do not prove that the graphical agent or locker has authenticated a real login.

### Offline native Alpine source pass

[check-alpine-source.sh](../../scripts/check-alpine-source.sh) supports Alpine 3.25 **x86_64 or aarch64** and does not create the environment itself:

```sh
bash scripts/check-alpine-source.sh preflight
bash scripts/check-alpine-source.sh source
```

Populate its native Cargo cache first, or point `ALCARD_CARGO_HOME` at an existing compatible cache with all six projects' dependencies. Source mode uses `--offline --locked`; it does not silently install missing prerequisites. Preflight checks tools, native libraries, PAM development files, the cache and AF_UNIX socket availability. Exit status 2 means blocked prerequisites, not a failed application test. Source mode creates a new evidence directory and fingerprints inputs before/after the run.

An aarch64 success does not establish x86_64 acceptance. Record each actually executed architecture separately.

## Process fixtures and production package checks

The following source tests exercise session supervision with controlled subprocesses rather than touching an existing desktop session:

```sh
python3 tools/test-session-client.py --shell /bin/sh
python3 tools/test-audio-session.py --shell /bin/sh
python3 tools/test-tty1-dispatch.py --shell /bin/sh
```

Use `/bin/ash` in Alpine to validate its actual POSIX shell. Temporary fixture directories and child processes are part of these tests. Their success is not evidence that a device's audio codec, PAM configuration or radio works.

Production recipes build the selected Rust executables with `--release --locked`. The installed-package check compares ELF hashes with the release outputs and checks the exact runtime file lists. The session receipt also compares six binaries or data files across the build inputs, signed APKs, clean root and running container. [Production verifier](../../tools/verify-production-build.py)

After building the required signed session APKs, the supported local package installation check is:

```sh
bash build.sh shell-install-verify
```

It uses a disposable rootfs under `.alcard-local/`. Read [packaging](packaging.md) for the exact package set and install behavior. A package-content success is still distinct from login/VM acceptance.

## One workflow and one runner

[Alcard CI](../../.github/workflows/ci.yml) is the only workflow. Each run has one `ubuntu-24.04-arm` job. A repository-wide concurrency group prevents overlapping runs; stages inside the job are sequential. There is no architecture or login-mode job matrix.

| Manual mode | Work performed |
| --- | --- |
| Manual `static` | Static source audit, documentation/link checks and inexpensive CI/metadata fixtures |
| Manual `source` (default) | Preflight and all six native Alpine workspace checks |
| Manual `acceptance` | Preflight, source checks once, private D-Bus cases, fresh current APKs, installed runtime, Shell login, interactive Hello and installed Settings |
| Manual `hello` with `baseline_run` | Verify an earlier run's APK/runtime/login evidence and unchanged production inputs, then run a fresh persistent Hello/Settings guest with those exact signed APKs |

Start a run from **Actions → Alcard CI → Run workflow** and select the branch and mode. From the command line, for example, use `gh workflow run ci.yml --ref main -f mode=source`. Pushes and pull requests do not start the workflow.

The host orchestrator [run.sh](../../scripts/ci/run.sh) requires one disposable non-root Actions runner; it deliberately refuses an ordinary workstation invocation. [container.sh](../../scripts/ci/container.sh) installs dependencies and isolated test services only inside its disposable Alpine container, with source/package builds under a normal build user. Do not run fixture root-setup portions on a workstation or installed Cardputer.

Source mode has a 25-minute internal budget and a 35-minute workflow limit. Acceptance has a 55-minute internal budget and a 65-minute workflow limit. Hello continuation has a 20-minute internal budget and a 25-minute workflow limit. The additional workflow allowance covers setup, cache and artifact handling. A timeout is a failed or cancelled check, not partial acceptance.

### Source mode

The source gate runs static preflight, formatting, tests, Clippy and compilation across all six workspaces, then the dependency architecture audit and session/audio/tty dispatcher fixtures. The native source helper uses the prepared Alpine toolchain and locked dependencies. Report the actual architecture; ARM64 success does not imply an x86_64 run.

The inexpensive orchestration fixtures can also run locally:

```sh
python3 scripts/ci/test-select.py
python3 scripts/ci/test-hello-baseline.py
python3 scripts/ci/hello/test-platform.py
python3 tools/test-package-metadata.py
python3 scripts/ci/settings/test-observer.py
```

They test manual mode selection, CI script names against Python standard-library collisions, safe startup of the Settings protocol runner, metadata parsing/drift and the private terminal observer's framing and redaction. The startup check stops at the runner's environment guard; it does not start a private bus or execute an integration case. These fixtures do not replace the application source or runtime gates.

The baseline fixtures reject untrusted or incomplete receipts, modified production inputs and invalid archives. The QMP fixtures use small pipe peers to check startup diagnostics, reply handling, deadlines and cleanup without QEMU or guest code. For either VM mode, the Actions runner also initializes the actual Hello QEMU platform with stopped VCPUs and no disk, kernel or credentials before the expensive gates. The shared virtual NIC arguments explicitly disable the unused PXE option ROM. A successful platform check establishes QEMU startup, not a guest boot or a Settings result.

### Manual acceptance mode

Select the desired ref in GitHub Actions and choose `acceptance`. All stages use the current checkout and run sequentially on the same runner:

1. Perform the native Alpine source gate once, then explicitly run the NetworkManager/BlueZ private-bus integration cases as the ordinary build user.
2. Build a fresh signed set of all user/session APKs and verify production binaries and payloads. The clean-root MeshTerm check opens the installed CLI, imports its SPI/Bluetooth modules and verifies the 12-pixel Terminus face. RF exchange requires hardware.
3. Install that exact set into the disposable native environment and exercise [session runtime](../../scripts/check-session-runtime.sh).
4. Stage the same signed APKs for one login guest base; do not rebuild a different set between levels. Before copying and again inside the guest builder, CI compares the exact APK filenames and versions with the current user/session package recipes.
5. Exercise the Shell session and authenticate through its login, locker and polkit agent.
6. Run interactive Hello, installed Settings, reboot/persistence checks and the bounded idle-measurement scenario with those same APKs through the [Hello harness](../../scripts/ci/hello). The [Settings harness](../../scripts/ci/settings) reuses this persistent guest and its provisioned ordinary account.

Native cases include real compositor/PAM and isolated PipeWire where specified; battery/backlight and mutating login1 operations use controlled fixtures. Virtual output hotplug does not establish SPI display hotplug or physical power savings. The VM uses Alpine userland on its virtual kernel, not the Cardputer firmware/BSP. See [power and audio](power-audio.md) and [security](security.md) for feature boundaries.

The workflow caches dependencies and compiler output under `.alcard-local/ci-cache/`; full acceptance always builds fresh APKs. Packages use ephemeral CI signing keys, not a public release key. Private guest credentials, full guest disks and signing private keys are excluded from uploaded evidence and cleaned by the harness.

### Hello continuation from accepted APK/runtime/login stages

Use manual mode `hello` and provide `baseline_run` when a trusted full acceptance run completed its source, protocol, APK, native runtime and the Shell login stage, and only Hello/Settings needs another pass. The run must be a completed manual `Alcard CI` run on `main` in the same repository, with an available artifact from its exact attempt. Its commit must be an ancestor of the current checkout. An overall failed run is eligible only when the preceding six stages passed and its final failure was the Hello/Settings stage.

[hello-baseline.py](../../scripts/ci/hello-baseline.py) retrieves the artifact with the workflow's read-only Actions token through `gh api`. It checks the archive digest and paths, the original clean source fingerprint against Git, successful component receipts, the APK hashes and the public signing key. Production inputs must match the current clean checkout. The only permitted differences are the documented CI orchestration/continuation files, the Hello/Settings harness and Markdown files under `docs/`; changes to production code, recipes, lockfiles, native acceptance gates or other build inputs require full `acceptance`.

The continuation imports those exact signed APKs, creates a fresh private Hello guest and runs the ordinary interactive Hello, Settings, reboot/persistence and idle-sampling scenarios. It skips Cargo caches, package compilation, native runtime and the already accepted Shell login pass. Imported evidence and `verification.json` live under `.alcard-local/ci/hello/baseline/`; the current continuation result is `.alcard-local/ci/hello/result.json`. Inspect both source identities and their shared APK hashes. A successful continuation is a composite receipt with explicitly reused scopes; the original failed run remains failed. Expired, incomplete or incompatible baseline artifacts require a new full acceptance run.

### Results and artifacts

Public output is collected under `.alcard-local/ci/`, `.alcard-local/ci-packages/` and `.alcard-local/ci-login/evidence/`. Native stage receipts are under `.alcard-local/ci/source/` or `.alcard-local/ci/acceptance/`. The workflow uploads `alcard-CI-ARM64-${run_id}-${run_attempt}` with three-day retention. Inspect both the stage result and the tested source/package identity.

CI output belongs to the run, not to a growing collection of committed checkpoint files. A distributed release must retain its own durable source SHA, toolchain/container identity, package inventory, binary/image hashes, notices and required source. Short-lived CI artifact retention is not a release archive.

## NetworkManager and Settings acceptance boundaries

The source suite retains parser, IPv4 argument and TUI rendering checks. The acceptance mode adds two separate integration boundaries; inspect their individual receipts before claiming a pass.

The persistent Hello guest uses an isolated virtual Ethernet interface and the actual installed NetworkManager service. Settings runs as the provisioned ordinary user on a controlling terminal. The harness prepares conditions and reads back state; the production TUI performs the requested mutations. Scenarios cover a newly created profile, activation, static IPv4/DHCP transitions, service unavailability, doas and root-password/su, refusal/Ctrl+C and terminal restoration, the shared system language, and reboot persistence. The normal Shell login pass separately checks Settings on a terminal after Shell logout.

The [private-bus runner](../../scripts/ci/settings-services.py) executes the production client/agent code against simulated NetworkManager and BlueZ peers. The cases check operation ownership, delayed replies, service/device disappearance and Bluetooth prompt/cancel lifecycles without depending on radio hardware. Their result must name the simulated participant. Passing these cases does not prove that real NetworkManager accepts a Wi-Fi password or that a physical Bluetooth device pairs.

For Bluetooth sharing, use the pinned `alcairn-libs` and `alcard-files` checkouts with their submodules. With dbus-daemon and dbus-run-session available, run `cargo test --locked -p alcard-bluetooth -- --include-ignored` and `cargo test --locked -p alcard-share` in the library repository. Run `cargo test --locked -- --include-ignored` in Files. Private peers exercise power, recipient selection, pairing, Object Push completion and cancellation. The Files test checks that nothing is sent before confirmation and that a temporary ZIP disappears after a mixed batch.

In the standalone `alcard-store` checkout run `cargo test --locked` and `tools/test-store.sh`. The isolated test uses separate local app and runtime repositories. It covers installation, cancellation, update, removal and local bundles. Separately test the installed aarch64 APK on standard v5. Open a bundle from Files, review the transaction, return to the same panel and check the project remote with a missing runtime. A desktop test does not establish device or production remote acceptance. Verify the Catalog filter survives a restart, leaves Installed and Updates unchanged and still works after resizing the Store on HDMI.

Check that the unprivileged `/usr/libexec/alcard/opp-channel` helper returns the RFCOMM channel advertised by the selected Object Push service. The private bus test covers the Channel byte, missing channel and failed negotiation before SendFile. On standard v5, send a ZIP larger than 25 MiB from the installed Files package, check for a completed transfer and verify archive integrity on the phone. Check the kernel log for controller resets. A standalone transport test does not cover the packaged UI.

On a standard v5 with the installed packages, confirm the recipient address, compare a received file and an extracted folder with the originals and verify that the clipboard survives. Check rejection, retry and cancellation on a real OPP receiver. Verify that hiding and reopening the transfer preserves both panels.

On the handheld, check that navigation skips both network headings. Test 5 with cancellation, 6 for Wi-Fi profile actions and 7 for addresses. Start entering a password, change the order or visibility of nearby networks and wait at least 15 seconds. Verify the original SSID and adapter remain visible, digits 4–8 enter text and cancellation resumes scanning. With a test network, verify the resulting connection matches the selection.

Open/protected Wi-Fi, wrong credentials, the actual adapter's saved-profile reconnect behavior, RF conditions and physical Bluetooth interoperability remain separate acceptance work. An Ethernet DHCP result is evidence for Ethernet and the exercised Settings path. It is not Wi-Fi authentication evidence. Physical adapters and platform behavior require the intended device or a separately identified radio-capable test platform.

## Files and removable media

Run `cargo test --locked -- --include-ignored` in the pinned Files checkout. The GIO round trip uses local test directories. Check the installed desktop's D-Bus activation files, GVfs monitors, FUSE helper and libmtp rules. On standard v5 add, rename and reorder two favorites, restart Files and check persistence. Insert a disposable USB drive, open it in both panels, check properties, copy a file, close open files and unmount. Verify that both panels return home and the system card never appears as removable. Connect an unlocked Android phone in MTP mode, copy a folder both ways, compare checksums and test a duplicate name and cancellation. Record physical results separately.

## Console and profile switching on the finished image

Run the Atomic v5 image probe in a disposable QEMU environment with Python, qemu-system-aarch64, fdtput, debugfs and mtools. Allow space for a partition copy and a sparse 16 GiB virtual card. It checks interrupted Hello, retry, the first Shell frame, reserve boot and pinned FAT recovery with the same home directory.

```sh
python3 tools/test-image-hello.py "$ATOMIC_IMAGE" "$NEW_WORK"
```

## Physical acceptance and release evidence

All physical Cardputer checks use standard v5. For changes to boot, storage or the board stack, use the installed card for the affected steps. Record the SKU, source revision, image hash, packages, kernel ABI and firmware. On that card check Hello, ROOT growth, login to Shell, enrollment, warm reboot, keyboard selection of reserve and FAT recovery, return to default, and shared home and swap across deployments as applicable. For a changed boot chain, exercise rollback with the matching kernel, initramfs and modules. Select peripheral tests from the [hardware matrix](hardware.md) and boot failure cases from the [boot guide](boot-updates.md).

For Lite, verify the board package, DT configuration, factory image, target identity and cold signed OCI import. There is no physical Lite testing program. Exercise maintenance-channel selection with a signed repository and VM. Before promoting stable or series tags, match their OCI digests to the signed commits for the intended target.

For first-card acceptance, collect `alcard-diag` from a root shell as described in [hardware](hardware.md). Use a card larger than the image, compare the BOOT partition and stable root identifiers before/after expansion, check `df -h /` and `/var/log/alcard-growroot.log`, then reboot normally and confirm persistent data and idempotent behavior. Separately test the pending-reboot path and interruption recovery on a disposable test card. Those are physical acceptance tasks; sparse-file results do not mark them passed.

A release receipt should distinguish PASS, FAIL, BLOCKED, NOT RUN and CANCELLED, identify the tested SHA and package set, and retain failures instead of editing them away. An ignored integration test is not a pass. A composite result must name the successful subsets and prove the package/source relationship; it must not change the overall result of an earlier failed run.

Resource measurements must state VM/device, RAM/vCPU configuration, settling/sample interval, PSS versus RSS, CPU denominator and instrumentation overhead. Use summed PSS for process groups, not summed RSS. Two memory endpoints are not a peak or leak test. A VM measurement does not establish Cardputer resource use or a controlled comparison between two revisions.
