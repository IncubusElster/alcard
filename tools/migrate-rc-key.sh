#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Run once after booting the first packaged release on a manually enrolled card.
set -eu
if [ "$#" -eq 0 ]; then
    exec unshare --mount --propagation private -- sh "$0" --private
fi
[ "$#" -eq 1 ]
[ "$1" = --private ]
[ "$(id -u)" -eq 0 ]
[ "$(readlink /proc/self/ns/mnt)" != "$(readlink /proc/1/ns/mnt)" ]
umask 077
exec 9>>/run/apk-ostree.lock
flock -n 9 || { echo "apk-ostree transaction in progress" >&2; exit 1; }
dir=etc/apk-ostree/keys
entry=alcard-rc.pub
bundle=alcard-rc.keys
hash=597b7b0f4f7862a4393e54152f2e5b0229d6aff9601f97cf96bcadee109eae28
check_original() {
    printf '%s  %s\n' "$hash" "$1" | sha256sum -c - >/dev/null
}
apk info -e alcard-keys >/dev/null
[ "$(stat -f -c %T /etc)" = overlayfs ]
[ ! -e "/var/lib/alcard-etc/upper/apk-ostree/keys/$bundle" ]
[ ! -L "/var/lib/alcard-etc/upper/apk-ostree/keys/$bundle" ]
[ "$(readlink "/usr/$dir/$entry")" = "$bundle" ]
cmp "/$dir/$bundle" "/usr/$dir/$bundle"
# A fresh card or a previously migrated card already follows its selected base.
if [ -L "/$dir/$entry" ]; then
    [ "$(readlink "/$dir/$entry")" = "$bundle" ]
    exit 0
fi
check_original "/$dir/$entry"
check_original "/usr/$dir/$bundle"
work=$(mktemp -d /run/alcard-migrate-rc.XXXXXXXX)
trap 'umount "$work/root" 2>/dev/null || :; rmdir "$work/root" "$work"' EXIT
mkdir "$work/root"
mount --bind /sysroot "$work/root"
mount -o remount,bind,rw "$work/root"
# The shared link also has to resolve when booting an older reserve or factory.
# Add only missing local configuration there. Vendor trees and commits are immutable.
for deploy in "$work/root"/ostree/deploy/alcard/deploy/*.[0-9]*; do
    [ -d "$deploy" ] || continue
    [ "$(realpath -e "$deploy/$dir")" = "$deploy/$dir" ]
    path="$deploy/$dir/$bundle"
    if [ -e "$path" ] || [ -L "$path" ]; then
        [ -f "$path" ] && [ ! -L "$path" ] || exit 1
        check_original "$path"
    else
        [ ! -e "$deploy/usr/$dir/$bundle" ] && [ ! -L "$deploy/usr/$dir/$bundle" ] || exit 1
        tmp=$(mktemp "$deploy/$dir/.alcard-rc.XXXXXXXX")
        install -m644 "/usr/$dir/$bundle" "$tmp"
        ln "$tmp" "$path"
        rm "$tmp"
    fi
done
sync
# Rename through the mounted overlay. Editing its backing upper directly is unsafe.
tmpdir=$(mktemp -d "/$dir/.migrate.XXXXXXXX")
ln -s "$bundle" "$tmpdir/$entry"
mv -Tf "$tmpdir/$entry" "/$dir/$entry"
rmdir "$tmpdir"
cmp "/$dir/$entry" "/usr/$dir/$bundle"
sync
