# APK packages and ownership

**Language:** English · [Русский](../ru/packaging.md)

> Scope: current source tree · Updated: 2026-12-20

Alcard uses Alpine APK to build images and install software. The package catalog combines local Cardputer recipes with pinned recipes from `alcairn-aports`. Each image selects one board profile. Alpine supplies additional dependencies.

The `apk-ostree` recipe compiles the native libostree helper alongside the Rust client. The console workspace has no GLib dependency. The `apk-ostree-oci` package pulls in Cosign 3. The image builder provisions the registry trust key separately from the packaged OSTree keys. See [release preparation](building.md) for inputs and publication.

Use the pinned `alcairn-aports` recipes for both Atomic packages. The standalone checkout stages those recipes with `tools/prepare-recipes.sh`. The package checks exercise the Rust client, JSON status, unsupported flags, helper arguments and capabilities. Tests and fixture keys stay outside the installed payload.

## Shared Rust sources

Alcard builds from a snapshot of `alcairn-libs`. The [workspace manifest](../../rust/Cargo.toml) records the Git revision in `workspace.metadata.alcairn-libs.revision`. The [shared crate directory](../../rust/crates/) matches `rust/crates` at that revision. Console applications use input, localization, Settings and lock state. Graphical applications use the separate UI workspace. The [Hello crates](../../rust/hello/) belong to the setup frontend and backend.

When importing a library change, fetch the pinned revision from the library repository, then compare the source and artwork used by the build. To compare committed snapshots, run this from the Alcard repository root.

```sh
rev=$(python3 -c 'import tomllib; print(tomllib.load(open("rust/Cargo.toml","rb"))["workspace"]["metadata"]["alcairn-libs"]["revision"])')
git diff --exit-code "$rev" HEAD -- rust/crates fonts/alcard-pixel/source/AlcardPixel-Regular.hex assets/icons/outline assets/icons/solid assets/icons/status
```

The Alcard checkout includes a library snapshot for workspace builds and source tests. Package builds use the pinned repositories listed below. Camera pins its library revision as a Git submodule.

The standalone Settings repository builds `alcard-settings` and `alcard-setupd` against the pinned shared libraries.

The Shell recipe builds `alcard-shell` and `alcard-radio-helper` together, installs its radio policy and takes the icons from the pinned `alcairn-libs` tree.

The `alcard-hello` APK uses Alpine console maps and standard XKB layouts on systems without a board keyboard. The Cardputer image installs `alcard-setup-zero` and its keyboard package. It retains the board maps, XKB variants and CAP access for the provisioned account.

The Locker package installs `/usr/bin/alcard-lock` and the Alpine policy at `/etc/pam.d/alcard-lock`. The Ubuntu integration fixture uses `data/alcard-lock.ubuntu`.

The session supervisor starts `/usr/bin/alcard-polkit-agent` as the logged-in user. Alpine provides the authority in `polkit-elogind` and the authentication helper and PAM service in `polkit-common`.

The apk-ostree client and OCI helper have independently pinned recipes. The helper also verifies the upstream bootc archive. Both factory assembly and regeneration read `/usr/lib/apk-ostree/initramfs-init.patch` from the target. The shared `alcairn-atomic-init` APK owns the file. Older deployments keep their embedded policy for regeneration.

The `alcard-session` repository owns the labwc session, its supervisors, portal configuration and `alcard-filechooser`. The backend runs `alcard-files --portal-dialog-v1` for each request. The session recipe pins the matching Files package. Set `ALCARD_SESSION_SOURCE` in the builder to use a separate local checkout for that repository. Alcard keeps the matching snapshot for integration tests. Update the snapshot and `workspace.metadata.alcard-session.revision` together when changing the owner revision.

## Shared Atomic base

Alcairn owns the Alpine series, APK roots and common OpenRC runlevels in `profiles/atomic-base.json`. Alcard stores an offline copy with its source commit in the [base lock](../../packaging/alcairn-base.lock.json). The Cardputer builder adds the board and kernel pins, bootloader, release keys, keyboard and graphical session. It installs Alpine first so package scripts can create service accounts, then installs the system and board packages, then the pinned deployment tools. The Atomic image manifest records `alcairn_base_revision`. Each newly composed OSTree commit records the same value in `org.alcairn.base-revision`.

To update the base, set `ALCAIRN_SOURCE` to its Git checkout and `revision` to the reviewed full commit ID. Generate a temporary lock and install it only after successful export.

