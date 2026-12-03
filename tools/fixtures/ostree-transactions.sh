#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Only used inside the disposable QEMU disk.
set -eu
trap 'sync; poweroff -f' EXIT
repo=/var/test-channel
step=$(cat /var/test-step 2>/dev/null || echo 0)
status() { apk-ostree status --json; }
ref() { ostree --repo="$repo" rev-parse "$1"; }
unchanged() { test "$(status)" = "$before"; }
before=$(status)
echo "ALCARD_BEFORE $before"
case "$step" in
0)
    if su -s /bin/sh nobody -c 'apk-ostree rollback'; then exit 1; fi
    apk-ostree compose publish "$repo" releases/v5 alcard/v5/1 /var/test-secret
    ostree remote add --no-gpg-verify --sign-verify=ed25519=file:/etc/apk-ostree/keys/trial.pub trial file:///var/test-channel
    if apk-ostree rebase trial:alcard/v5/0; then exit 1; fi
    unchanged
    apk-ostree rebase trial:releases/v5 --preview
    unchanged
    apk-ostree rebase trial:releases/v5 --download-only
    unchanged
    apk-ostree rebase trial:releases/v5 --cache-only
    expected=$(ref releases/v5)
    echo "$expected" > /var/test-reserve
    ;;
1)
    apk-ostree compose publish "$repo" releases/v5 alcard/v5/0 /var/test-secret
    apk-ostree upgrade
    expected=$(ref releases/v5)
    after=$(status)
    apk-ostree update --cache-only
    test "$(status)" = "$after"
    ;;
2)
    apk-ostree rollback
    expected=$(cat /var/test-reserve)
    ;;
3)
    apk-ostree cleanup
    unchanged
    expected=$(cat /var/test-reserve)
    ;;
*) exit 1 ;;
esac
echo "$((step+1))" > /var/test-step
echo "ALCARD_NEXT $expected"
sed 's/^/ALCARD_ENV /' /sysroot/boot/loader/uEnv.txt
echo ALCARD_TRANSACTION_OK
