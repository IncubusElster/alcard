# APK packages and ownership

**Language:** English · [Русский](../ru/packaging.md)

> Scope: current source tree · Updated: 2026-12-06

Alcard uses Alpine APK for image construction and installed software. The 22 recipes comprise six hardware/BSP/board packages, twelve user/session packages, two Atomic deployment packages and the shared `alcard-keys` and `alcard-bootctl` packages. Each image selects one board profile. Alpine supplies additional dependencies.

## Shared Rust sources

Alcard builds from a snapshot of `alcairn-libs`. The [workspace manifest](../../rust/Cargo.toml) records the Git revision in `workspace.metadata.alcairn-libs.revision`. The [shared crate directory](../../rust/crates/) matches `rust/crates` at that revision. Console applications use input, localization, Settings and lock state. Graphical applications use the separate UI workspace. The [Hello crates](../../rust/hello/) belong to the setup frontend and backend.

When importing a library change, fetch the pinned revision from the library repository, then compare the source and artwork used by the build. To compare committed snapshots, run this from the Alcard repository root.

```sh
rev=$(python3 -c 'import tomllib; print(tomllib.load(open("rust/Cargo.toml","rb"))["workspace"]["metadata"]["alcairn-libs"]["revision"])')
git diff --exit-code "$rev" HEAD -- rust/crates fonts/alcard-pixel/source/AlcardPixel-Regular.hex assets/icons/outline assets/icons/solid assets/icons/status
```

A clean Alcard checkout includes the snapshot for offline builds. The standalone Camera repository pins the same library revision as a Git submodule.

The workspace field `workspace.metadata.alcard-settings.revision` records the standalone Settings and Hello revision. That repository builds `alcard-settings` and `alcard-setupd` against its pinned `alcairn-libs` submodule. In a prepared Alpine aarch64 builder, set `ALCARD_HELLO_SOURCE` to the absolute path of a recursive checkout when running `bash scripts/build-hello.sh build`. The Alcard checkout supplies the recipe and signing tools. Without the override the builder uses its included source snapshot.

The standalone Shell repository builds both `alcard-shell` and `alcard-radio-helper`. Its revision is recorded in `workspace.metadata.alcard-shell.revision`. To package a recursive checkout in the Alpine aarch64 builder, set `ALCARD_SHELL_SOURCE` to its absolute path and run `bash scripts/build-shell-apk.sh build shell`. The builder takes the radio policy from that checkout and the icons from its pinned `alcairn-libs` submodule. With the variable unset it uses the snapshots in Alcard.

The `alcard-hello` APK uses Alpine console maps and standard XKB layouts on systems without a board keyboard. The Cardputer image installs `alcard-setup-zero` and its keyboard package. It retains the board maps, XKB variants and CAP access for the provisioned account.

The Locker revision is recorded in `workspace.metadata.alcard-lock.revision`. To build its APK from a recursive checkout, set `ALCARD_LOCK_SOURCE` to the absolute checkout path and run `bash scripts/build-shell-apk.sh build lock` in the Alpine aarch64 builder. By default the builder uses the included Locker snapshot. The package installs the executable beside Shell at `/usr/bin/alcard-lock` and the Alpine policy from `data/alcard-lock.alpine` at `/etc/pam.d/alcard-lock`. The Ubuntu integration fixture uses `data/alcard-lock.ubuntu`.

The graphical polkit agent revision is pinned in `workspace.metadata.alcard-polkit-agent.revision`. To package a recursive checkout, set `ALCARD_POLKIT_SOURCE` to its absolute path and run `bash scripts/build-shell-apk.sh build polkit` in the Alpine aarch64 builder. The default source is the snapshot in Alcard. The agent APK installs `/usr/bin/alcard-polkit-agent`. The session supervisor starts it as the logged-in user. Alpine packages the authority in `polkit-elogind` and the authentication helper and PAM service in `polkit-common`.

Both `apk-ostree` packages use the project revision in `workspace.metadata.apk-ostree.revision`. To build from a standalone checkout in the prepared Alpine aarch64 builder, set `ALCARD_APK_OSTREE_SOURCE` to its absolute path. From Alcard run `bash scripts/build-shell-apk.sh build apk-ostree` for the client, daemon and runtime files, then `bash scripts/build-ostree-oci.sh build` for the optional transport. Without the variable both workers use the source snapshot in Alcard. The OCI recipe verifies the pinned bootc archive, entry point and patches with SHA-512 and uses the upstream Cargo.lock. Set the same variable to a path visible inside the image builder container when composing an Atomic image. The image builder and the client then use the same checkout for the [mkinitfs patch](../../rust/apps/apk-ostree/data/initramfs-init.patch).