```sh
lock=$(mktemp)
python3 tools/alcairn_base.py lock "$ALCAIRN_SOURCE" "$revision" > "$lock" &&
    cp "$lock" packaging/alcairn-base.lock.json
rm -f "$lock"
```

## Independent APK repository

The [alcairn-aports revision](../../packaging/alcairn-aports.rev) pins the application, desktop session, key and deployment recipes. Set `ALCAIRN_SOURCE_DIR` inside the builder to the directory containing the project repositories (default: siblings of Alcard). Use the names `alcairn-aports`, `alcard-session`, `alcairn-libs`, `alcard-settings`, `alcard-files`, `alcard-store`, `alcard-camera`, `alcard-shell`, `alcard-lock`, `alcard-polkit-agent` and `apk-ostree`. A worker opens only the repositories needed for the selected package. It exports the pinned Git objects into a fresh directory, compares recipe metadata with the lock, verifies source SHA-512 and the library gitlink, then invokes abuild. For a separate recipe checkout set `ALCARD_APORTS_SOURCE`. To fetch missing commits from Git, set `ALCAIRN_GIT_BASE` to the parent URL serving `<name>.git`. Manual acceptance uses the GitHub repository owner by default or the repository variable of the same name. The pinned commits must be available there.

The Store presets are Alcairn and Flathub. The Alcairn endpoint is `/flatpak/alcairn.flatpakrepo` on the Alcard HTTPS host. Publish its signed Flatpak repository at `/flatpak/repo/` independently of the APK and OS channels. Use a dedicated GPG key. Keep the secret key outside the web tree. Verify the pinned public key and download the aarch64 ref in a fresh user installation before announcing availability. The OpenGalaxy ref `app/local.opengalaxy.OpenGalaxy/aarch64/stable` uses `org.freedesktop.Platform/aarch64/26.08` from Flathub. Use the Flathub descriptor as `RuntimeRepo` in the reference file. AppStream supplies app descriptions and icons. The APK recipe builds only the Store client.

The workers sign common APKs in `.alcard-local/packages/alcairn/aarch64` and board integration APKs in `.alcard-local/packages/alcard/aarch64`. Both indexes are used by the image builder, installed-session verifier and CI guests. Set `ALCARD_APORTS_REPO` to the absolute path inside the builder to use an alternate signed Alcairn repository (the parent of `aarch64`).

When advancing the pin, run `python3 tools/lock-aports.py /path/to/alcairn-aports > packaging/alcairn-aports.lock.json` in Alcard and review the package versions and dependencies. This command reads the pinned Git objects. Building the card from the signed repositories requires no source checkout of the applications.

## Current source versions

The [board APKBUILDs](../../packaging/apk/) and locked alcairn-aports recipes define versions and dependencies. All builders and verifiers share the [metadata reader](../../tools/package_metadata.py).

Read current values directly from the recipes:

```sh
python3 tools/package_metadata.py manifest
python3 tools/package_metadata.py filename --group user
python3 tools/package_metadata.py kernel-version
python3 tools/package_metadata.py kernel-abi
```

| Package | Responsibility |
| --- | --- |
| `alcard-keys` | APK and OSTree release verification keys |
| `apk-ostree` | Console client for OSTree deployments, included in the standard v5 atomic compose |
| `alcairn-atomic-init` | Shared initramfs patch for Atomic deployments |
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
| `alcard-hello` | Ratatui Settings/Hello, setup backend, firstboot/login entry points, shared radio service configuration |
| `alcard-files` | Two-panel Wayland file manager, graphical file chooser, desktop entry and Bluetooth Object Push via D-Bus activation of `bluez-obexd`. The unprivileged `opp-channel` helper uses `bluez-libs` to discover the RFCOMM channel. USB volumes via UDisks2 and MTP via GVfs, FUSE and libmtp udev rules |
| `alcard-store` | Wayland Store for per-user Flatpak installations, local packages and remote management via libflatpak |
| `alcard-settings-gui` | Wayland Settings window launched from Shell |
| `alcard-shell` | Shell and restricted radio helper |
| `alcard-polkit-agent` | Graphical authentication agent |
| `alcard-lock` | Independent session locker and its PAM profile |
| `alcard-camera` | Fullscreen camera, gallery, GStreamer capture and playback helpers |
| `alcard-meshterm` | MeshCore terminal application for the LoRa Cap |
| `alcard-desktop-shell` | Main graphical session, supervision and PipeWire integration |

