# Building Alcard

**Language:** English · [Русский](../ru/building.md)

> Scope: current source tree · Updated: 2026-12-04

This is the complete path from a checkout to signed packages and an offline Cardputer image. It uses the existing build scripts and a persistent **Alpine 3.25 aarch64** Distrobox. A successful build is not physical Cardputer acceptance; see [testing](testing.md).

## Rebuild in an existing container

With an already provisioned `alcard-arm64`, its existing signing key, and an updated checkout on `main`, run the following on the host. Update the matching kernel and headers together; no new container or branch is needed.

```sh
ALCARD_KERNEL_VERSION="$(python3 tools/package_metadata.py kernel-version)"
podman exec --user 0 alcard-arm64 apk update
podman exec --user 0 alcard-arm64 apk add --upgrade \
  "linux-rpi=$ALCARD_KERNEL_VERSION" "linux-rpi-dev=$ALCARD_KERNEL_VERSION"
ALCARD_DEV_ROOT=0 bash build.sh all-v5
```

Use `all-v5-lite` instead of `all-v5` for Lite. These commands build the hardware and all twelve user/session APKs sequentially, create the selected full image, and run offline verification of that image. They reuse source and Cargo caches but rebuild the current packages; they do not reuse the historical CI APK set as proof of a fresh build. A missing prerequisite is an error to resolve using the setup below.

The standard output is `.alcard-local/images/alcard-zero-v5-0.1.0.img`; Lite uses `alcard-zero-v5-lite-0.1.0.img`. Keep the adjacent manifest and checksum. [Installation](installation.md) contains the whole-card write commands. After writing and booting, ROOT grows to the card's available space automatically.

## Build environment

The host needs Git, Bash, Python 3, rootless Podman and Distrobox. The static audit runs Python directly on the host; use Python 3.11+ to cover the repository's Python tools as well. On an x86-64 host, ARM64 QEMU user-mode/binfmt must already work. No build script installs host packages, creates the Distrobox or writes a physical SD card.

Clone the repository using your normal GitHub access and work from its root:

```sh
git clone https://github.com/IncubusElster/alcard.git
cd alcard
bash build.sh help
```

`build.sh` is executable; explicit `bash` is also supported. Paths are resolved relative to the checkout, not to a maintainer's home directory. Build inputs, caches, signing-related local configuration and artifacts belong under ignored local paths, not in source commits.

On the host, verify ARM execution:

```sh
podman run --rm --platform linux/arm64 docker.io/library/alpine:3.25 uname -m
```

The result must be `aarch64`. An `exec format error` means host emulation is not ready. Resolve that using the host distribution's supported binfmt/QEMU setup before continuing.

Create the container once, if it does not already exist:

```sh
distrobox create --name alcard-arm64 \
  --image docker.io/library/alpine:3.25 \
  --additional-flags "--platform=linux/arm64"
distrobox enter alcard-arm64
apk --print-arch
exit
```

Keep a working `alcard-arm64`; ordinary builds reuse it. `ALCARD_BUILD_BOX` overrides its name. Distrobox must expose the checkout at the same absolute path used by the host commands because workers are invoked through that path.

## Install build dependencies once

Run the following **on the host**. Root is used only inside the existing rootless container:

```sh
ALCARD_KERNEL_VERSION="$(python3 tools/package_metadata.py kernel-version)"
podman exec --user 0 alcard-arm64 apk update
podman exec --user 0 alcard-arm64 apk add \
  alpine-sdk bash git python3 dtc kmod u-boot-tools \
  coreutils findutils grep sed tar gzip mawk \
  bc perl bison flex openssl-dev elfutils-dev \
  "linux-rpi=$ALCARD_KERNEL_VERSION" "linux-rpi-dev=$ALCARD_KERNEL_VERSION" \
  cargo rust rustfmt rust-clippy pkgconf \
  libxkbcommon-dev gst-plugins-base-dev gstreamer-dev wayland-dev glib-dev polkit-elogind-dev linux-pam-dev \
  python3-dev py3-setuptools py3-fonttools py3-pillow kbd \
  dosfstools e2fsprogs e2fsprogs-extra mtools mkinitfs cpio
```

