#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Disposable standard v5 QEMU guest, invoked after OpenRC default.
set -eu
finish() {
    echo "ALCARD_PROBE_EXIT $1"
    sync
    poweroff -f
}
trap 'finish $?' EXIT
test -f /run/ostree-booted
test "$(cat /run/openrc/softlevel)" = default
work=/var/lib/alcard/rc-channel-probe
mkdir -p "$work"
cd "$work"
step=$(cat step 2>/dev/null || echo 0)
base=https://alcard.166-1-227-122.sslip.io
series=$(cut -d. -f1,2 /etc/alpine-release)
url=$base/apk/v$series/alcard
channel=releases/v5
if [ "$series" = 3.25 ]; then channel=releases/v5/channels/stable; fi
repo_url=$base/ostree/v5/
key=/etc/apk-ostree/keys/alcard-rc.pub
enrollment_config() {
    test "$(grep -Fxc "$url" /etc/apk/repositories)" = 1
    test "$(ostree remote list | grep -Fxc alcard-rc)" = 1
    test "$(ostree remote show-url alcard-rc)" = "$repo_url"
    test "$(ostree remote show-url factory)" = file:///sysroot/ostree/alcard-factory-repo
}
case $step in
0)
    if [ -f /usr/lib/apk-ostree/target.json ]; then
        test "$(ostree remote show-url alcard-rc)" = "$repo_url"
        test "$(apk-ostree target name)" = alcairn-alcard-v5
        ostree remote show-url factory | grep -Fxq file:///sysroot/ostree/alcard-factory-repo
    else
        test "$(ostree remote list)" = factory
    fi
    if grep -Fq "$url" /etc/apk/repositories; then exit 1; fi
    alcard-setupd --arm-firstboot
    password=$(od -An -N18 -tx1 /dev/urandom | tr -d ' \n')
    alcard-setupd --apply <<REQUEST
{"plan":{"schema_version":1,"language":"en","account":{"username":"cardtest","display_name":"VM","doas_enabled":true},"keyboard":{"layouts":["us"]},"session":"graphics","timezone":"UTC","ntp_enabled":false,"ssh_enabled":false},"credentials":{"user_password":"$password","user_confirm":"$password","root_password":"","root_confirm":""}}
REQUEST
    unset password
    test "$(cat /var/lib/alcard/hello.complete)" = cardtest
    apk-ostree status --json > initial.json
    ;;
1)
    helper=/usr/sbin/alcard-enroll-rc
    if [ ! -f "$helper" ]; then
        if apk info --exists 'apk-ostree>=0.1.0-r12' >/dev/null; then exit 1; fi
        helper=/etc/alcard-enroll-rc
    fi
    date -u -s "@$1" >/dev/null
    modprobe cdc_ether
    for _ in $(seq 1 60); do
        if ip -4 route show default | grep -q .; then break; fi
        sleep 1
    done
    ip -4 route show default | grep .
    sh "$helper"
    sha256sum /etc/apk/repositories /etc/ostree/remotes.d/alcard-rc.conf > config.sha256
    sh "$helper"
    sha256sum -c config.sha256
    enrollment_config
    conf=/etc/ostree/remotes.d/alcard-rc.conf
    cp "$conf" trusted.conf
    sed -i 's,^url=.*,url=https://example.invalid/,' "$conf"
    if sh "$helper"; then exit 1; fi
    grep -Fxq 'url=https://example.invalid/' "$conf"
    cp trusted.conf "$conf"
    sha256sum -c config.sha256

    printf '%s\n' "$url" > channel.repositories
    apk --no-cache --repositories-file "$PWD/channel.repositories" fetch alcard-keys
    apk verify ./alcard-keys-*.apk
    ostree --repo=verify init --mode=bare-user
    ostree --repo=verify remote add --no-gpg-verify --sign-verify="ed25519=file:$key" release "$repo_url"
    ref=$channel/alcard-shell
    ostree --repo=verify pull --commit-metadata-only release "$ref"
    commit=$(ostree --repo=verify rev-parse "release:$ref")
    ostree --repo=verify sign --verify --sign-type=ed25519 --keys-file="$key" "$commit"
    printf '%s\n' "$commit" > "alcard-shell.head"
    printf '%s\n' "alcard-rc:$channel/alcard-shell" > expected.origin
    su -s /bin/sh cardtest -c "apk-ostree rebase alcard-rc:$channel/alcard-shell"
    apk-ostree status --json > staged.json
    ;;
2)
    enrollment_config
    sha256sum -c config.sha256
    apk-ostree status --json > booted.json
    python3 - <<'PY'
import json
from pathlib import Path
def deployments(filename):
    return json.loads(Path(filename + ".json").read_text())["deployments"]
def one(rows, key):
    row, = (r for r in rows if r[key])
    return row
initial, staged, booted = map(deployments, ("initial", "staged", "booted"))
before = one(initial, "booted")
head = Path("alcard-shell.head").read_text().strip()
assert before["origin"] == "factory:releases/v5/alcard-shell" and before["checksum"] != head
assert one(staged, "booted")["checksum"] == before["checksum"]
for rows in (staged, booted):
    target = one(rows, "default")
    assert target["checksum"] == head and target["base_signature_verified"]
    assert target["origin"] == Path("expected.origin").read_text().strip()
    assert target["requested-packages"] == before["requested-packages"]
    reserve, = (r for r in rows if r["menu_entry"] == 1)
    assert reserve["checksum"] == before["checksum"]
    factory = one(rows, "factory_recovery")
    assert factory["pinned"] and factory["checksum"] == one(initial, "factory_recovery")["checksum"]
assert one(booted, "booted")["checksum"] == head
print("ALCARD_RC_ENROLL_OK", before["version"], one(booted, "booted")["version"], head)
PY
    ;;
*) exit 1 ;;
esac
echo "$((step + 1))" > step
sed 's/^/ALCARD_ENV /' /sysroot/boot/loader/uEnv.txt