Build the standard v5 board and common boot packages before running `bash build.sh bootctl`. The [bootctl recipe](../../packaging/apk/alcard-bootctl/APKBUILD) verifies the pinned source archive and the signatures, versions and architecture of the board, U-Boot, kernel and common boot APKs. The package contains the loader manifest plus a hashed inventory and immutable copies of the DT files selected by the standard board configuration. Its exact kernel and common boot dependencies keep these inputs aligned.

For an offline build, keep the pinned U-Boot APK under `.alcard-local/cache/bootctl/`, the kernel APK in the local Alpine mirror and the board and common boot APKs in the local board repository. Prefetch the locked Rust dependencies. Bump the bootctl APK revision when changing its pinned source or boot inputs.

`alcard-settings` is the executable shipped by `alcard-hello`.

## Hardware package boundary

The fixed kernel base is `linux-rpi=6.18.68-r0`, with ABI `6.18.68-0-rpi`. The external-module package is `alcard-kmods-rpi=6.18.68-r0`; its revision is maintained separately from the kernel package revision. Matching `linux-rpi-dev` is a build dependency and is not installed on the target merely to support modules.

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
| `alcard-shell` | `/usr/bin/alcard-shell`, `/usr/libexec/alcard/alcard-radio-helper`, radio polkit policy and Shell icons |
| `alcard-polkit-agent` | `/usr/bin/alcard-polkit-agent` |
| `alcard-lock` | `/usr/bin/alcard-lock`, `/etc/pam.d/alcard-lock` |
| `alcard-camera` | Camera executable, desktop entry, capture helper, timestamp filter, libcamera settings and the seat-access rule for the DMA heap |
| `alcard-meshterm` | `/usr/bin/meshterm`, `/usr/bin/alcard-meshterm`, `meshterm.desktop`, `/usr/lib/alcard/meshterm`, `/usr/share/alcard/meshterm` |
| `alcard-store` | Desktop entry and 16×16 and 24×24 PNGs under `/usr/share/icons/hicolor` |
| `alcard-desktop-shell` | Main Shell session/client, audio supervisor, primary labwc configuration, XDG FileChooser backend and D-Bus registration, session runtime dependencies |

`alcard-desktop-shell` owns the Shell session, common Foot configuration and battery notification helper. MeshTerm ships its own Foot configuration. Hello configures the installed system without changing its deployment.

Camera builds from the independently locked [Camera workspace](../../rust/apps/alcard-camera/Cargo.toml). Its ISP and GStreamer capture helper live with the application. Shell and Camera use the same themed artwork from Alcard UI.

Camera ships and updates through the separate `alcard-camera` package. The `alcard-desktop-shell` session depends on Shell, graphical Settings, Files, the polkit agent and the locker. It supplies PipeWire, WirePlumber and the PulseAudio and ALSA compatibility packages. Check the installed target packages for the runtime clients, including `wpctl`, `pw-dump`, `nmcli`, BlueZ and polkit.

## How builders produce signed APKs

The host [build entry point](../../build.sh) dispatches to dedicated scripts in a persistent Alpine aarch64 environment. Working files, caches, archives, indexes and APKs are under the ignored `.alcard-local/` directory. Builders use `abuild -d`: prepare dependencies and keys explicitly before building.

Application recipes compile release binaries on Alpine from their checked source archives with `cargo build --release --locked` and install selected runtime files.

The MeshTerm recipe pins its upstream Git archive and Python inputs by SHA-512. The builder verifies these checksums, compiles spidev for Alpine aarch64 and installs private Python modules alongside ordinary APK dependencies.

For recipes that stage local sources, empty `sha512sums` are filled by `abuild checksum` in the disposable recipe copy, then `abuild` creates signed packages and indexes. This does not disable signature verification. External M5Stack modules use commit `a3fd3e83c0247e16e194e7e40f7fc1f5be933dd4`; patches apply to extracted build sources, not to the cached upstream checkout. The firmware recipe retains `4f7aeee9fc103ebb03d22cac476bb191ecfb321e` for the unchanged, hash-checked BMI270 bytes; the local LCD table also retains its original provenance.

The [installed-package verifier](../../tools/verify-production-build.py) checks the exact runtime file list and compares installed executables with the release outputs. Test sources, benchmarks and examples stay outside the runtime APKs.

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