Use the matching `v3.25/main` and `v3.25/community` repositories. Do not mix `edge` into this build environment. If the pinned kernel packages have disappeared from a mirror, restore the matching trusted package snapshot or prepare a coordinated BSP update; changing only the header version is not a repair.

For an archived Alpine mirror, set `ALCARD_ALPINE_REPOSITORY_BASE` to the directory containing signed `main/aarch64` and `community/aarch64` repositories inside the build container. This overrides only the package source used for assembly.

| Group | Why it is needed |
| --- | --- |
| `alpine-sdk`, archive tools, Git | `abuild`, compiler toolchain, source/archive staging and signatures |
| Exact kernel/dev packages, Kbuild tools, `dtc`, `kmod` | External modules, ABI/symbol checks and DTBO |
| Native Alpine Rust and development libraries | Console and independent graphical programs |
| Python 3.11+, fontTools, kbd | TOML firmware inputs, font generation and binary console maps |
| Filesystem tools, `mkinitfs`, `cpio` | Offline FAT/ext4 image construction and inspection |

The native source preflight requires Rust **1.96.1 or newer**; the manifest minimum is **1.96**. Builders deliberately use `/usr/bin/cargo`, `/usr/bin/rustc` and `/usr/bin/rustdoc`, with separate aarch64/musl caches. A host rustup shim in the shared Distrobox home is not a substitute. The device image does not need the compiler, kernel headers, fontTools or image-inspection tools merely because the builder uses them.

Runtime dependencies are resolved while constructing the disposable target rootfs. Installing labwc or NetworkManager on the build host does not establish that they are correctly declared in the target packages.

## Set up APK signing once

Generate a key as the normal build user inside Distrobox:

```sh
distrobox enter alcard-arm64
abuild-keygen -a -n
printf '%s\n' "$HOME"
ls -l ~/.abuild/*.rsa.pub
exit
```

`-a` records the private-key location in the user's abuild configuration. `-n` makes generation noninteractive. The `-i` option is unnecessary here: it attempts privileged installation of the public key and can fail in a rootless Distrobox setup.

Use the printed build-user home path, which may be under `/home` or `/var/home`. Open a root shell inside the same container:

```sh
podman exec -it --user 0 alcard-arm64 /bin/sh
```

In that container shell, set the actual path and install **only public keys**:

```sh
ALCARD_SIGNING_HOME=/actual/build-user/home
install -d -m 755 /etc/apk/keys
install -m 644 "$ALCARD_SIGNING_HOME"/.abuild/*.rsa.pub /etc/apk/keys/
exit
```

Replace `/actual/build-user/home` before running the command. Keep private `.rsa` keys outside Git and ordinary artifacts. Keys generated for local testing are not automatically the future public release key. Package builders run as the ordinary user; they reject Cargo/abuild execution as root. `abuild -d` expects prepared dependencies rather than installing them during a build.

The image build verifies input APKs with the builder’s trusted keys. The target obtains Alpine and Alcard release trust from `alpine-keys` and `alcard-keys`. To use a personal APK repository on a development card, enroll its public key separately.

## Run the static preflight

From the repository root on the host:

```sh
bash build.sh audit
```

This checks source syntax, assets, package constraints and localization catalogs. It does not build Rust or prove that an Alpine mirror can resolve every package. The kernel-specific `doctor` below is not a universal check for all user/session and image prerequisites.

## Build the hardware packages

For a complete Cardputer image, build the common BSP and both profile packages. Only one profile is installed into each resulting image.

```sh
bash build.sh doctor
bash build.sh kmods
bash build.sh firmware-check
bash build.sh firmware
bash build.sh boot-check
bash build.sh boot
bash build.sh keys
bash build.sh bsp-check
bash build.sh bsp
bash build.sh board-v5-check
bash build.sh board-v5
bash build.sh bootctl
bash build.sh board-lite-check
bash build.sh board-v5-lite
bash build.sh verify-bsp
bash build.sh verify-bsp-lite
bash build.sh install-check
bash build.sh install-verify
bash build.sh install-verify-lite
```

The module builder selects providers from the exact kernel `.config` and `Module.symvers`. A BQ27xxx/provider conflict is an intentional stop; do not force a duplicate module into the package. See [hardware](hardware.md) for provider rules.

