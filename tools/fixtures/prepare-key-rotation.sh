#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Invoked in an empty scratch directory inside the disposable Alpine builder.
set -euo pipefail
tools=$(cd "$(dirname "$0")/.." && pwd)
repo=$(realpath -e "$1")
base=$2
alpine=$3
[[ $alpine =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
work=$(pwd -P)
keys=$(mktemp -d)
trap 'rm -rf "$keys"' EXIT
unset ALCARD_ATOMIC_SIGNING_KEY
mkdir public sysroot "$keys/source"
python3 "$tools/prepare-aports.py" --recipes-only "$keys/source" alcard-keys
python3 "$tools/package_metadata.py" pkgver alcard-keys > public/pkgver
mkdir -p "$keys/home" "$keys/trust"
export HOME="$keys/home" ABUILD_USERCONF=/dev/null
for signer in old new factory; do
    python3 "$tools/atomic-factory-key.py" "$keys/$signer.ed" "$keys/$signer.pub"
    if [[ $signer != factory ]]; then
        openssl genrsa -out "$keys/rotation-$signer.rsa" 2048
        openssl rsa -in "$keys/rotation-$signer.rsa" -pubout -out "$keys/trust/rotation-$signer.rsa.pub"
    fi
done
store=(ostree --repo="$work/public/repo")
"${store[@]}" init --mode=archive
mkdir tree
ostree --repo="$repo" export "$base" | tar -xpf - -C tree
tree="$work/tree"
root="$work/sysroot"
channel=releases/v5/alcard-shell
bridge=releases/v5/transition
url=http://127.0.0.1:8731
for phase in old overlap new; do
    case $phase in
        old) signers=(old); rel=100; signer=old ;;
        overlap) signers=(old new); rel=101; signer=old ;;
        new) signers=(new); rel=102; signer=new ;;
    esac
    pkg="$keys/$phase/aports/alcard/alcard-keys"
    mkdir -p "$pkg"
    cp "$keys/source/alcairn/alcard-keys/alcard-enroll-rc" "$pkg/"
    sources=(alcard-enroll-rc)
    for name in "${signers[@]}"; do
        sources+=("rotation-$name.rsa.pub")
        cp "$keys/trust/rotation-$name.rsa.pub" "$pkg/"
        cat "$keys/$name.pub" >> "$pkg/alcard-rc.pub"
    done
    cp "$pkg/alcard-rc.pub" "public/$phase.pub"
    sources+=(alcard-rc.pub)
    sed -e '/^sha512sums=/,$d' -e "s/^source=.*/source=\"${sources[*]}\"/" -e "s/^pkgrel=.*/pkgrel=$rel/" \
        "$keys/source/alcairn/alcard-keys/APKBUILD" > "$pkg/APKBUILD"
    export PACKAGER_PRIVKEY="$keys/rotation-$signer.rsa"
    export PACKAGER_PUBKEY="$keys/trust/rotation-$signer.rsa.pub"
    export REPODEST="$keys/$phase/out"
    # abuild uses the matching .pub alongside the private key for its signature name.
    cp "$PACKAGER_PUBKEY" "$PACKAGER_PRIVKEY.pub"
    (cd "$pkg"; abuild -F checksum; abuild -F -d -f validate unpack prepare rootpkg)
    batch="$work/public/$phase/aarch64"
    mkdir -p "$batch"
    cp "$REPODEST"/alcard/*/alcard-keys-*.apk "$batch/"
    (cd "$batch"; apk index --keys-dir "$keys/trust" --rewrite-arch aarch64 -o APKINDEX.tar.gz ./*.apk; abuild-sign -k "$PACKAGER_PRIVKEY" -p "$PACKAGER_PUBKEY" APKINDEX.tar.gz)
    mv "$tree/usr/etc" "$tree/etc"
    apk --root "$tree" --arch aarch64 --keys-dir "$keys/trust" --repositories-file /dev/null \
        --repository "${batch%/aarch64}" --no-network add --upgrade --no-scripts alcard-keys
    grep -Fxq alcard-keys "$tree/etc/apk/world"
    mv "$tree/etc" "$tree/usr/etc"
    for name in "${signers[@]}"; do
        cmp "$pkg/rotation-$name.rsa.pub" "$tree/usr/etc/apk/keys/rotation-$name.rsa.pub"
    done
    cmp "$pkg/alcard-rc.pub" "$tree/usr/etc/apk-ostree/keys/alcard-rc.keys"
    mkdir -p "$tree/usr/etc/ostree/remotes.d"
    cat > "$tree/usr/etc/ostree/remotes.d/alcard-rc.conf" <<EOF
[remote "alcard-rc"]
url=$url/repo
gpg-verify=false
sign-verify=ed25519
verification-ed25519-file=/etc/apk-ostree/keys/alcard-rc.pub
EOF
    commit() {
        local release="$alpine-rc$1" signing=$2
        shift 2
        sed -i -E "s/3\.[0-9]+\.[0-9]+-(rc|r)[0-9]+/$release/g" "$tree/usr/lib/os-release"
        "${store[@]}" commit --no-xattrs --branch="$channel" --sign-type=ed25519 --sign-from-file="$keys/$signing.ed" \
            --subject="Rotation fixture $release" --add-metadata-string="version=$release" "$@" --tree="dir=$tree"
    }
    case $phase in
        old) factory=$(commit 90 factory --parent=none)
             old=$(commit 91 old --parent=none)
             printf '%s\n' "$factory" > public/factory.sha
             printf '%s\n' "$old" > public/old.sha ;;
        overlap) overlap=$(commit 92 old --parent="$old" --bind-ref="$bridge")
                 "${store[@]}" sign --sign-type=ed25519 --keys-file="$keys/new.ed" "$overlap"
                 "${store[@]}" refs --create="$bridge" "$overlap"
                 printf '%s\n' "$overlap" > public/overlap.sha ;;
        new) commit 93 new --parent="$overlap" > public/new.sha ;;
    esac
done
"${store[@]}" sign --verify --sign-type=ed25519 --keys-file="$keys/old.pub" "$old"
"${store[@]}" sign --sign-type=ed25519 --keys-file="$keys/new.ed" "$old"
"${store[@]}" summary --update
ostree admin init-fs --modern "$root"
localrepo=(ostree --repo="$root/ostree/repo")
"${localrepo[@]}" config set sysroot.bootloader uboot
"${localrepo[@]}" config set sysroot.readonly true
mkdir -p "$root/boot/loader.0"
ln -s loader.0 "$root/boot/loader"
touch "$root/boot/loader/uEnv.txt"
"${localrepo[@]}" pull-local "$work/public/repo" "$factory" "$old"
"${localrepo[@]}" refs --create=alcard/v5/0 "$old"
"${localrepo[@]}" refs --create=alcard/v5/1 "$factory"
factoryrepo=(ostree --repo="$root/ostree/alcard-factory-repo")
"${factoryrepo[@]}" init --mode=archive
"${factoryrepo[@]}" pull-local "$work/public/repo" "$factory"
"${factoryrepo[@]}" refs --create="$channel" "$factory"
"${factoryrepo[@]}" summary --update
"${localrepo[@]}" remote add --no-gpg-verify --sign-verify=ed25519=file:/etc/apk-ostree/keys/factory.pub factory file:///sysroot/ostree/alcard-factory-repo
admin=(ostree admin --sysroot="$root")
"${admin[@]}" os-init alcard
for role in factory old; do
    remote=factory
    version=90
    if [[ $role == old ]]; then remote=alcard-rc; version=91; fi
    printf '[origin]\nrefspec=%s:%s\n' "$remote" "$channel" > "$keys/$role.origin"
    "${admin[@]}" deploy --os=alcard --retain --origin-file="$keys/$role.origin" --karg-none --karg=rootflags=rw \
        --karg="alcard.version=$alpine-rc$version" "${!role}"
done
"${admin[@]}" pin 1
ln -s "deploy/alcard/deploy/$factory.0" "$root/ostree/alcard-factory"
install -m644 "$keys/factory.pub" "$root/ostree/alcard-factory.pub"
upper="$root/ostree/deploy/alcard/var/lib/alcard-etc/upper"
mkdir -p "$upper"
chmod 700 "${upper%/upper}"
cp "$tree/usr/etc/inittab" "$upper/inittab"
printf '\n::wait:/bin/sh /etc/rotation-probe\n' >> "$upper/inittab"
cp "$tools/fixtures/image-key-rotation.sh" "$upper/rotation-probe"
mv public "$root/ostree/deploy/alcard/var/lib/rotation-public"
cp "$tree/boot/bcm2710-rpi-3-b.dtb" raspi3b.dtb
rm -rf "$tree"
