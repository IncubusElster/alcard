#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Disposable Alpine builder only. No external network, no production key.
set -euo pipefail
[[ $EUID == 0 && -f /etc/alpine-release ]]
if [[ $1 != --private ]]; then
    exec unshare --mount --propagation private bash "$0" --private "$@"
fi
shift
binary=$(realpath "$1")
dir=$(mktemp -d)
echo "$dir"
cd "$dir"
mkdir -p root/{usr,bin,dev,proc,lib,sbin,run/apk-ostree-offline,etc/apk-ostree/keys,tmp,var,sysroot} tree/usr/{etc/apk,lib/modules/1,lib/apk/db,lib/apk-ostree}
for d in bin dev proc lib sbin usr; do mount --rbind "/$d" "root/$d"; done
cp "$binary" root/client
mount -t tmpfs tmpfs root/usr/lib/apk-ostree 2>/dev/null || {
    mkdir -p upper work
    umount -R root/usr
    mount -t overlay overlay -o lowerdir=/usr,upperdir="$dir/upper",workdir="$dir/work",userxattr root/usr
    mkdir -p root/usr/lib/apk-ostree
}
mount -t tmpfs tmpfs root/usr/libexec/apk-ostree
cp /usr/libexec/apk-ostree/boot root/usr/libexec/apk-ostree/
admin=(ostree admin --sysroot="$dir/root/sysroot")
ostree admin init-fs --modern "$dir/root/sysroot"
"${admin[@]}" os-init test
local_repo=(ostree --repo="$dir/root/sysroot/ostree/repo")
"${local_repo[@]}" config set sysroot.bootloader none
mkdir -p root/sysroot/ostree/deploy/test/var/{lib/apk-ostree,cache}
mount --bind root/sysroot/ostree/deploy/test/var root/var
arch=$(apk --print-arch)
echo "$arch" > tree/usr/etc/apk/arch
echo kernel >tree/usr/lib/modules/1/vmlinuz
echo initrd >tree/usr/lib/modules/1/initramfs.img
printf 'P:test\nV:1\nA:%s\nC:Q1abc\n' "$arch" >tree/usr/lib/apk/db/installed
branch=releases/v5/channels/dev/alcard-shell
cat >tree/usr/lib/apk-ostree/target.json <<JSON
{"name":"test","architecture":"$arch","os_id":"test","board":"test","desktop":"shell",
"stateroot":"test","boot":"bls","platform_boot_required":true,"recovery":"none",
"remote":"vendor","key":"/etc/apk-ostree/keys/vendor.pub","factory_ref":"releases/v5/alcard-shell",
"history_url":"https://example.org/history","apk_url":"https://example.org/apk",
"channels":{"dev":{"branch":"$branch","image":"registry:example.org/test:dev"}}}
JSON
cp tree/usr/lib/apk-ostree/target.json root/usr/lib/apk-ostree/
cat >root/usr/libexec/apk-ostree/platform-boot <<'MOCK'
#!/bin/sh
case $1 in
applicable) exit 0 ;;
abi-version) echo 2 ;;
transaction-status)
    if test -f /run/test-trial && test -f /run/kill-after; then
        if test -f /run/armed; then kill -KILL "$PPID"; else touch /run/armed; fi
    fi
    echo '{}' ;;
prepare)
    if test -f /run/kill-initial; then kill -KILL "$PPID"; exit 1; fi
    echo "$3" >/run/test-trial; if test -f /run/kill-before; then kill -KILL "$PPID"; fi; test ! -f /run/fail ;;
abort) rm -f /run/test-trial ;;
*) exit 2 ;;
esac
MOCK
chmod +x root/usr/libexec/apk-ostree/platform-boot
openssl genpkey -algorithm ed25519 -out private
openssl pkey -in private -pubout -outform der | tail -c32 >pub
base64 <pub >root/etc/apk-ostree/keys/vendor.pub
{ openssl pkey -in private -outform der | tail -c32; cat pub; } | base64 -w0 >secret
repo=(ostree --repo="$dir/root/mirror")
"${repo[@]}" init --mode=archive
"${local_repo[@]}" remote add --no-gpg-verify --sign-verify=ed25519=file:/etc/apk-ostree/keys/vendor.pub vendor file:///mirror
client() { chroot root /client "$@"; }
state=root/var/lib/apk-ostree
for n in 1 2 3; do
    version=3.25.1-rc$n
    echo >>tree/usr/lib/apk-ostree/target.json
    echo "$n" >tree/usr/lib/modules/1/revision
    printf 'ID=test\nVERSION_ID=%s\n' "$version" >tree/usr/lib/os-release
    rev=$("${repo[@]}" commit -b "$branch" -s "$version" --tree=dir=tree --add-metadata-string="version=$version" --add-metadata-string=org.alcairn.target=test --sign-type=ed25519 --sign-from-file=secret)
    if [[ $n != 3 ]]; then
        "${local_repo[@]}" pull-local "$dir/root/mirror" "$rev"
        printf '[origin]\nrefspec=vendor:%s\n' "$branch" >origin
        "${admin[@]}" deploy --os=test --origin-file="$dir/origin" --karg=quiet "$rev"
    fi