## Independent APK repository

The [alcairn-aports revision](../../packaging/alcairn-aports.rev) selects the standalone Alpine recipes for the six application packages, the OCI helper, public keys and Cardputer desktop session. From that checkout run `python3 prepare-sources.py /path/to/source-repositories` to generate the local archives. Each application APKBUILD verifies its Git archive and builds the release binaries with the committed Cargo.lock. In a prepared aarch64 builder, use `abuild -C alcairn/alcard-camera -P "$out"` for Camera, with `out` set to an absolute output directory. The repository and signed index are under `$out/alcairn/aarch64`. For `image-atomic-v5` and `ostree-compose-v5`, build all nine signed APKs in that repository. Set `ALCARD_APORTS_REPO` to the absolute repository directory visible inside the build container (the parent of `aarch64`, default `.alcard-local/packages/alcairn`). Keep the board APKs in `.alcard-local/packages/alcard`. The image builder checks the package signatures before installation. APK resolves both signed indexes together. The Atomic manifest records the recipe commit and SHA-256 of each selected APK. The legacy package workers use the recipes under `packaging/apk`.

When advancing the pin, run `python3 tools/lock-aports.py /path/to/alcairn-aports > packaging/alcairn-aports.lock.json` in Alcard and review the package versions and dependencies. This command reads the pinned Git objects. Building the card from the signed repositories requires no source checkout of the applications.

## Current source versions

The [APKBUILD files](../../packaging/apk/) are the authority for `pkgver`, `pkgrel`, dependencies and file ownership. [package_metadata.py](../../tools/package_metadata.py) reads declarations without executing the recipes; builders and verifiers use this shared reader. The package inventory below describes source responsibilities. A source recipe version alone does not establish an accepted binary release.

Read current values directly from the recipes:

```sh
python3 tools/package_metadata.py manifest
python3 tools/package_metadata.py filename --group user
python3 tools/package_metadata.py kernel-version
python3 tools/package_metadata.py kernel-abi
```

| Package | Responsibility |
| --- | --- |
| `alcard-keys` | APK and OSTree release verification keys shared by Classic and all three Atomic profiles |
| `apk-ostree` | Console client for OSTree deployments, included in the standard v5 atomic compose |
| `apk-ostree-oci` | Pinned OSTree native container transport and skopeo for the standard v5 atomic compose |
| `alcard-kmods-rpi` | External M5Stack modules for the exact Raspberry Pi kernel ABI |
| `alcard-firmware-zero` | ST7789 MIPI DBI initialization and BMI270 data firmware |
| `alcard-bootctl` | Boot inventory, offline signed-package payload checks and one-shot standard v5 updates |
| `alcard-boot-zero` | Four shared v5 DTBO files, guarded ROOT expansion and hardware diagnostics |
| `alcard-bsp-zero` | Dependency-only hardware bundle |
| `alcard-board-zero-v5` | Standard v5 active boot configuration |
| `alcard-board-zero-v5-lite` | Alternative v5 Lite boot configuration |
| `alcard-setup-zero` | Cardputer CAP group, udev rules and kernel module configuration; selects the board keyboard |
| `alcard-keyboard-zero` | US/RU/ES/DE XKB and console layout data |
| `alcard-fonts-console` | Regular/Bold PSF2 console fonts |
| `alcard-fonts-gui` | Regular/Bold TTF fonts for applications such as Foot |
| `alcard-desktop-minimal` | labwc and Foot fallback session |
| `alcard-hello` | Ratatui Settings/Hello, setup backend, firstboot/login entry points, shared radio service configuration |
| `alcard-shell` | Shell and restricted radio helper |
| `alcard-polkit-agent` | Graphical authentication agent |
| `alcard-lock` | Independent session locker and its PAM profile |
| `alcard-camera` | Fullscreen camera, gallery, GStreamer capture and playback helpers |
| `alcard-meshterm` | MeshCore terminal application for the LoRa Cap |
| `alcard-desktop-shell` | Main graphical session, supervision and PipeWire integration |

