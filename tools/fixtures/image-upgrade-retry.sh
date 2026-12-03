#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Installed by the QEMU image probe only on a disposable copy of a standard v5 SD.
set -eu
finish() {
    echo "ALCARD_PROBE_EXIT $1"
    sync
    poweroff -f
}
trap 'finish $?' EXIT
test -f /run/ostree-booted
test "$(cat /run/openrc/softlevel)" = default
mkdir -p /var/lib/alcard/upgrade-retry
cd /var/lib/alcard/upgrade-retry
step=$(cat step 2>/dev/null || echo 0)
channel=retry-probe:releases/v5/alcard-shell
probe=/etc/alcard-upgrade-check.py
case $step in
0|1|3)
    date -u -s "@$1" >/dev/null
    modprobe cdc_ether
    for _ in $(seq 1 60); do
        if ip -4 route show default | grep -qw usb0; then break; fi
        sleep 1
    done
    ip -4 route show default | grep -w usb0
    ;;
*) test -z "$(ip -4 route show default)" ;;
esac
admin() { su -s /bin/sh cardtest -c "$1"; }
case $step in
0)
    alcard-setupd --arm-firstboot
    password=$(od -An -N18 -tx1 /dev/urandom | tr -d ' \n')
    alcard-setupd --apply <<REQUEST
{"plan":{"schema_version":1,"language":"en","account":{"username":"cardtest","display_name":"VM","doas_enabled":true},"keyboard":{"layouts":["us"]},"session":"graphics","timezone":"UTC","ntp_enabled":false,"ssh_enabled":false},"credentials":{"user_password":"$password","user_confirm":"$password","root_password":"","root_confirm":""}}
REQUEST
    unset password
    admin 'echo persistent > ~/retry-probe'
    key=/etc/apk-ostree/keys/retry-probe.pub
    install -Dm644 /etc/alcard-probe-rc.pub "$key"
    ostree remote add --no-gpg-verify --sign-verify="ed25519=file:$key" retry-probe https://alcard.166-1-227-122.sslip.io/ostree/v5/
    su -s /bin/sh cardtest -c 'exec apk-ostree rebase "$1" "$2"' sh "$channel" "$2"
    ;;
1)
    apk-ostree status --json > before.json
    python3 "$probe" baseline "$2"
    sha256sum /sysroot/boot/loader/uEnv.txt > menu.sha256
    python3 "$probe" disconnect
    sha256sum -c menu.sha256
    python3 "$probe" unchanged
    ;;
2)
    sha256sum -c menu.sha256
    python3 "$probe" unchanged
    ;;
3)
    python3 "$probe" unchanged
    admin 'apk-ostree upgrade'
    ostree rev-parse "$channel" > ./head
    python3 "$probe" staged
    ;;
4)
    python3 "$probe" updated
    admin 'apk-ostree rollback'
    python3 "$probe" rollback-pending
    ;;
5)
    python3 "$probe" rolled-back
    echo ALCARD_UPGRADE_RETRY_OK
    ;;
*) exit 1 ;;
esac
admin 'test "$(cat ~/retry-probe)" = persistent'
echo "$((step + 1))" > step
