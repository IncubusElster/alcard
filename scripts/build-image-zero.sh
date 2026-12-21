#!/usr/bin/env bash
# Offline Alpine image builder, called by build.sh (which is only a dispatcher).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
source "$ROOT/scripts/package-metadata.sh"
LOCAL="$ROOT/.alcard-local"
profile=${2:-}
[[ $profile == v5 || $profile == v5-lite ]] || exit 2
DEST="$LOCAL/ostree-$profile"
REPO="$LOCAL/packages/alcard"
die() { echo "ERROR: $*" >&2; exit 1; }
board=alcard-board-zero-$profile
platform=()
[[ $profile != v5 ]] || platform+=(alcard-bootctl)
case ${1:-} in check|compose|atomic) ;; *) die 'Expected check, compose or atomic' ;; esac
[[ ${ALCARD_DEV_ROOT:-0} == 0 && -z ${ALCARD_DEV_SSH_KEY:-} ]] ||
    die 'Atomic images require a locked root and Hello setup'

# Root is confined to the existing rootless Podman container. No host sudo.
if [[ "$(printenv ALCARD_IMAGE_CONTAINER_ROOT || :)" != 1 ]]; then
    command -v podman >/dev/null || die 'Podman required on host'
    box="$(printenv ALCARD_BUILD_BOX || echo alcard-arm64)"
    [[ -n "$box" ]] || die "Empty ALCARD_BUILD_BOX"
    exec podman exec --user 0 -e ALCARD_IMAGE_CONTAINER_ROOT=1 \
        -e "ALCARD_ALPINE_REPOSITORY_BASE=${ALCARD_ALPINE_REPOSITORY_BASE:-}" \
        -e "ALCARD_APORTS_REPO=${ALCARD_APORTS_REPO:-}" \
        -e "ALCARD_APK_OSTREE_SOURCE=${ALCARD_APK_OSTREE_SOURCE:-}" \
        -e "ALCARD_PREVIOUS_RELEASE=${ALCARD_PREVIOUS_RELEASE:-}" \
        -e ALCARD_COSIGN_POLICY_DIR -e "ALCARD_COSIGN_PUBLIC_KEY=${ALCARD_COSIGN_PUBLIC_KEY:-}" \
        -e "ALCARD_ATOMIC_SIGNING_KEY=${ALCARD_ATOMIC_SIGNING_KEY:-}" \
        -e "ALCARD_ACTIVE_RELEASE=${ALCARD_ACTIVE_RELEASE:-r1}" \
        -e "ALCARD_RESERVE_RELEASE=${ALCARD_RESERVE_RELEASE:-rc2}" \
        -e "ALCARD_ROOT_MIB=${ALCARD_ROOT_MIB:-3072}" \
        -e "ALCARD_BOOT_MIB=${ALCARD_BOOT_MIB:-128}" \
        "$box" /bin/bash "$ROOT/scripts/build-image-zero.sh" "$1" "$2"
fi
[[ "$(id -u)" == 0 && "$(apk --print-arch)" == aarch64 ]] ||
    die 'Requires root within Alpine aarch64 rootless Podman container'