Rebuild the standard board package before running `bash build.sh bootctl`. Bump the bootctl APK revision when the signed board package, Alpine U-Boot pin or dispatcher changes. The utility embeds the digests of the exact signed inputs and rejects a mixed bundle.

There is no current `alcard-repository`, `alcard-base`, `alcard-board-zero`, v3 profile or separate GUI Settings APK. `alcard-base` names an Atomic branch. `alcard-settings` is the executable shipped by `alcard-hello`.

## Hardware package boundary

The fixed kernel base is `linux-rpi=6.18.66-r0`, with ABI `6.18.66-0-rpi`. The external-module package is `alcard-kmods-rpi=6.18.66-r0`; its revision is maintained separately from the kernel package revision. Matching `linux-rpi-dev` is a build dependency and is not installed on the target merely to support modules.

| Owner | Installed material |
| --- | --- |
| Alpine `linux-rpi` | Kernel image and standard kernel modules |
| Alpine `raspberrypi-bootloader` | Raspberry Pi boot firmware |
| Alpine `u-boot-raspberrypi=2026.10-r3` (standard v5) | `/usr/share/u-boot/rpi_arm64/u-boot.bin`, staged on FAT as `alcard-uboot.bin` |
| Alpine firmware packages | Standard firmware, including Broadcom resources required by the selected platform |
| `alcard-kmods-rpi` | `/usr/lib/modules/<ABI>/extra/alcard/*.ko` and `/usr/share/alcard/kmods-rpi-selection.txt` |
| `alcard-firmware-zero` | `/usr/lib/firmware/cardputerzero,st7789v.bin`, `/usr/lib/firmware/bmi270-init-data.fw`, source description and Bosch notice |
| `alcard-boot-zero` | Shared overlays under `/boot/overlays/`, `/usr/libexec/alcard/growroot`, its OpenRC service and `/usr/sbin/alcard-diag`; no active `alcard.cfg` |
| One board-profile APK | `/boot/alcard.cfg` |
| `alcard-board-zero-v5` | `/usr/share/alcard/boot/boot.scr` and `menu.img`, copied to FAT as `boot.scr` and `alcard-menu.img` |
| `alcard-bsp-zero` | Exact dependencies only; no duplicated payload |

Both board profiles depend on the common BSP and conflict with one another. The common BSP does not select a profile. The standard profile enables the BMI270/BMM150 overlay; Lite omits the absent sensors. The standard profile enables the IMX219 with `rotation=0`. See [hardware](hardware.md).

The kmods build chooses stock or vendor providers from the exact kernel configuration and exported symbols. It must fail on unresolved duplicate providers or ABI mismatches. `powerfail_suo` is included with the tracked shutdown backport; its userspace handoff is adapted for OpenRC. Firmware, DT and layout data have separate owners; no factory `.ko` from another kernel is copied into the system. Alpine's kmod integration supplies dependency indexes; isolated verification also invokes `depmod` explicitly against the target `/usr/lib/modules` tree.

The boot APK depends on OpenRC and the partition/filesystem tools needed on the device, including `cloud-utils-growpart` and `e2fsprogs-extra`. The image builder enables `alcard-growroot` and `alcard-swap` in the boot runlevel; installing the APK alone is not evidence that its service has run. The package contains separate GPL-2.0-only DT material and GPL-3.0-or-later Alcard helpers. See [boot and updates](boot-updates.md) for the expansion guard and [hardware](hardware.md) for diagnostics.

## User and session package boundary

