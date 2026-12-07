#!/usr/bin/env bash
# Offline Alpine image builder, called by build.sh (which is only a dispatcher).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd -P)"
source "$ROOT/scripts/package-metadata.sh"
LOCAL="$ROOT/.alcard-local"
DEST="$LOCAL/images"
REPO="$LOCAL/packages/alcard"
die() { echo "ERROR: $*" >&2; exit 1; }
case "${2:-}" in
  v5) board=alcard-board-zero-v5 ;;
  v5-lite) board=alcard-board-zero-v5-lite ;;
  *) die 'Usage: build-image-zero.sh check|build v5|v5-lite, or compose v5' ;;
esac
case "$1" in check|build|compose|atomic) ;; *) die 'Unknown operation' ;; esac
case ${ALCARD_DEV_ROOT:-0} in
  0) VARIANT=normal; IMAGE_SUFFIX= ;;
  1) VARIANT=developer; IMAGE_SUFFIX=-dev ;;
  *) die 'ALCARD_DEV_ROOT must be 0 or 1' ;;
esac
[[ -z ${ALCARD_DEV_SSH_KEY:-} || "$VARIANT" == developer ]] ||
    die 'ALCARD_DEV_SSH_KEY requires ALCARD_DEV_ROOT=1'

atomic_tree=false
case "$1" in compose|atomic) atomic_tree=true ;; esac
if [[ $atomic_tree == true && ("$2" != v5 || "$VARIANT" != normal) ]]; then
    die 'OSTree composition requires the normal standard v5 profile'
fi

# Root is confined to the existing rootless Podman container. No host sudo.
if [[ "$(printenv ALCARD_IMAGE_CONTAINER_ROOT || :)" != 1 ]]; then
    command -v podman >/dev/null || die 'Podman required on host'
    box="$(printenv ALCARD_BUILD_BOX || echo alcard-arm64)"
    [[ -n "$box" ]] || die "Empty ALCARD_BUILD_BOX"
    exec podman exec --user 0 -e ALCARD_IMAGE_CONTAINER_ROOT=1 \
        -e "ALCARD_DEV_ROOT=${ALCARD_DEV_ROOT:-0}" \
        -e "ALCARD_DEV_SSH_KEY=${ALCARD_DEV_SSH_KEY:-}" \
        -e "ALCARD_ALPINE_REPOSITORY_BASE=${ALCARD_ALPINE_REPOSITORY_BASE:-}" \
        -e "ALCARD_APORTS_REPO=${ALCARD_APORTS_REPO:-}" \
        -e "ALCARD_APK_OSTREE_SOURCE=${ALCARD_APK_OSTREE_SOURCE:-}" \
        -e "ALCARD_PREVIOUS_RELEASE=${ALCARD_PREVIOUS_RELEASE:-}" \
        -e "ALCARD_ATOMIC_SIGNING_KEY=${ALCARD_ATOMIC_SIGNING_KEY:-}" \
        -e "ALCARD_ACTIVE_RELEASE=${ALCARD_ACTIVE_RELEASE:-r1}" \
        -e "ALCARD_RESERVE_RELEASE=${ALCARD_RESERVE_RELEASE:-rc2}" \
        -e "ALCARD_ROOT_MIB=${ALCARD_ROOT_MIB:-2048}" \
        -e "ALCARD_BOOT_MIB=${ALCARD_BOOT_MIB:-128}" \
        "$box" /bin/bash "$ROOT/scripts/build-image-zero.sh" "$1" "$2"
fi
[[ "$(id -u)" == 0 && "$(apk --print-arch)" == aarch64 ]] ||
    die 'Requires root within Alpine aarch64 rootless Podman container'
