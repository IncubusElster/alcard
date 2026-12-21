#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs inside the disposable deployment transaction VM.
set -eu
trap 'sync; poweroff -f' EXIT
repo=/var/test-channel
step=$(cat /var/test-step 2>/dev/null || echo 0)
status() { apk-ostree status --json; }
default_commit() {
    bootpath=$(sed -n 's/^bootargs=.* ostree=\([^ ]*\).*/\1/p' /sysroot/boot/loader/uEnv.txt)
    test -n "$bootpath"
    basename "$(readlink -f "/sysroot$bootpath")" | cut -d. -f1
}
layered() {
    jq -en '1 == 1'
    pv --version
    apk info --exists jq oniguruma pv
}
test -s "/lib/modules/$(uname -r)/modules.dep"
echo "ALCARD_KERNEL $(uname -r)"
before=$(status)
echo "ALCARD_BEFORE $before"
case "$step" in
0)
    apk-ostree compose publish "$repo" releases/v5 alcard/v5/1 /var/test-secret
    ostree remote add --no-gpg-verify --sign-verify=ed25519=file:/etc/apk-ostree/keys/trial.pub trial file:///var/test-channel
    apk-ostree rebase trial:releases/v5 --lock-finalization
    apk-ostree finalize-deployment --shutdown
    status | grep -q '"locked":true'
    apk-ostree cancel
    test "$(status)" = "$before"
    apk-ostree rebase trial:releases/v5 --stage
    apk-ostree finalize-deployment --shutdown
    ;;
1)
    if command -v jq || command -v pv; then exit 1; fi
    if test -f /var/test-extra; then echo /var/test-tag > /etc/apk/repositories; fi
    apk-ostree install jq /var/test-apks/"$(apk --print-arch)"/pv-*.apk
    apk-ostree db diff | grep '^jq - -> '
    apk-ostree db list default | grep '^oniguruma '
    apk-ostree db version default --json
    if command -v jq; then exit 1; fi
    ;;
14)
    # The signed base stays fixed while the repository moves to a newer jq.
    old=$(default_commit)
    old_version=$(apk-ostree db list default | awk '$1=="jq"{print $2}')
    ip link set lo up
    mirror=/var/test-mirror
    arch=$(apk --print-arch)
    mkdir -p "$mirror/$arch"
    for package in /var/test-tag/"$arch"/*.apk /var/test-apks/"$arch"/*.apk; do
        ln -sf "$package" "$mirror/$arch/"
    done
    cp "/var/test-tag/$arch/APKINDEX.tar.gz" "$mirror/$arch/"
    touch -t 202001010000 "$mirror/$arch/APKINDEX.tar.gz"
    /bin/busybox-extras httpd -f -p 127.0.0.1:18086 -h "$mirror" &
    http_pid=$!
    echo http://127.0.0.1:18086 > /etc/apk/repositories
    commits() { find /sysroot/ostree/repo/objects -name '*.commit' | sort | sha256sum; }
    # Count all guest block writes, including index refreshes and filesystem metadata.
    sectors_written() { sync; awk '{print $7}' /sys/class/block/vda/stat; }
    report_writes() {
        now=$(sectors_written)
        echo "ALCARD_WRITES $1 $(((now-previous)*512)) bytes"
        previous=$now
    }
    before_commits=$(commits)
    before_menu=$(sha256sum /sysroot/boot/loader/uEnv.txt)
    apk-ostree upgrade --check && exit 1
    test "$?" -eq 77
    cp "/var/test-apks/$arch/APKINDEX.tar.gz" "$mirror/$arch/"
    previous=$(sectors_written)
    apk-ostree upgrade --check
    report_writes check
    status | jq -e '.available.packages | (.jq[0] != .jq[1]) and (.oniguruma[0] != .oniguruma[1])'
    apk-ostree upgrade --preview | grep "^jq $old_version .* -> "
    report_writes preview
    apk-ostree upgrade --download-only
    report_writes download
    test "$before_menu" = "$(sha256sum /sysroot/boot/loader/uEnv.txt)"
    test "$before_commits" = "$(commits)"
    kill "$http_pid"
    wait "$http_pid" || :
    apk-ostree upgrade --cache-only
    report_writes apply
    echo /var/test-apks > /etc/apk/repositories
    status | jq -e '.reboot_required and ([.deployments[] | select(.default or .booted) | .base_digest] | unique | length == 1)'
    test "$(default_commit)" != "$old"
    test "$(apk-ostree db list 1 | awk '$1=="jq"{print $2}')" = "$old_version"
    test "$(apk-ostree db list 0 | awk '$1=="jq"{print $2}')" != "$old_version"
    new=$(default_commit)
    apk-ostree rollback
    test "$(default_commit)" = "$old"
    apk-ostree rollback
    test "$(default_commit)" = "$new"
    ;;
2)
    apk-ostree status --booted | grep -Eq '^[[:space:]]+LayeredPackages: jq pv$'
    status | jq -e '.deployments[] | select(.booted) | .packages == ["jq","pv"] and ."requested-packages" == ["jq","pv"]'
    layered
    echo "$(default_commit)" > /var/test-layer
    apk-ostree compose publish "$repo" releases/v5 alcard/v5/0 /var/test-secret
    if [ -f /var/test-extra ]; then
        echo '{"policy":"check"}' >/etc/apk-ostree/automatic.json
        apk-ostree reload | jq -e '.policy == "check"'
        sh /etc/periodic/daily/apk-ostree
        status | jq -e '.available.version | endswith("-rc2")'
        echo '{"policy":"none"}' >/etc/apk-ostree/automatic.json
    fi
    apk-ostree upgrade --lock-finalization
    apk-ostree finalize-deployment
    if [ -f /var/test-extra ]; then
        apk-ostree db diff --json | jq -e 'keys == ["linux-virt"]'
    else
        apk-ostree db diff --json | grep -q '^{}$'
    fi
    ;;
3)
    layered
    apk-ostree rollback
    test "$(default_commit)" = "$(cat /var/test-layer)"
    ;;
4)
    layered
    apk-ostree reset
    apk-ostree db diff | grep '^jq .* -> -$'
    ;;
5)
    if command -v jq || command -v pv; then exit 1; fi
    apk-ostree cleanup
    ;;
6|7|8|9|10|11|12|13) test -f /var/test-extra ;;
*) exit 1 ;;
esac
if [ -f /var/test-extra ]; then . /var/test-extra; extra "$step"; fi
next=$((step+1))
if [ -f /var/test-extra ] && [ "$step" = 1 ]; then next=14; fi
if [ "$step" = 14 ]; then next=2; fi
echo "$next" > /var/test-step
echo "ALCARD_NEXT $(default_commit)"
sed 's/^/ALCARD_ENV /' /sysroot/boot/loader/uEnv.txt
echo ALCARD_TRANSACTION_OK