| Owner | Main files or behaviour |
| --- | --- |
| `alcard-hello` | `/usr/bin/alcard-settings`, `/usr/sbin/alcard-setupd`, Settings desktop entry, tty1 dispatcher, firstboot and session startup helpers, greetd/PAM configuration, BlueZ activation/configuration |
| `alcard-keyboard-zero` | `/usr/share/X11/xkb/symbols/alcard`, `/usr/share/alcard/keyboard/console/*.bmap.gz`, source maps and layout catalog |
| `alcard-fonts-console` | `/usr/share/kbd/consolefonts/AlcardPixel-*.psf` |
| `alcard-fonts-gui` | `/usr/share/fonts/alcard/AlcardPixel-*.ttf` |
| `alcard-desktop-minimal` | `/usr/libexec/alcard/wayland-session`, fallback labwc assets and Foot configuration |
| `alcard-shell` | `/usr/bin/alcard-shell`, `/usr/libexec/alcard/alcard-radio-helper`, radio polkit policy and Shell icons |
| `alcard-polkit-agent` | `/usr/bin/alcard-polkit-agent` |
| `alcard-lock` | `/usr/bin/alcard-lock`, `/etc/pam.d/alcard-lock` |
| `alcard-camera` | Camera executable, desktop entry, capture helper, timestamp filter, libcamera settings and the seat-access rule for the DMA heap |
| `alcard-meshterm` | `/usr/bin/meshterm`, `/usr/bin/alcard-meshterm`, `meshterm.desktop`, `/usr/lib/alcard/meshterm`, `/usr/share/alcard/meshterm` |
| `alcard-desktop-shell` | Main Shell session/client, audio supervisor, primary labwc configuration, file chooser executable and its desktop portal and D-Bus registration, session runtime dependencies |

`alcard-hello` owns the NetworkManager and BlueZ integration retained in Console. Classic Hello removes the graphical and login packages for Console and retains both graphical sets for Graphics and Graphics Minimal. Atomic Hello selects a signed base, Foot or Shell profile. [Installation](installation.md) · [Security](security.md)

Camera builds from the independently locked [Camera workspace](../../rust/apps/alcard-camera/Cargo.toml). Its ISP and GStreamer capture helper live with the application. Shell and Camera use the same themed artwork from Alcard UI.

The full image installs Camera separately from the Shell session. Camera updates use the `alcard-camera` package. The main session depends on Shell, its polkit agent, the locker and the minimal profile. Its PipeWire/WirePlumber/Pulse/ALSA compatibility stack is session-owned. The minimal profile does not acquire that stack solely for Shell controls. Runtime clients such as `wpctl`, `pw-dump`, `nmcli`, BlueZ and polkit are target dependencies; their presence in a developer's host PATH is not proof of the target dependency closure.

## How builders produce signed APKs

The host [build entry point](../../build.sh) dispatches to dedicated scripts in a persistent Alpine aarch64 environment. Working files, caches, archives, indexes and APKs are under the ignored `.alcard-local/` directory. Builders use `abuild -d`: prepare dependencies and keys explicitly before building.

Rust builders use native Alpine tools, committed lockfiles and `cargo build --release --locked`. They stage the resulting ELF binaries and selected runtime assets into deterministic tar/gzip archives. The Rust APKBUILD recipes package those prebuilt artifacts; the recipe alone is not the complete Rust compilation procedure. Publish the source commit, locks and builder provenance alongside a future binary release.

The MeshTerm recipe pins its upstream Git archive and Python inputs by SHA-512. The builder verifies these checksums, compiles spidev for Alpine aarch64 and installs private Python modules alongside ordinary APK dependencies.

For recipes that stage local sources, empty `sha512sums` are filled by `abuild checksum` in the disposable recipe copy, then `abuild` creates signed packages and indexes. This does not disable signature verification. External M5Stack modules use commit `a3fd3e83c0247e16e194e7e40f7fc1f5be933dd4`; patches apply to extracted build sources, not to the cached upstream checkout. The firmware recipe retains `4f7aeee9fc103ebb03d22cac476bb191ecfb321e` for the unchanged, hash-checked BMI270 bytes; the local LCD table also retains its original provenance.

[Production verification](../../tools/verify-production-build.py) rejects test, benchmark and example artifacts, validates expected release binary paths, and compares installed binaries with the release build. Its installed-package check uses an exact file allowlist. Separate test sources remain in Git and are not installed as runtime payload.

License declarations apply to their actual content. The project license does not replace GPL-2.0 BSP provenance, the LCD/Bosch firmware terms or CC0 font terms. See [licensing](licensing.md).

## Dependency and update policy

Kernel changes form a coordinated release unit:

1. Obtain matching `linux-rpi` and `linux-rpi-dev` for the chosen Alpine stable branch.
2. Recheck Kconfig, `Module.symvers`, providers, module ABI and `MODPOST`.
3. Rebuild modules and affected firmware/DT/profile packages.
4. Verify both mutually exclusive profiles in clean root filesystems.
5. Validate the actual boot payload and hardware before promoting a supported release.