unset ALCARD_PACKAGE_SET
if "$atomic_tree"; then
    export ALCARD_PACKAGE_SET=atomic
    export ALCARD_APORTS_REPO="${ALCARD_APORTS_REPO:-$LOCAL/packages/alcairn}"
    [[ "$ALCARD_APORTS_REPO" == /* && -s "$ALCARD_APORTS_REPO/aarch64/APKINDEX.tar.gz" ]] ||
        die 'Provide the signed alcairn-aports repository in ALCARD_APORTS_REPO'
    init_patch="${ALCARD_APK_OSTREE_SOURCE:-$ROOT}/rust/apps/apk-ostree/data/initramfs-init.patch"
    [[ -s "$init_patch" ]] || die "Missing OSTree mkinitfs patch: $init_patch"
    export ALCARD_ACTIVE_RELEASE=${ALCARD_ACTIVE_RELEASE:-r1} ALCARD_RESERVE_RELEASE=${ALCARD_RESERVE_RELEASE:-rc2}
    format_tools=(ostree patch)
    if [[ "$1" == atomic ]]; then
        format_tools+=(openssl mkfs.vfat mkfs.ext4 mcopy mtype mdir e2fsck debugfs cpio flock)
    fi
    for revision in "$ALCARD_ACTIVE_RELEASE" "$ALCARD_RESERVE_RELEASE"; do
        [[ "$revision" =~ ^(rc|r)[1-9][0-9]*$ ]] || die "Invalid Alcard release revision: $revision"
    done
    [[ "$ALCARD_ACTIVE_RELEASE" != "$ALCARD_RESERVE_RELEASE" ]] || die 'Expected distinct releases'
else
    format_tools=(mkfs.vfat mkfs.ext4 mcopy mtype flock)
fi
for cmd in apk "${format_tools[@]}" python3 sha256sum depmod mkinitfs du awk git; do
    command -v "$cmd" >/dev/null || die "Missing build dependency: $cmd"
done
ABI="$(alcard_package kernel-abi)"
KERNEL_VERSION="$(alcard_package kernel-version)"
alcard_package_array USER_PACKAGES group user
alcard_package_array ALL_APKS filename alcard-bootctl alcard-keys alcard-kmods-rpi alcard-firmware-zero \
    alcard-boot-zero alcard-bsp-zero "$board" "${USER_PACKAGES[@]}"
alcard_package_array SESSION_PINS pin --group session-roots
BOARD_PIN="$(alcard_package pin "$board")"
IMAGE_VERSION="$(alcard_package pkgver "$board")"
atomic_pins=()
if "$atomic_tree"; then
    alcard_package_array atomic_pins pin apk-ostree apk-ostree-oci
    for package in apk-ostree apk-ostree-oci; do
        ALL_APKS+=("$(alcard_package filename "$package")")
    done
fi
declare -A aports_files=()
if "$atomic_tree"; then
    alcard_package_array external aports-filenames
    for filename in "${external[@]}"; do aports_files["$filename"]=1; done
fi
for filename in "${ALL_APKS[@]}"; do
    owner=$REPO
    if [[ -n ${aports_files[$filename]:-} ]]; then
        owner=$ALCARD_APORTS_REPO
        [[ ! -e "$REPO/aarch64/$filename" ]] || die "Ambiguous APK in board repository: $filename"
    elif "$atomic_tree" && [[ -e "$ALCARD_APORTS_REPO/aarch64/$filename" ]]; then
        die "Ambiguous board APK in alcairn-aports: $filename"
    fi
    apk verify "$owner/aarch64/$filename" || die "Missing/invalid signed APK: $filename"
done
[[ -s "$REPO/aarch64/APKINDEX.tar.gz" || -s "$REPO/aarch64/Packages.adb" ]] ||
    die 'Missing signed local APK index'
echo "==> Image prerequisites verified: $2"
[[ "$1" != check ]] || exit 0

if "$atomic_tree"; then
    DEST="$LOCAL/ostree-v5"
    [[ ! -L "$DEST" ]] || die 'Refusing symlinked OSTree output directory'
    mkdir -p "$DEST"
    WORK=$(mktemp -d "$DEST/.compose.XXXXXXXX")
else
    [[ ! -L "$DEST" ]] || die 'Refusing symlinked work/output directories'
    mkdir -p "$DEST"
    WORK=$(mktemp -d "$LOCAL/.image-$2.XXXXXXXX")
fi
trap 'rm -rf -- "$WORK"' EXIT
mkdir -p "$WORK"/{rootfs,boot}
SYSROOT="$WORK/rootfs"
# Alpine and Alcard APKs use both /lib and /usr/lib for modules and firmware.
# Establish a single tree before APK extracts either set.
mkdir -p "$SYSROOT/usr/lib"
ln -s usr/lib "$SYSROOT/lib"
# --keys-dir selects builder trust for these transactions. The target receives
# its own release anchors from alpine-keys and alcard-keys.
alpine_base=${ALCARD_ALPINE_REPOSITORY_BASE:-https://dl-cdn.alpinelinux.org/alpine/v3.25}
cat > "$WORK/repositories" <<EOF
${alpine_base%/}/main
${alpine_base%/}/community
$REPO
EOF
if "$atomic_tree"; then printf '%s\n' "$ALCARD_APORTS_REPO" >> "$WORK/repositories"; fi

# Full installation including scripts, unlike dependency-only install-verify.
# Complete baselayout and BusyBox first: desktop pre-install scripts need the
# installed account databases and applet links to create their service users.
apk --root "$SYSROOT" --arch aarch64 \
  --keys-dir /etc/apk/keys --repositories-file "$WORK/repositories" \
  add --initdb alpine-base || die 'Base system APK install failed'
apk --root "$SYSROOT" --arch aarch64 \
  --keys-dir /etc/apk/keys --repositories-file "$WORK/repositories" \
  add "linux-rpi=$KERNEL_VERSION" raspberrypi-bootloader \
  alcard-bootctl alcard-keys "$BOARD_PIN" "${SESSION_PINS[@]}" \
  e2fsprogs kmod util-linux eudev eudev-openrc udev-init-scripts-openrc \
  greetd greetd-agreety ||
  die 'Real sys-mode apk installation failed'
if "$atomic_tree"; then
    apk --root "$SYSROOT" --arch aarch64 --keys-dir /etc/apk/keys \
        --repositories-file "$WORK/repositories" add "${atomic_pins[@]}"
fi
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
if [[ "$1" == build ]]; then
    ROOT_MIB="${ALCARD_ROOT_MIB:-2048}"
    [[ "$ROOT_MIB" =~ ^[0-9]+$ && "$ROOT_MIB" -ge 1024 ]] ||
        die "ALCARD_ROOT_MIB must be an integer >=1024 for full images"
fi
cat > "$SYSROOT/etc/apk/repositories" <<'EOF'
https://dl-cdn.alpinelinux.org/alpine/v3.25/main
https://dl-cdn.alpinelinux.org/alpine/v3.25/community
# Enroll the experimental Alcard repository separately.
EOF
# Keep all roots recorded by APK, including keys and Atomic packages. Only
# the board profile is unpinned after installing its verified release revision.
world="$SYSROOT/etc/apk/world"
grep -Fxq "$BOARD_PIN" "$world" || die "Missing build-time board pin: $BOARD_PIN"
sed -i "s/^$board=.*/$board/" "$world"
grep -Fxq alcard-keys "$world" || die 'Missing alcard-keys in the installed APK world'
printf 'alcard\n' > "$SYSROOT/etc/hostname"
cat > "$SYSROOT/etc/fstab" <<'EOF'
LABEL=ALCARDROOT / ext4 rw,noatime 0 1
EOF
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



# A fresh apk --root install provides init scripts but does not populate
# runlevels as Alpine setup scripts normally would. Configure the TARGET
# OpenRC runlevels, without starting any service or touching host OpenRC.
python3 - "$SYSROOT" <<'PY'
from pathlib import Path
import posixpath
import sys

root = Path(sys.argv[1])
# Only the board's essential boot services are mandatory; Alpine releases
# can relocate or omit other init scripts. Preserve whichever optional
# services are actually installed.
required = {
    "sysinit": ("devfs",),
    "boot": ("modules", "fsck", "root", "localmount", "alcard-growroot", "alcard-swap"),
    "shutdown": ("mount-ro", "killprocs"),
}
optional = {
    "sysinit": ("dmesg",),
    "boot": ("sysctl", "hostname", "bootmisc"),
}
services = {level: [(name, True) for name in names]
            for level, names in required.items()}
for level, names in optional.items():
    services.setdefault(level, []).extend((name, False) for name in names)
for level, names in services.items():
    level_dir = root / "etc/runlevels" / level
    level_dir.mkdir(parents=True, exist_ok=True)
    for name, mandatory in names:
        service = root / "etc/init.d" / name
        if not service.is_file():
            if mandatory:
                raise SystemExit(f"Required OpenRC init script missing: {service}")
            continue
        link = level_dir / name
        target = "../../init.d/" + name
        if link.is_symlink():
            actual = posixpath.normpath(
                posixpath.join("/etc/runlevels/" + level, link.readlink())
            )
            if actual != "/etc/init.d/" + name:
                raise SystemExit(f"Unexpected OpenRC service link: {link} -> {link.readlink()}")
        elif link.exists():
            raise SystemExit(f"Refusing to overwrite non-symlink OpenRC service: {link}")
        else:
            link.symlink_to(target)
        print(f"==> Enable OpenRC: {name} in {level}")
PY
# Device management belongs to the common image base and survives Console.
# Graphical logins use this same eudev/cgroups/elogind setup as the VM gate.
python3 "$ROOT/tools/configure-session-services.py" "$SYSROOT"
[[ -x "$SYSROOT/usr/libexec/alcard/wayland-session" &&
   -s "$SYSROOT/etc/alcard/foot.ini" ]] ||
    die "Missing Wayland session or Foot configuration"
python3 "$ROOT/tools/verify-session-install.py" --root "$SYSROOT" --mode graphics
# Ignore leftover local credentials unless this build explicitly enables them.
CREDENTIAL_ARGS=(--root "$SYSROOT" --variant "$VARIANT")
if [[ "$VARIANT" == developer ]]; then
    CREDENTIAL_ARGS+=(--password-file "$LOCAL/dev-root-password.hash")
    echo '==> Developer image: console root is unlocked; Hello will not run automatically'
fi
if [[ -n ${ALCARD_DEV_SSH_KEY:-} ]]; then
    CREDENTIAL_ARGS+=(--ssh-key-file "$ALCARD_DEV_SSH_KEY")
fi
python3 "$ROOT/tools/image_identity.py" credentials "${CREDENTIAL_ARGS[@]}"
[[ -x "$SYSROOT/sbin/poweroff" ]] || die 'Missing orderly shutdown /sbin/poweroff'


initfs_args=()
if "$atomic_tree"; then
    if [[ ! -e "$SYSROOT/etc/runlevels/default/crond" && ! -L "$SYSROOT/etc/runlevels/default/crond" ]]; then
        ln -s /etc/init.d/crond "$SYSROOT/etc/runlevels/default/crond"
    fi
    ln -s /etc/init.d/apk-ostreed "$SYSROOT/etc/runlevels/default/apk-ostreed"
    ln -s /etc/init.d/apk-ostree-finalize "$SYSROOT/etc/runlevels/boot/apk-ostree-finalize"
    # The initramfs mounts the physical root and prepare-root supplies the deployment mounts.
    printf '# OSTree deployment mounts are prepared by the initramfs.\n' > "$SYSROOT/etc/fstab"
    patch --fuzz=0 -o "$WORK/ostree-init" "$SYSROOT/usr/share/mkinitfs/initramfs-init" \
        < "$init_patch"
    features="$SYSROOT/etc/mkinitfs/features.d"
    [[ -s "$features/ostree.files" ]] || die 'Target lacks the Alpine ostree-mkinitfs feature'
    cp "$SYSROOT/etc/mkinitfs/mkinitfs.conf" "$WORK/mkinitfs.conf"
    echo 'features="$features ostree"' >> "$WORK/mkinitfs.conf"
    initfs_args=(-c "$WORK/mkinitfs.conf" -P "$features" -i "$WORK/ostree-init")
fi
mkinitfs "${initfs_args[@]}" -b "$SYSROOT" -o "$SYSROOT/boot/initramfs-rpi" "$ABI" || die 'Initramfs build failed'
BOOT="$SYSROOT/boot"
for f in vmlinuz-rpi initramfs-rpi bcm2710-rpi-cm0.dtb \
         bootcode.bin start.elf fixup.dat alcard.cfg overlays/alcard-zero-v5.dtbo; do
    [[ -s "$BOOT/$f" ]] || die "Boot file missing: $f; inspect Alpine package contents"
done

if "$atomic_tree"; then
    bash "$ROOT/scripts/compose-ostree-zero.sh" "$SYSROOT" "$WORK/result" "$ABI" "$1"
    if [[ "$1" == atomic ]]; then
        bash "$ROOT/scripts/build-image-atomic.sh" assemble "$WORK"
        exit 0
    fi
    result="$DEST/compose-${WORK##*.}"
    mv -T "$WORK/result" "$result"
    echo "==> Verified OSTree compose: $result"
    exit 0
fi

DISK_ID="$(python3 -c 'import secrets; print("%08x" % (secrets.randbelow(0xfffffffe)+1))')"
ROOT_UUID="$(python3 -c 'import uuid; print(uuid.uuid4())')"
python3 "$ROOT/tools/image-zero.py" stage-boot --source "$BOOT" --destination "$WORK/boot"
cat > "$WORK/boot/config.txt" <<'EOF'
[all]
arm_64bit=1
kernel=vmlinuz-rpi
initramfs initramfs-rpi followkernel
include alcard.cfg
EOF
if [[ "$2" == v5 ]]; then
    cp "$WORK/boot/config.txt" "$WORK/boot/config-direct.txt"
    cp "$WORK/boot/config-direct.txt" "$WORK/boot/tryboot.txt"
    sed -i -e 's/^kernel=vmlinuz-rpi$/kernel=alcard-uboot.bin/' \
        -e 's/^initramfs initramfs-rpi followkernel$/auto_initramfs=0/' "$WORK/boot/config.txt"
    install -m644 "$SYSROOT/usr/share/u-boot/rpi_arm64/u-boot.bin" "$WORK/boot/alcard-uboot.bin"
    install -m644 "$SYSROOT/usr/share/alcard/boot/boot.scr" "$WORK/boot/boot.scr"
    install -m644 "$SYSROOT/usr/share/alcard/boot/menu.img" "$WORK/boot/alcard-menu.img"
    install -d "$BOOT/alcard/$ABI"
    install -m644 "$BOOT/vmlinuz-rpi" "$BOOT/initramfs-rpi" "$BOOT/alcard/$ABI/"
fi
# With VC4 enabled the integrated SPI panel registers as fb0 on standard v5.
fbcon_arg=
if [[ "$2" == v5 ]]; then fbcon_arg=' fbcon=map:0'; fi
printf 'console=tty1 root=UUID=%s rootfstype=ext4 rootwait rw%s\n' \
        "$ROOT_UUID" "$fbcon_arg" > "$WORK/boot/cmdline.txt"
USED_KIB="$(du -sk "$SYSROOT" | awk '{print $1}')"
CAPACITY_KIB=$(( ROOT_MIB * 1024 * 75 / 100 ))
[[ "$USED_KIB" -le "$CAPACITY_KIB" ]] ||
    die "Rootfs too large: $USED_KIB KiB, 75% of root partition is $CAPACITY_KIB KiB; increase ALCARD_ROOT_MIB"
echo "==> Rootfs staging size $USED_KIB KiB, ext4 target $ROOT_MIB MiB"

IDENTITY_ARGS=(--root "$ROOT" --sysroot "$SYSROOT" --boot "$WORK/boot"
               --repo "$REPO/aarch64" --profile "$2" --variant "$VARIANT"
               --output "$WORK/identity.json")
[[ -z ${ALCARD_DEV_SSH_KEY:-} ]] || IDENTITY_ARGS+=(--dev-ssh)
python3 "$ROOT/tools/image_identity.py" manifest "${IDENTITY_ARGS[@]}"
name="alcard-zero-$2-$IMAGE_VERSION$IMAGE_SUFFIX"
python3 "$ROOT/tools/image-zero.py" pack --work "$WORK" \
  --output "$WORK/$name.img" --profile "$2" --disk-id "$DISK_ID" \
  --root-uuid "$ROOT_UUID" \
  --identity "$WORK/identity.json" \
  --boot-mib "$(printenv ALCARD_BOOT_MIB || echo 128)" \
  --root-mib "$ROOT_MIB"
(cd "$WORK"; sha256sum "$name.img" > "$name.img.sha256")
exec 9>"$DEST/.$name.lock"
flock -x 9
for suffix in json img.sha256 img; do
    target="$DEST/$name.$suffix"
    [[ ! -L "$target" && ( ! -e "$target" || -f "$target" ) ]] || die "Invalid output: $target"
done
for suffix in json img.sha256 img; do
    mv -T "$WORK/$name.$suffix" "$DEST/$name.$suffix"
done
echo "==> Image built: $DEST/$name.img"
echo '==> Verify this image on a fresh card before release'
