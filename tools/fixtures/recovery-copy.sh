#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Use only a disposable copy of an uncompressed, verified Atomic v5 image.
set -euo pipefail
tool=$(realpath "$(dirname "$0")"/../recovery-copy.py)
disk=$(realpath "${1:?expected v5.img}")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
openssl genpkey -algorithm ed25519 -out key
openssl pkey -in key -pubout -out pub
dd if="$disk" of=fat bs=1M skip=1 count=128 status=none
# Model an extra recovery payload without modifying kernel or selectors.
echo next >next
mcopy -i fat next ::generation
python3 "$tool" describe "$disk" fat >manifest
openssl pkeyutl -sign -rawin -inkey key -in manifest -out sig
apply_copy() { python3 "$tool" apply "$disk" fat pub manifest sig "$1"; }
apply_copy new.img
cmp -n 1048576 "$disk" new.img
cmp "$disk" new.img 135266304 135266304
test "$(mtype -i new.img@@1048576 ::generation)" = next
if apply_copy new.img; then exit 1; fi
cp sig bad
printf x >>sig
if apply_copy bad.img; then exit 1; fi
mv bad sig
printf y | dd of=fat bs=1 seek=6000 conv=notrunc status=none
if apply_copy bad.img; then exit 1; fi
test ! -e bad.img
echo 'Verified independent FAT copy, unchanged ROOT, rejected overwrite, signature and payload tampering'