An APK dependency pin protects dependency resolution; it does not synchronize FAT or preserve an old kernel's modules across a kernel update. The current image also pins the kernel in `/etc/apk/world`. A future new-kernel release needs an intentional world-pin transition, preserving the old ABI tree while it is needed. Force options and manual package-database changes are not the normal update procedure. See [boot and updates](boot-updates.md).

## Release repositories and enrollment

The image builder reads signed Alcard APKs from `.alcard-local/packages/alcard/aarch64/`. Fresh images use Alpine `v3.25/main` and `v3.25/community`. Atomic includes three signed factory profiles for offline setup. Run `doas alcard-enroll-rc` once, then choose `stable`, `dev` or `3.25` in Settings → System → Update channel to follow a public profile.

A supported release channel requires a trusted public key/fingerprint, signed index, versioned architecture/Alpine branch, complete compatible package sets, retention of exact upstream APK inputs and a documented key-rotation procedure. Private signing keys stay outside Git and ordinary release artifacts. Testing and stable promotion must describe the actual acceptance level. On standard v5, the unified system update stages a managed U-Boot trial when the signed bundle changes. See [Boot and updates](boot-updates.md).

### Hosting APK and Atomic releases

For an incremental release, preserve the previous APK world requests and refresh the exact Alcard pins against the newly installed inventory with `python3 tools/check-release-world.py --refresh-project-pins "$root"` while the tree still has `etc/apk/world`. Run it again without the refresh flag before signing each profile. Test the next release from an older deployment with a real layered package such as fastfetch. A pristine upgrade skips APK resolution and cannot detect stale pins.

The Alpine 3.25 channel uses two signed steps for existing cards. Under `/ostree/v5/`, `releases/v5/<profile>` carries the last 3.24 bridge and `releases/v5/alpine-3.25/<profile>` carries its successor. Preserve both refs and both signed APK indexes (`/apk/v3.24/alcard`, `/apk/v3.25/alcard`) when promoting a release. Each 3.25 profile must descend from its bridge commit. This lets an rc12 client install the bridge with its original repositories before solving user layers against 3.25.

The experimental Alcard host is `https://alcard.166-1-227-122.sslip.io`. Each Alpine branch has all three Atomic profiles. Use its matching `/apk/v3.24/alcard` or `/apk/v3.25/alcard` repository alongside Alpine main and community. The aarch64 index includes architecture-independent packages. Serve their signed payloads under `noarch/` as well as the aarch64 repository layout.

The SHA-256 fingerprints below cover the exact public key files shipped through the trusted bootstrap path. The server also serves these files under `/keys/`.

```text
597b7b0f4f7862a4393e54152f2e5b0229d6aff9601f97cf96bcadee109eae28  alcard-rc.pub
ccebbf45dc380f47723a916a7a27912e32979bea2f9b9352d8944081169c8e71  elster-6af75a24.rsa.pub
```

Build the signed `noarch` package with `bash build.sh keys`. Each published rc6 Atomic profile lists `alcard-keys` in its APK world, so `apk-ostree upgrade` delivers it with the signed release. Fresh Classic and Atomic images retain the unversioned `alcard-keys` entry in `/etc/apk/world`. APK keeps the package when graphical components are removed and can upgrade its version. The package owns the Alcard APK key in `/etc/apk/keys/` and the OSTree key list in `/etc/apk-ostree/keys/alcard-rc.keys`. The channel reads the relative link `alcard-rc.pub` in that directory. Alpine supplies its own `alpine-keys` package. The pinned factory deployment uses the factory key from its image.

On a card manually enrolled before rc6, boot rc6 and run `doas sh tools/migrate-rc-key.sh` from a copy of the project. The migration checks the original enrollment fingerprint, supplies the same public key in the local configuration of older deployments, and switches the shared enrollment file to the package’s relative link. An installation that retains the packaged link needs no migration.

To rotate keys, first distribute both old and new public keys through a release trusted by the old keys. Use a separate RSA filename for each APK signer and one Ed25519 public key per line in the OSTree key list.

Bind each transition commit to its profile branch and a separate retained transition ref for that profile, then sign the commit with both Ed25519 keys. Keep that ref at the transition commit, alongside an APK index and key package signed by the old RSA key. An old-only client must be able to fetch this ref when the profile head already requires the new key. Boot the overlap release before rebasing to the profile. Verify each retained ancestor with the previous key before adding its new detached signature so that new-only clients can fetch the complete metadata history. Test upgrade, rollback and recovery before retiring an old key; the installed rc6 package contains the original pair.