`verify-bsp*` checks signatures, module ABI, firmware hashes, merged DT and relevant Kconfig. `install-verify*` uses `.alcard-local/verify/install-rootfs/` with `apk --root --usermode --no-scripts`, then checks module indexes. It exercises package resolution without modifying the host's `/boot`; it does not perform full package scripts or create a bootable image.

For a QEMU-only userland exercise, the next section is sufficient; the Cardputer BSP is not the kernel used by the virtual machine.

The standard v5 profile build needs native aarch64 GCC, binutils and `mkimage` from `u-boot-tools`. The signed profile depends on `u-boot-raspberrypi` and supplies the boot script and pre-Linux menu. The image builder stages the primary ext4 and recovery FAT payloads. See [boot and recovery](boot-updates.md).

## Build all twelve user/session packages

Run these commands from the repository root on the host, as the normal user:

Set `ALCAIRN_SOURCE_DIR` to the parent of the source repositories visible inside the builder. [Package inputs](packaging.md)

```sh
bash build.sh keyboard-check
bash build.sh keyboard
bash build.sh fonts-check
bash build.sh fonts
bash build.sh fonts-gui-check
bash build.sh fonts-gui
bash build.sh desktop-check
bash build.sh desktop
bash build.sh hello-check
bash build.sh hello
bash build.sh meshterm-apk
bash build.sh shell-apk-check
bash build.sh shell-apks
bash build.sh shell-install-verify
```

The first five build commands produce the keyboard and Cardputer setup packages, console fonts, GUI fonts, minimal desktop and Hello. `meshterm-apk` builds the pinned MeshTerm client and its SPI extension. `shell-apks` adds Shell, Camera, polkit-agent, locker and the primary desktop session. These twelve packages are all required by the current full image builders; choosing Console is a firstboot action, not a separate image-build toggle.

Board packages are written to `.alcard-local/packages/alcard/aarch64/` and the common packages to `.alcard-local/packages/alcairn/aarch64/`. The metadata commands in [packaging](packaging.md) show expected revisions and filenames directly from APKBUILD. `shell-install-verify` verifies signatures and performs a real isolated installation into `.alcard-local/session-install/rootfs/`, checking package ownership, permissions, AArch64/musl ELF, libraries and authentication helpers. It uses container root, not host root.

Release builds use committed Cargo locks and `--release --locked`. The installed-package verifier checks runtime file lists and compares the installed programs with the release outputs. Native test compilation is a separate activity; use [testing](testing.md) rather than changing production build flags.

Use `bash build.sh camera-apk` to rebuild just the standalone camera package.

## Compose the first two OSTree releases

Use the existing Alpine aarch64 builder and the signed APKs for the standard v5 Graphics profile. After a menu change, rebuild its signed profile APK with `bash build.sh board-v5`. Prepare the signed [alcairn-aports repository](packaging.md) and the board APK repository. Install `ostree` and `patch` in the builder. Supply the absolute path visible inside the builder when running from the host.

```sh
export ALCARD_APORTS_REPO=/path/in/builder/packages/alcairn
bash build.sh ostree-compose-v5
```

The command prints the directory of the verified result under `.alcard-local/ostree-v5/`. Each run creates a separate local repository (`repo/`), installed package inventory (`packages.txt`) and role-to-commit mapping (`roles.tsv`). Input APK signatures are verified. The two role commits produced by `ostree-compose-v5` are unsigned. The separate `image-atomic-v5` path signs the factory profiles. The compose uses the normal locked-root configuration. It ends before disk-image packing.

Within each repository, `alcard/v5/0` designates the active release and `alcard/v5/1` the reserve. Each release has its own `VERSION_ID` in `/usr/lib/os-release` and an immutable commit checksum. The two prototype commits share the same kernel, initramfs, modules and APK database under `/usr/lib/apk/db`. The builder runs `ostree fsck`, checks the parent relationship and compares files read from both commits with the staging tree. The command also produces a deployed `sysroot/` for offline checks. Its U-Boot backend generates `boot/loader/uEnv.txt` from the same entries as `ostree admin status`. The verifier checks the kernel and initramfs selected for each role against the files in that deployment.

