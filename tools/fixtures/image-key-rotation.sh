#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
set -eu
finish() {
    echo "ALCARD_PROBE_EXIT $1"
    sync
    poweroff -f
}
trap 'finish $?' EXIT
test -f /run/ostree-booted
test "$(cat /run/openrc/softlevel)" = default
test -z "$(ip -4 route show default)"
mkdir -p /var/lib/rotation-state
cd /var/lib/rotation-state
public=/var/lib/rotation-public
pkgver=$(cat "$public/pkgver")
key=/etc/apk-ostree/keys/alcard-rc.pub
channel=releases/v5/alcard-shell
bridge=releases/v5/transition
url=http://127.0.0.1:8731
python3 -m http.server 8731 --bind 127.0.0.1 --directory "$public" > /tmp/rotation-http.log 2>&1 &
for attempt in $(seq 1 30); do
    if wget -qO /tmp/rotation.sha "$url/new.sha" 2>/dev/null; then break; fi
    sleep 1
done
cmp /tmp/rotation.sha "$public/new.sha"

deny() {
    if "$@" > /tmp/rotation-denied 2>&1; then
        echo "unexpected trust: $*"; return 1
    fi
    cat /tmp/rotation-denied
    grep -Eiq "untrusted signature|bad signature|signature couldn't be verified" /tmp/rotation-denied
}
apk_check() {
    phase=$1
    case $phase in old) revision=100 ;; overlap) revision=101 ;; new) revision=102 ;; esac
    dest=$(mktemp -d)
    # An empty installed database prevents fetch from using local packages.
    mkdir -p "$dest/etc/apk"
    echo "$url/$phase" > "$dest/etc/apk/repositories"
    cp -R /etc/apk/keys "$dest/etc/apk/"
    apk --root "$dest" --arch aarch64 --no-cache fetch --output "$dest" alcard-keys &&
        apk --keys-dir /etc/apk/keys verify "$dest/alcard-keys-${pkgver}-r$revision.apk"
}
cold() {
    target=$1
    tmp=$(mktemp -d)
    ostree --repo="$tmp" init --mode=bare-user
    ostree --repo="$tmp" remote add --no-gpg-verify --sign-verify="ed25519=file:$key" release "$url/repo"
    ostree --repo="$tmp" pull --commit-metadata-only --depth=-1 release "$target" || return 1
    if [ "$target" = "$channel" ]; then names="new overlap old"; else names="overlap old"; fi
    set -- $names
    test "$(ostree --repo="$tmp" rev-parse "release:$target")" = "$(cat "$public/$1.sha")" || return 1
    head=$1
    for name in $names; do
        ostree --repo="$tmp" sign --verify --sign-type=ed25519 --keys-file="$key" "$(cat "$public/$name.sha")" || return 1
    done
    content=/usr/etc/apk-ostree/keys/alcard-rc.keys
    ostree --repo="$tmp" pull --subpath="$content" release "$target" || return 1
    ostree --repo="$tmp" cat "release:$target" "$content" > "$tmp/bundle" || return 1
    cmp "$public/$head.pub" "$tmp/bundle"
}
step=$(cat step 2>/dev/null || echo 0)
case $step in
    0) boot=old; default=old; trust=old; rel=100 ;;
    1) boot=overlap; default=overlap; trust=overlap; rel=101 ;;
    2) boot=new; default=new; trust=new; rel=102 ;;
    3) boot=overlap; default=new; trust=overlap; rel=101 ;;
    4) boot=factory; default=new; trust=old; rel=100 ;;
    *) exit 1 ;;
esac
apk-ostree status --json > status.json
python3 - "$boot" "$default" <<'PY'
import json, sys
from pathlib import Path
rows = json.loads(Path("status.json").read_text())["deployments"]
def sha(name):
    return Path("/var/lib/rotation-public", name + ".sha").read_text().strip()
for flag, name in (("booted", sys.argv[1]), ("default", sys.argv[2])):
    item, = (r for r in rows if r[flag])
    assert item["checksum"] == sha(name), (flag, item, name)
factory = Path("/sysroot/ostree/alcard-factory").resolve(strict=True).name
pinned, = (r for r in rows if r["checksum"] == sha("factory"))
assert factory == f"{pinned['checksum']}.{pinned['serial']}" and pinned["pinned"]
if sys.argv[2] == "new":
    reserve, = (r for r in rows if r["menu_entry"] == 1)
    assert reserve["checksum"] == sha("overlap")
PY
grep -Fxq alcard-keys /etc/apk/world
apk info --exists "alcard-keys=${pkgver}-r$rel"
test "$(readlink "$key")" = alcard-rc.keys
cmp "$key" "$public/$trust.pub"
cmp "$key" "/usr$key"
for signer in old new; do
    path=/etc/apk/keys/rotation-$signer.rsa.pub
    if [ "$trust" = overlap ] || [ "$trust" = "$signer" ]; then
        cmp "$path" "/usr$path"
        apk_check "$signer"
    else
        test ! -e "$path"
        deny apk_check "$signer"
        deny apk --keys-dir /etc/apk/keys verify "$public/$signer/aarch64/"*.apk
    fi
done
case $step in
0)
    sha256sum /sysroot/boot/loader/uEnv.txt > menu.sha256
    deny cold "$channel"
    deny apk-ostree upgrade
    sha256sum -c menu.sha256
    apk-ostree status --json > after.json
    cmp status.json after.json
    cold "$bridge"
    apk_check overlap
    apk-ostree rebase "alcard-rc:$bridge"
    ;;
1) cold "$channel"; apk-ostree rebase "alcard-rc:$channel" ;;
2|3) cold "$channel" ;;
4)
    grep -qw alcard.boot=fat /proc/cmdline
    deny cold "$channel"
    cold "$bridge"
    apk_check overlap
    ;;
esac
echo "ALCARD_ROTATION_OK $step $boot $trust"
echo "$((step + 1))" > step
