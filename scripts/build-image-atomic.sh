#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Assemble a normal v5 card from the two fresh deployments and their boot files.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd -P)
if [[ ${1:-build} == build ]]; then
    exec bash "$ROOT/scripts/build-image-zero.sh" atomic "${2:-v5}"
fi
[[ ${1:-} == assemble && ${ALCARD_IMAGE_CONTAINER_ROOT:-} == 1 && $(id -u) == 0 ]]
profile=${3:-v5}
[[ $profile == v5 || $profile == v5-lite ]] || exit 2
work=$(realpath -e "${2:?expected isolated compose workspace}")
[[ "$work" == "$ROOT"/.alcard-local/ostree-"$profile"/.compose.* ]]
result="$work/result"
stage="$work/card"
mkdir "$stage"
mv "$result/sysroot" "$stage/rootfs"
root="$stage/rootfs"
bash "$ROOT/scripts/factory-repo.sh" "$result/repo" "$root/ostree/alcard-factory-repo" "$profile" "$result/factory.pub"
install -m644 "$result/factory.pub" "$root/ostree/alcard-factory.pub"
factory=$(awk '$1 == 1 { print $3 }' "$result/roles.tsv")
release=$(awk '$1 == 0 { print $2 }' "$result/roles.tsv")
[[ "$factory" =~ ^[0-9a-f]{64}$ && "$release" =~ ^[0-9]+\.[0-9]+\.[0-9]+-(rc|r)[1-9][0-9]*$ ]]
deploy="$root/ostree/deploy/alcard/deploy/$factory.0"
[[ -d "$deploy" ]]
# Keep the factory checkout alive even when both ordinary menu entries change.
ostree admin --sysroot="$root" pin 1
ln -s "deploy/alcard/deploy/$factory.0" "$root/ostree/alcard-factory"
boot="$stage/boot"
python3 "$ROOT/tools/image-zero.py" stage-boot --source "$deploy/boot" --destination "$boot"
install -m644 "$deploy/usr/share/u-boot/rpi_arm64/u-boot.bin" "$boot/alcard-uboot.bin"
install -m644 "$deploy/usr/share/alcard/boot/boot.scr" "$boot/boot.scr"
install -m644 "$deploy/usr/share/alcard/boot/menu.img" "$boot/alcard-menu.img"
cat > "$boot/config.txt" <<'EOF'
[all]
arm_64bit=1
kernel=alcard-uboot.bin
auto_initramfs=0
include alcard.cfg
EOF
cat > "$boot/config-direct.txt" <<'EOF'
[all]
arm_64bit=1
kernel=vmlinuz-rpi
initramfs initramfs-rpi followkernel
cmdline=cmdline-recovery.txt
include alcard.cfg
EOF
cp "$boot/config-direct.txt" "$boot/tryboot.txt"
uuid=$(cat /proc/sys/kernel/random/uuid)
args="console=tty1 root=UUID=$uuid rootfstype=ext4 rootwait rw fbcon=map:0"
echo "$args" > "$boot/cmdline.txt"
echo "$args rootflags=rw ostree=/ostree/alcard-factory alcard.boot=fat" > "$boot/cmdline-recovery.txt"
disk_id=$(python3 -c 'import secrets; print("%08x" % (secrets.randbelow(0xfffffffe)+1))')
name="alcard-atomic-zero-$profile-$release"
identity="$root/boot/alcard-image.json"
active=$(awk '$1 == 0 { print $3 }' "$result/roles.tsv")
python3 "$ROOT/tools/image_identity.py" manifest --root "$ROOT" --sysroot "$root/ostree/deploy/alcard/deploy/$active.0" \
    --boot "$boot" --profile "$profile" --variant normal --roles "$result/roles.tsv" \
    --repo "$ROOT/.alcard-local/packages/alcard/aarch64" --aports-repo "$ALCARD_APORTS_REPO/aarch64" --output "$identity"
python3 "$ROOT/tools/image-zero.py" pack --work "$stage" --profile "$profile" \
    --disk-id "$disk_id" --root-uuid "$uuid" --identity "$identity" \
    --boot-mib "$ALCARD_BOOT_MIB" --root-mib "$ALCARD_ROOT_MIB" --output "$work/$name.img"
python3 "$ROOT/tools/verify-image-deep-zero.py" --image "$work/$name.img" --profile "$profile" --atomic
(cd "$work" && sha256sum "$name.img" > "$name.img.sha256")
# A release transaction owns its staging directory until verification completes.
if [[ -n ${ALCARD_RELEASE_STAGE:-} ]]; then
    [[ $(realpath -e "$ALCARD_RELEASE_STAGE") == "$ROOT/.alcard-local/releases/$profile/".prepare.* ]]
    dest="$ALCARD_RELEASE_STAGE/assets"
    publish="$ALCARD_RELEASE_STAGE/factory"
else
    dest="$ROOT/.alcard-local/images"
    publish="$ROOT/.alcard-local/ostree-$profile/publish-${work##*.}"
fi
[[ ! -L "$dest" ]]
mkdir -p "$dest"
exec 9>"$dest/.$name.lock"
flock -x 9
for suffix in json img.sha256 img; do
    target="$dest/$name.$suffix"
    [[ ! -L "$target" && ( ! -e "$target" || -f "$target" ) ]] || { echo "ERROR: invalid output: $target" >&2; exit 1; }
done
mv -T "$result" "$publish"
for suffix in json img.sha256 img; do
    mv -T "$work/$name.$suffix" "$dest/$name.$suffix"
done
(cd "$dest" && sha256sum -c "$name.img.sha256")
echo "==> Matching archive repository and roles: $publish"
echo "==> Verified Alcard Atomic image: $dest/$name.img"