A static HTTPS host can serve both editions. Choose a DNS name, configure its TLS certificate and give the publishing account write access to a staging directory. The web service only needs read access to the public release tree. Build and sign on the trusted builder. Keep APK signing keys and the OSTree Ed25519 secret key there. Distribute the public keys and verified fingerprints through a trusted bootstrap path.

| Example public path | Files to publish | Client |
| --- | --- | --- |
| `/apk/v<major.minor>/alcard/aarch64/` | A coherent set of signed APKs and its signed `APKINDEX.tar.gz` | Add the URL ending in `/apk/v<major.minor>/alcard` to the managed APK repositories. APK adds the architecture itself. |
| `/ostree/v5/` | The published OSTree archive repository with its objects, refs, signatures, config and summary | Enroll the HTTPS remote with its Ed25519 public key and rebase to the signed channel. |
| `/images/v5/` | Optional downloadable card images, JSON manifests and checksums | Fresh installation |

The live host uses the existing Caddy HTTPS proxy and a separate file server with a read-only mount. The SSH account `alcard-publish` uploads signed artifacts to `/srv/alcard/incoming` through restricted rsync. For promotion, the operator moves the complete upload into `/srv/alcard/public/releases/`, verifies its file list and checksums against the manifest from the builder, then atomically replaces the relative `/srv/alcard/public/current` symlink. Keep prior generations for rollback and retain objects needed by in-flight downloads in the new generation. The private signing keys stay on the builder.

For the first Atomic release use the archive printed by the Atomic builder. For subsequent releases keep the same publication repository, import the new build with `ostree pull-local` into a candidate ref, then run `apk-ostree compose publish` on the release ref. This keeps channel history for ordinary upgrades. See [channel publication and enrollment](boot-updates.md). Stage complete releases, verify an APK fetch and an OSTree pull with only the published public keys, then switch the served directory atomically. Retain old APKs and OSTree objects for clients already downloading them. Back up the archive, the retained package inputs and the signing keys (separately). Size storage for retained snapshots and optional images. The current images use Alpine mirrors and the signed on-card factory remote until a public Alcard channel is enrolled.

For each of the three profiles, publish to `releases/v5/alpine-3.25/<profile>` in the private staging copy with `apk-ostree compose publish REPOSITORY BRANCH INPUT-REF ED25519-KEY-FILE`. The publisher signs the same tree for the eligible refs under `releases/v5/channels/<channel>/<profile>`. Each channel retains its own signed, fast-forward history. An RC advances `dev`. A stable release advances its numbered series and, if newer, `stable`. A maintenance release on 3.25 can still reach pinned clients after stable moves to 3.26. Keep the bridge refs when switching the public snapshot. Test the signed pulls of all profiles first.

Complete Hello offline on the standard v5 Atomic factory image. To opt into the experimental channel, run the enrollment tool shipped in `apk-ostree` r12. On an earlier image containing `alcard-keys`, use `doas sh packaging/apk/apk-ostree/alcard-enroll-rc` from this checkout. It retains the Alpine mirrors and factory remote, registers the public APK repository once and configures Ed25519 verification using the key shipped with the image. Running it again checks the existing configuration. A conflicting remote requires inspection. Enrollment leaves the current deployment selected. For the first public deployment run the rebase as the Hello administrator. Choose `alcard-shell` for Graphics, `alcard-console` for Foot or `alcard-base` for Console. Check the next boot entry before restarting.

```sh
doas alcard-enroll-rc
apk-ostree rebase alcard-rc:releases/v5/alcard-shell
apk-ostree status
```

## Validation boundaries

- `verify-bsp*` checks the signed hardware packages, ABI, firmware and combined Device Tree/Kconfig inputs.
- `install-verify*` uses an isolated dependency root with `--usermode --no-scripts`; it is not a bootable image.
- `shell-install-verify` checks signed user/session packages installed into a disposable Alpine rootfs.
- Image builders run real package scripts/triggers and `mkinitfs`; offline image verification inspects the finished filesystems.
- VM acceptance exercises userland on `linux-virt`; physical Cardputer behaviour and Raspberry Pi boot selection remain separate.

Use [building](building.md) for the complete sequence, [testing](testing.md) for test scope and [current status](status.md) for readiness boundaries.