done
# Reject a valid object under the wrong digest before it can poison the
# destination. A repaired source must work without changing the sysroot.
old=$("${repo[@]}" rev-parse "$rev^")
object() { printf 'root/mirror/objects/%s/%s.commit' "$(printf %.2s "$1")" "$(printf %s "$1" | cut -c3-)"; }
obj=$(object "$rev")
mv "$obj" intact
cp "$(object "$old")" "$obj"
if client upgrade --check >err 2>&1; then exit 1; fi
mv intact "$obj"
client upgrade --check | grep -F "$rev"
for file in prepared system-update stage-intent; do
    echo '{' > "$state/$file.json"
    client status --json >status.json
    client db list default --json-v2 >db.json
    python3 -c 'import json; d=json.load(open("db.json")); assert d["schema_version"]==2 and d["packages"]["test"]["checksum"]=="Q1abc"'
    python3 -c 'import json; s=json.load(open("status.json"));assert s["recovery_required"] and len(s["deployments"])==2'
    if client cleanup --base; then exit 1; fi
    client rollback
    grep -qx '{' "$state/$file.json"
    rm "$state/$file.json"
done
# Stop the caller on either side of the real libostree boot order switch.
boot=root/usr/libexec/apk-ostree/boot
mv "$boot" "$boot.real"
cat >"$boot" <<'BOOT'
#!/bin/sh
set -eu
if test "$1" = deploy && test -f /run/kill-before-deploy; then kill -KILL "$PPID"; exit 1; fi
"$0.real" "$@"
if test "$1" = deploy && test -f /run/kill-after-deploy; then kill -KILL "$PPID"; fi
BOOT
chmod +x "$boot"
default_sha() { client status --json | python3 -c 'import sys,json;print(json.load(sys.stdin)["boot_default"]["checksum"])'; }
before=$(default_sha)
for phase in initial before before-deploy after-deploy after; do
    rm -f root/run/armed
    touch "root/run/kill-$phase"
    if client upgrade; then exit 1; else test "$?" = 137; fi
    rm "root/run/kill-$phase"
    test -s "$state/system-update.json"
    test ! -e root/run/apk-ostree-reboot-ready
    case "$phase" in
        after*) test "$(default_sha)" = "$rev" ;;
        *) test "$(default_sha)" = "$before" ;;
    esac
    client cancel
    test ! -f root/run/test-trial
    test ! -f "$state/system-update.json"
    test ! -e root/run/apk-ostree-reboot-ready
    if [[ $phase == after* ]]; then client rollback; fi
    test "$(default_sha)" = "$before"
    echo "Verified recovery after SIGKILL ($phase)"
done
mv "$boot.real" "$boot"
touch root/run/fail
if client upgrade >err 2>&1; then exit 1; fi
grep -q 'platform boot preparation failed' err
client system-update --lock-finalization
test ! -e root/run/test-trial
if client cancel "$(printf '%064d' 0)"; then exit 1; fi
test -s "$state/prepared.json"
client cancel "$rev"
client system-update --lock-finalization
if client finalize-deployment "$rev" >err 2>&1; then exit 1; fi
grep -q 'platform boot preparation failed' err
test -f "$state/prepared.json"
rm root/run/fail
client finalize-deployment "$rev"
grep -qx "$rev" root/run/test-trial
test -f root/run/apk-ostree-reboot-ready
client rollback
test ! -e root/run/test-trial
sed -i 's/"board":"test"/"board":"different"/' tree/usr/lib/apk-ostree/target.json
"${repo[@]}" commit -b "$branch" -s hostile --tree=dir=tree --add-metadata-string=version=3.25.1-rc4 --add-metadata-string=org.alcairn.target=test --sign-type=ed25519 --sign-from-file=secret
if client rebase "vendor:$branch" >err 2>&1; then exit 1; fi
grep -q 'incompatible' err
echo 'Verified emergency rollback, damaged journals, staged platform failure, retry and signed incompatible BSP'
# A signed change of adapter policy must not silently disable a platform.
sed -i 's/"board":"different"/"board":"test"/;s/"platform_boot_required":true/"platform_boot_required":false/' tree/usr/lib/apk-ostree/target.json
commit_policy() {
    "${repo[@]}" commit -b "$branch" -s policy --tree=dir=tree --add-metadata-string=version=3.25.1-rc5 --add-metadata-string=org.alcairn.target=test --sign-type=ed25519 --sign-from-file=secret
}
commit_policy
if client rebase "vendor:$branch" --check >err 2>&1; then exit 1; fi
grep -q incompatible err
sed -i 's/"platform_boot_required":false/"platform_boot_required":true,"platform_boot_abi":3/' tree/usr/lib/apk-ostree/target.json
commit_policy
adapter=root/usr/libexec/apk-ostree/platform-boot
sed -i 's/applicable) exit 0/applicable) exit 77/' "$adapter"
if client rebase "vendor:$branch" >err 2>&1; then exit 1; fi
grep -q 'requires platform adapter' err
sed -i 's/applicable) exit 77/applicable) exit 0/;s/abi-version) echo 2/abi-version) echo 3/; /transaction-status)/i verify) echo "{\\"trial\\":false}" ;;' "$adapter"
if client rebase "vendor:$branch" >err 2>&1; then exit 1; fi
grep -q 'readback failed' err
test ! -e root/run/test-trial
sed -i 's/^verify).*/verify) echo "{}" ;;/' "$adapter"
client rebase "vendor:$branch"
test -s "$state/platform-trial.json"
echo 'Verified policy mismatch, missing ABI 3 adapter, readback mismatch and signed ABI 3 publication'