export ALCARD_APORTS_REPO="${ALCARD_APORTS_REPO:-$LOCAL/packages/alcairn}"
[[ "$ALCARD_APORTS_REPO" == /* && -s "$ALCARD_APORTS_REPO/aarch64/APKINDEX.tar.gz" ]] ||
    die 'Provide the signed alcairn-aports repository in ALCARD_APORTS_REPO'
export ALCARD_ACTIVE_RELEASE=${ALCARD_ACTIVE_RELEASE:-r1} ALCARD_RESERVE_RELEASE=${ALCARD_RESERVE_RELEASE:-rc2}
format_tools=(ostree patch)
if [[ "$1" != compose ]]; then
    format_tools+=(openssl mkfs.vfat mkfs.ext4 mcopy mtype mdir e2fsck debugfs cpio flock)
fi
for revision in "$ALCARD_ACTIVE_RELEASE" "$ALCARD_RESERVE_RELEASE"; do
    [[ "$revision" =~ ^(rc|r)[1-9][0-9]*$ ]] || die "Invalid Alcard release revision: $revision"
done
[[ -n ${ALCARD_RELEASE_STAGE:-} || "$ALCARD_ACTIVE_RELEASE" != "$ALCARD_RESERVE_RELEASE" ]] || die 'Expected distinct releases'
export ALCARD_ROOT_MIB=${ALCARD_ROOT_MIB:-3072} ALCARD_BOOT_MIB=${ALCARD_BOOT_MIB:-128}
for cmd in apk "${format_tools[@]}" python3 sha256sum depmod mkinitfs du awk git; do
    command -v "$cmd" >/dev/null || die "Missing build dependency: $cmd"
done
ABI="$(alcard_package kernel-abi)"
KERNEL_VERSION="$(alcard_package kernel-version)"
if [[ "$1" != compose && ! -s "/usr/src/linux-headers-$ABI/.config" ]]; then
    die "Image verification requires linux-rpi-dev=$KERNEL_VERSION in the builder"
fi
alcard_package_array USER_PACKAGES group user
alcard_package_array ALL_APKS filename "${platform[@]}" alcard-keys alcard-kmods-rpi alcard-firmware-zero \
    alcard-boot-zero alcard-bsp-zero "$board" "${USER_PACKAGES[@]}"
alcard_package_array SESSION_PINS pin --group session-roots
BOARD_PIN="$(alcard_package pin "$board")"
alpine_series=$(alcard_package alcairn-base alpine_series)
alcard_package_array bootstrap alcairn-base bootstrap
alcard_package_array system_packages alcairn-base system
cardputer_packages=("linux-rpi=$KERNEL_VERSION" raspberrypi-bootloader "${platform[@]}" alcard-keys
                    "$BOARD_PIN" "${SESSION_PINS[@]}" greetd greetd-agreety)
alcard_package_array deployment alcairn-base deployment
alcard_package_array atomic_pins pin "${deployment[@]}"
for package in "${deployment[@]}"; do
    ALL_APKS+=("$(alcard_package filename "$package")")
done
alcard_verify_archives "$REPO" "$ALCARD_APORTS_REPO" "${ALL_APKS[@]}"
[[ -s "$REPO/aarch64/APKINDEX.tar.gz" || -s "$REPO/aarch64/Packages.adb" ]] ||
    die 'Missing signed local APK index'
echo "==> Image prerequisites verified: $2"
[[ "$1" != check ]] || exit 0

[[ ! -L "$DEST" ]] || die 'Refusing symlinked OSTree output directory'
mkdir -p "$DEST"
WORK=$(mktemp -d "$DEST/.compose.XXXXXXXX")
trap 'rm -rf -- "$WORK"' EXIT
SYSROOT="$WORK/rootfs"
# Alpine and Alcard APKs use both /lib and /usr/lib for modules and firmware.
# Establish a single tree before APK extracts either set.
mkdir -p "$SYSROOT/usr/lib"
ln -s usr/lib "$SYSROOT/lib"
# --keys-dir selects builder trust for these transactions. The target receives
# its own release anchors from alpine-keys and alcard-keys.
alpine_base=${ALCARD_ALPINE_REPOSITORY_BASE:-https://dl-cdn.alpinelinux.org/alpine/v$alpine_series}
cat > "$WORK/repositories" <<EOF
${alpine_base%/}/main
${alpine_base%/}/community
$REPO
$ALCARD_APORTS_REPO
EOF

# Full installation including scripts, unlike dependency-only install-verify.
# Complete baselayout and BusyBox first: desktop pre-install scripts need the
# installed account databases and applet links to create their service users.
apk --root "$SYSROOT" --arch aarch64 \
  --keys-dir /etc/apk/keys --repositories-file "$WORK/repositories" \
  add --initdb "${bootstrap[@]}" || die 'Base system APK install failed'
apk --root "$SYSROOT" --arch aarch64 \
  --keys-dir /etc/apk/keys --repositories-file "$WORK/repositories" \
  add "${system_packages[@]}" "${cardputer_packages[@]}" ||
  die 'Real sys-mode apk installation failed'
apk --root "$SYSROOT" --arch aarch64 --keys-dir /etc/apk/keys \
    --repositories-file "$WORK/repositories" add "${atomic_pins[@]}"
python3 "$ROOT/tools/ensure-greetd-user.py" "$SYSROOT" ||
  die 'Could not provision isolated greetd greeter account'
[[ -s "$SYSROOT/etc/passwd" ]] || die 'Target passwd missing'
[[ -d "$SYSROOT/usr/lib/modules/$ABI" ]] || die 'Kernel modules missing'
# Alpine 3.25 is /usr-merged: the APK files live under /usr/lib/modules.
# Explicit -m avoids dependence on the container kmod default (/lib/modules).
# A depmod exit status alone does NOT prove it found any modules.
depmod -b "$SYSROOT" -m /usr/lib/modules -a "$ABI" ||
  die 'depmod failed for target /usr/lib/modules'
MODDIR="$SYSROOT/usr/lib/modules/$ABI"
for index in modules.dep modules.dep.bin modules.alias.bin; do
  [[ -s "$MODDIR/$index" ]] ||
    die "Missing $MODDIR/$index after depmod; check Alpine /usr merge and kmod -m"
done
for module in m5ioe1 gpio-forwarder tca8418_keypad_m5stack \
              pwm_bl_m5stack es8389_m5stack cardputerzero-audio \
              simple-amplifier bq27xxx_battery bq27xxx_battery_i2c \
              bmi270_core bmi270_i2c bmc150_magn_bmi270 powerfail_suo; do
  [[ -s "$MODDIR/extra/alcard/$module.ko" ]] ||
    die "Target vendor kernel module absent: $module"
  grep -Eq "(^|/)extra/alcard/${module}[.]ko:" "$MODDIR/modules.dep" ||
    die "modules.dep lacks entry for $module"
done
echo "==> Verified depmod: 13 vendor modules and dependency indexes at /usr/lib/modules/$ABI"
cat > "$SYSROOT/etc/apk/repositories" <<EOF
https://dl-cdn.alpinelinux.org/alpine/v$alpine_series/main
https://dl-cdn.alpinelinux.org/alpine/v$alpine_series/community
# Enroll the experimental Alcard repository separately.
EOF
# Keep all roots recorded by APK, including keys and Atomic packages. Only
# the board profile is unpinned after installing its verified release revision.
world="$SYSROOT/etc/apk/world"
grep -Fxq "$BOARD_PIN" "$world" || die "Missing build-time board pin: $BOARD_PIN"
sed -i "s/^$board=.*/$board/" "$world"
grep -Fxq alcard-keys "$world" || die 'Missing alcard-keys in the installed APK world'
printf 'alcard\n' > "$SYSROOT/etc/hostname"
printf '# OSTree deployment mounts are prepared by the initramfs.\n' > "$SYSROOT/etc/fstab"
cat > "$SYSROOT/etc/modules" <<'EOF'
spi_bcm2835
m5ioe1
pwm_bl_m5stack
panel_mipi_dbi
tca8418_keypad_m5stack
EOF
# Exactly one owner of tty1: firstboot dispatcher, then greetd/agreety.
# Do not enable the greetd OpenRC service on the same VT.
python3 - "$SYSROOT/etc/inittab" <<'PY'
from pathlib import Path
import sys
path=Path(sys.argv[1])
rows=path.read_text().splitlines()
rows=[row for row in rows if not row.startswith("tty1::")]
rows.append("tty1::respawn:/usr/libexec/alcard/tty1-dispatch")
path.write_text("\n".join(rows)+"\n")
PY
[[ -x "$SYSROOT/usr/libexec/alcard/tty1-dispatch" ]] ||
  die 'Missing Hello tty1 dispatcher'
[[ -s "$SYSROOT/etc/greetd/alcard.toml" &&
   -x "$SYSROOT/usr/libexec/alcard/start-session" ]] ||
  die 'Missing Alcard greetd configuration/session launcher'
[[ -x "$SYSROOT/usr/sbin/greetd" || -x "$SYSROOT/usr/bin/greetd" ]] ||
  die 'Missing greetd executable'
[[ -x "$SYSROOT/usr/bin/agreety" || -x "$SYSROOT/usr/sbin/agreety" ]] ||
  die 'Missing agreety executable'
[[ -s "$SYSROOT/usr/share/kbd/consolefonts/AlcardPixel-Regular-core-8x8.psf" ]] ||
  die 'Missing PSF2 Alcard console font'

# The base owns Alpine runlevels. Cardputer adds its storage services and login policy.
python3 "$ROOT/tools/alcairn_base.py" configure "$SYSROOT" \
    --boot-service alcard-growroot --boot-service alcard-swap
python3 "$ROOT/tools/configure-session-services.py" "$SYSROOT"
[[ -x "$SYSROOT/usr/libexec/alcard/shell-session" &&
   -s "$SYSROOT/etc/alcard/foot.ini" ]] ||
    die "Missing Wayland session or Foot configuration"
python3 "$ROOT/tools/verify-session-install.py" --root "$SYSROOT" --mode graphics
python3 "$ROOT/tools/image_identity.py" credentials --root "$SYSROOT" --variant normal
[[ -x "$SYSROOT/sbin/poweroff" ]] || die 'Missing orderly shutdown /sbin/poweroff'

patch --fuzz=0 -o "$WORK/ostree-init" "$SYSROOT/usr/share/mkinitfs/initramfs-init" \
    < "$SYSROOT/usr/lib/apk-ostree/initramfs-init.patch"
features="$SYSROOT/etc/mkinitfs/features.d"
[[ -s "$features/ostree.files" ]] || die 'Target lacks the Alpine ostree-mkinitfs feature'
cp "$SYSROOT/etc/mkinitfs/mkinitfs.conf" "$WORK/mkinitfs.conf"
cat >> "$WORK/mkinitfs.conf" <<'EOF'
features="$features ostree"
cpio() {
    for opt do
        if [ "$opt" = -o ]; then set -- --reproducible "$@"; break; fi
    done
    command cpio "$@"
}
EOF
initfs_args=(-c "$WORK/mkinitfs.conf" -P "$features" -i "$WORK/ostree-init")
# Alpine mkinitfs normalizes CPIO mtimes when SOURCE_DATE_EPOCH is set.
LC_ALL=C SOURCE_DATE_EPOCH=0 mkinitfs "${initfs_args[@]}" -b "$SYSROOT" -o "$SYSROOT/boot/initramfs-rpi" "$ABI" || die 'Initramfs build failed'
BOOT="$SYSROOT/boot"
for f in vmlinuz-rpi initramfs-rpi bcm2710-rpi-cm0.dtb \
         bootcode.bin start.elf fixup.dat alcard.cfg overlays/alcard-zero-v5.dtbo; do
    [[ -s "$BOOT/$f" ]] || die "Boot file missing: $f; inspect Alpine package contents"
done

bash "$ROOT/scripts/compose-ostree-zero.sh" "$SYSROOT" "$WORK/result" "$ABI" "$1" "$profile"
if [[ "$1" == atomic ]]; then
    bash "$ROOT/scripts/build-image-atomic.sh" assemble "$WORK" "$profile"
    exit 0
fi
result="$DEST/compose-${WORK##*.}"
mv -T "$WORK/result" "$result"
echo "==> Verified OSTree compose: $result"