The image builder reads signed Alcard APKs from `.alcard-local/packages/{alcard,alcairn}/aarch64/`. Fresh images use Alpine `v3.25/main` and `v3.25/community`. Atomic includes three signed factory profiles for offline setup. Run `doas alcard-enroll-rc` once, then choose `stable`, `dev` or `3.25` in Settings → System → Update channel to follow a public profile.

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

Build the signed `noarch` package with `bash build.sh keys`. Each published rc6 Atomic profile lists `alcard-keys` in its APK world, so `apk-ostree upgrade` delivers it with the signed release. Fresh Atomic images retain the unversioned `alcard-keys` entry in `/etc/apk/world`. APK keeps the package when graphical components are removed and can upgrade its version. The package owns the Alcard APK key in `/etc/apk/keys/` and the OSTree key list in `/etc/apk-ostree/keys/alcard-rc.keys`. The channel reads the relative link `alcard-rc.pub` in that directory. Alpine supplies its own `alpine-keys` package. The pinned factory deployment uses the factory key from its image.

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

Publish the Shell profile to `releases/v5/alpine-3.25/alcard-shell` in the private staging copy with `apk-ostree compose publish REPOSITORY BRANCH INPUT-REF ED25519-KEY-FILE`. The publisher signs the same tree for the eligible refs under `releases/v5/channels/<channel>/alcard-shell`. Each channel retains its own signed, fast-forward history. An RC advances `dev`. A stable release advances its numbered series and, if newer, `stable`. A maintenance release on 3.25 can still reach pinned clients after stable moves to 3.26. Keep the bridge refs when switching the public snapshot. Test the signed Shell pull first.

Complete Hello offline on the standard v5 Atomic factory image. To opt into the experimental channel, run the enrollment tool from `alcard-keys` r2 (older releases shipped it with `apk-ostree`). On an earlier image containing `alcard-keys`, use `doas sh packaging/apk/alcard-keys/alcard-enroll-rc` from this checkout. It retains the Alpine mirrors and factory remote, registers the public APK repository once and configures Ed25519 verification using the key shipped with the image. Running it again checks the existing configuration. A conflicting remote requires inspection. Enrollment leaves the current deployment selected. For the first public deployment run the rebase as the Hello administrator. Use the signed `alcard-shell` branch. Check the next boot entry before restarting.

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

## Registry promotion and key rotation

Only the designated publisher should hold GHCR write credentials. All publishers must share the canonical Git origin and acquire `refs/heads/publisher-lock/PROFILE` through `scripts/publish-release-oci.sh`. The lease uses a conditional Git push. Do not write tags directly. Preserve the release directory and `promotion.json` until every channel digest has been read back. After a failure rerun the same profile and version. Each retry checks the parent, immutable tags and signatures. If the owner crashed, stop all writers, verify the owner ID and remote heads, then use `release_lease ROOT PROFILE OWNER` from `scripts/publisher-lease.sh` with that exact ID. The lease coordinates participating writers. GHCR offers no single transaction covering several channels.

For a key transition supply `ALCARD_COSIGN_PUBLIC_KEY` and a directory `ALCARD_COSIGN_POLICY_DIR` with public PEM files and `trust.json`. The signed OS installs these under `/usr/lib/apk-ostree`. Without a policy, older images use `cosign.pub`. A development compose without any key selects native signed OSTree. Release builds require the public key. Runtime verification failures stop the operation.

```json
{"schema":1,"epoch":2,"active":["cosign.pub","next.pub"],"history":[],"revoked":[]}
```

First distribute the overlap in an OS signed by the established keys. Use `ALCARD_COSIGN_BRIDGE_KEY` and `ALCARD_COSIGN_BRIDGE_PUBLIC` for the second signature. Verify both signatures and upgrade a legacy device before switching the primary signer. Then move the previous public key to `history`, increment the epoch and supply `ALCARD_COSIGN_HISTORY_KEY` to verify old immutable tags. To revoke a compromised key remove it from active and history and include the lowercase SHA-256 of the installed PEM file in `revoked`. Revalidate and re-sign trusted historical digests before revocation if they must remain accessible. Discard obsolete downloads after a policy change. An OS rollback restores that OS's trust policy. The epoch has no hardware rollback protection. Recover stranded devices using a separately verified current factory card or an explicitly selected trusted native Ed25519 release. Never accept a replacement key from the registry response.