Release IDs use the installed tree's `/etc/alpine-release` and the Alcard revision. With Alpine 3.25.0 the default pair is `3.25.0-r1` and `3.25.0-rc2`. Set the two revisions explicitly for another pair. For example, to compose the first stable release with the last candidate as reserve:

```sh
ALCARD_ACTIVE_RELEASE=r1 ALCARD_RESERVE_RELEASE=rc2 bash build.sh ostree-compose-v5
```

To build a signed update for existing cards, set `ALCARD_PREVIOUS_RELEASE` to the absolute path of their trusted `publish-…` directory and `ALCARD_ATOMIC_SIGNING_KEY` to the private release key before running `bash build.sh image-atomic-v5`. The builder verifies the previous profile heads using that directory's public key, retains the actual Shell reserve and makes each new profile a child of its published predecessor. The archive for the new card can also serve as the update repository. Without a previous archive the builder creates a new factory history and gives the same staged package tree two version labels. Supply the previous archive to ship an actual earlier release as the reserve.

For the standard v5 3.25.0-r1 card, the Classic root partition is 2048 MiB. The Atomic build uses `ALCARD_ROOT_MIB=3072` and a previous factory archive containing the three verified 3.25.0-rc2 profile trees. Entry 0 starts the freshly composed r1 Shell profile. Entry 1 and direct FAT recovery initially use the rc2 Shell tree. The factory refs and signing key belong to the card build. A version label alone does not identify a public channel commit. Compare its checksum and origin in `apk-ostree status`.

For a small-card update server, generate the transfer delta with the Alpine publisher’s OSTree version. The rc2 client (OSTree 2025.7) reads ordinary deltas and verifies the Ed25519 signatures on commits. In the following commands, `OLD` and `NEW` are the previous and current head checksums of one profile. Repeat for each profile before publishing the summary.

```sh
ostree --repo="$REPO" static-delta generate --from="$OLD" --to="$NEW" --max-chunk-size=4 --disable-bsdiff
ostree --repo="$REPO" summary --update
```

This produces `3.25.0-r1` on that Alpine base. The release ID belongs to the commit even if its menu position changes. APK versions and revisions still come from their APKBUILDs.

In the printed output directory, inspect the release identities with the OSTree CLI:

```sh
cat roles.tsv
ostree --repo=repo diff alcard/v5/1 alcard/v5/0
ostree --repo=repo cat alcard/v5/0 /usr/lib/os-release
```

### Compose a customized signed release

Inside an isolated Alpine builder, point the treefile at the compose repository and a signed Alpine repositories file. For example, this aarch64 tree layers jq over the active base. The automatic prefix must match the base Alpine version.

```json
{
  "base": "alcard/v5/0",
  "branch": "builds/custom",
  "automatic-version-prefix": "3.25.0-rc",
  "arch": "aarch64",
  "repositories": "/etc/apk/repositories",
  "packages": ["jq"]
}
```

Save this as `release.json`. Choose a new workspace for each compose. The publish command signs the channel binding with the Ed25519 secret key supplied in `$SIGNING_KEY_FILE`. The last line exports the signed commit to a local OCI layout.

```sh
apk-ostree compose tree release.json "$COMPOSE/repo" "$WORK" --write-lockfile-to packages.lock.json
apk-ostree compose publish "$COMPOSE/repo" releases/custom builds/custom "$SIGNING_KEY_FILE"
apk-ostree compose build-chunked-oci "$COMPOSE/repo" releases/custom "oci:$OCI_LAYOUT:release"
```

## Build and verify Cardputer images

The shared builder retains the world written by APK, including the unversioned `alcard-keys` entry. Only the selected board package is unpinned after installation. Atomic compose verifies the installed key package after pruning each profile and checks the release keys in each signed profile. The deep image verifier checks the keys in Classic and in the active Atomic deployment.

Build the hardware packages, `alcard-keys` and the twelve user/session packages before building the Classic image:

```sh
bash build.sh image-check-v5
bash build.sh image-v5
bash build.sh image-verify-v5
bash build.sh image-check-lite
bash build.sh image-v5-lite
bash build.sh image-verify-lite
```

The outputs are:

| Profile | Image | Sidecars |
| --- | --- | --- |
| Standard v5 | `.alcard-local/images/alcard-zero-v5-0.1.0.img` | Matching `.json` manifest and `.img.sha256` |
| v5 Lite | `.alcard-local/images/alcard-zero-v5-lite-0.1.0.img` | Matching `.json` manifest and `.img.sha256` |

The worker creates a temporary staging directory under `.alcard-local/` for each build, installs Alpine with package scripts/triggers, runs `mkinitfs`, and builds one FAT partition plus one persistent ext4 ROOT. It uses regular files rather than loop devices or physical disks. A later build of the same profile replaces that profile's output. Default partition sizes and known release limitations are in [boot and updates](boot-updates.md).

Offline verification checks SHA-256, MBR/partitions, FAT content, ext4 with `e2fsck -fn`, UUID/PARTUUID, package database/world, profiles, module indexes, firmware, service configuration and gzip/cpio initramfs. It does not prove physical boot, LCD orientation, keyboard input or recovery.

## Alcard Atomic for standard v5

Prepare the signed repositories for the standard v5 profile as described in [packaging](packaging.md). Rebuild the board profile and boot control package after changes to their inputs.

```sh
export ALCARD_APORTS_REPO=/path/in/builder/packages/alcairn
bash build.sh board-v5
bash build.sh bootctl
bash build.sh image-atomic-v5
```

The separate Atomic worker writes a normal image named `alcard-atomic-zero-v5-<Alpine>-<revision>.img` under `.alcard-local/images/` with a SHA-256 file and JSON manifest. The manifest records both deployments. The builder checks the finished ext4, U-Boot entries and factory recovery before publishing the file locally. It also prints the matching archive repository under `.alcard-local/ostree-v5/publish-*/repo`. Keep it for release publication. The classic v5 command remains `bash build.sh image-v5`.

The factory repository contains `releases/v5/alcard-base`, `releases/v5/alcard-console` and `releases/v5/alcard-shell`. The builder signs all three and includes the archive, verified public key and cached refs on the card. By default it creates a disposable Ed25519 key for this build. For a release build set `ALCARD_ATOMIC_SIGNING_KEY` to the absolute path of a private OSTree Ed25519 key file accessible inside the builder (base64 of the 32-byte seed followed by its 32-byte public key). The private key stays outside the image and publication directory. For server publication retain a stable signing key across releases. See [package and Atomic hosting](packaging.md).

## QEMU alternative

The user/session packages can also produce a disposable Alpine aarch64 `virt` image:

```sh
bash build.sh qemu-hello-check
bash build.sh qemu-hello
```

The builder writes `.alcard-local/qemu-aarch64/`, uses `linux-virt` and generates the corresponding launch helper. This serial Hello path is distinct from the real-VT login VM acceptance. Consult [testing](testing.md) for the available runners and their assumptions. Do not substitute the QEMU image for a Cardputer SD image.

## Troubleshooting and release records

| Symptom | Check |
| --- | --- |
| `exec format error` before the container runs | Host ARM64 binfmt/QEMU and requested platform |
| Cargo path exists but cannot execute | Native Alpine `/usr/bin` toolchain; shared host rustup shims |
| Missing signed APK or index | Complete the preceding build group; check trusted public key and the actual recipe revision |
| kmods provider/undefined-symbol failure | Exact kernel/dev pair, `.config`, `Module.symvers`, selected vendor family and patch |
| Image lacks `debugfs` or `cpio` verification tools | Install `e2fsprogs-extra` and `cpio` in the builder container |
| Image rootfs exceeds its capacity allowance | Increase `ALCARD_ROOT_MIB` consciously; the worker limits staged usage to 75% of the requested partition |

Do not bypass a signature, ABI or package-conflict check to obtain an image. Keep the source commit, Cargo locks, toolchain versions, resolved APK inventory, image manifest and output hashes together for acceptance. The current `alpine:3.25` tag and branch repositories can change, and disk IDs/UUIDs are generated afresh; the builder does not promise bit-for-bit identical full images.

Normal images leave root locked for Hello. The explicit developer-root path is documented in [boot and updates](boot-updates.md); it uses a separate `-dev.img` filename and an explicit developer-mode manifest. Card writing is a separate host action described in [installation](installation.md).
