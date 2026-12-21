#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run inside the disposable Alpine builder as root. Use a private mount
# namespace, synthetic kernels, a private sysroot and loopback registry only.
set -euo pipefail
[[ $EUID == 0 && -f /etc/alpine-release ]] || exit 2
if [[ $1 != --private ]]; then
    exec unshare --mount --propagation private bash "$0" --private "$@"
fi
shift
root=$(cd "$(dirname "$0")/../.." && pwd)
client=$(realpath "$1")
helper=$(realpath "$2")
work=$(mktemp -d "$root/.alcard-local/work/registry-bls.XXXXXXXX")
echo "Test directory $work"
cd "$work"
unset ALCARD_ATOMIC_SIGNING_KEY COSIGN_REPOSITORY
export COSIGN_PASSWORD='' HOME=$work GOMAXPROCS=1 XDG_CONFIG_HOME=$work/.config
export HTTPS_PROXY=http://127.0.0.1:1 HTTP_PROXY=http://127.0.0.1:1 NO_PROXY=127.0.0.1
mkdir -p upper work client/{usr,bin,dev,proc,lib,sbin,etc/apk-ostree/keys,run/apk-ostree-offline,tmp,root,var/cache,sysroot}
mount --bind client client
mount -t overlay overlay -o lowerdir=/usr,upperdir="$work/upper",workdir="$work/work" client/usr
for d in bin lib dev proc sbin; do mount --rbind "/$d" "client/$d"; done
install -Dm755 "$client" client/usr/bin/apk-ostree
install -Dm755 "$helper" client/usr/libexec/apk-ostree/boot
install -Dm755 "$(command -v cosign)" client/usr/bin/cosign
cp -a /etc/containers client/etc/
port=${TEST_REGISTRY_PORT:-5143}
name=127.0.0.1:$port/fixture/os
printf '[[registry]]\nlocation="127.0.0.1:%s"\ninsecure=true\n' "$port" >client/etc/containers/registries.conf
cat >registry.yml <<CFG
version: 0.1
storage:
  filesystem:
    rootdirectory: $work/registry
http:
  addr: 127.0.0.1:$port
CFG
docker-registry serve registry.yml >registry.log 2>&1 & server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
cosign generate-key-pair
kill -0 "$server"
install -Dm644 cosign.pub client/usr/lib/apk-ostree/cosign.pub
python3 "$root/tools/atomic-factory-key.py" secret client/etc/apk-ostree/keys/vendor.pub
key=$work/client/etc/apk-ostree/keys/vendor.pub
branch=releases/v5/channels/dev/alcard-shell
arch=$(apk --print-arch)
cat >client/usr/lib/apk-ostree/target.json <<JSON
{"name":"test","architecture":"$arch","os_id":"test","board":"test","desktop":"shell",
"stateroot":"test","boot":"bls","platform_boot_required":false,"recovery":"none",
"remote":"vendor","key":"/etc/apk-ostree/keys/vendor.pub","factory_ref":"releases/v5/alcard-shell",
"history_url":"https://127.0.0.1:1/unreachable","apk_url":"https://127.0.0.1:1/unreachable",
"channels":{"dev":{"branch":"$branch","image":"registry:$name:dev"}}}
JSON
admin=(ostree admin --sysroot="$work/client/sysroot")
ostree admin init-fs --modern "$work/client/sysroot"
"${admin[@]}" os-init test
local_repo=(ostree --repo="$work/client/sysroot/ostree/repo")
"${local_repo[@]}" config set sysroot.bootloader none
mkdir -p client/sysroot/ostree/deploy/test/var/{lib,cache}
mount --bind client/sysroot/ostree/deploy/test/var client/var
mkdir -p tree/usr/{lib/modules/1,lib/apk/db,etc/apk}
install -Dm644 cosign.pub tree/usr/lib/apk-ostree/cosign.pub
cp client/usr/lib/apk-ostree/target.json tree/usr/lib/apk-ostree/
# A legacy signed descriptor permits the fixture to exercise both installed adapter policies.
sed -i 's/"platform_boot_required":false,//' tree/usr/lib/apk-ostree/target.json
install -Dm644 "$key" tree/usr/etc/apk-ostree/keys/vendor.pub
echo "$arch" > tree/usr/etc/apk/arch
echo kernel > tree/usr/lib/modules/1/vmlinuz
echo initrd > tree/usr/lib/modules/1/initramfs.img
if [[ -n ${TEST_APK_DIR:-} ]]; then
    # Exercise a local, signature-checked APK with no network repositories.
    mkdir -p client/etc/apk
    cp -a /etc/apk/keys client/etc/apk/
    touch client/etc/apk/repositories
    repo=$TEST_APK_DIR
    cp "$repo"/oniguruma-[0-9]*.apk client/test.apk
    ln -s usr/lib tree/lib
    apk --root "$work/tree" --keys-dir /etc/apk/keys --repositories-file /dev/null --initdb --no-scripts add "$repo"/musl-[0-9]*.apk
    cp -a tree/etc/apk/. tree/usr/etc/apk/
    cp -a /etc/apk/keys tree/usr/etc/apk/
    rm -rf tree/etc tree/dev
else
    printf 'P:test\nV:1\nA:%s\nC:Q1abc\n' "$arch" > tree/usr/lib/apk/db/installed
fi

# Under qemu-user the namespace owner must run natively. The client, APK
# solver, checkout and libostree still run as aarch64 binaries.
if [[ -n ${TEST_BWRAP_ROOT:-} ]]; then
    mkdir -p client/native/usr
    cp -a "$TEST_BWRAP_ROOT/lib" client/native/
    cp -a "$TEST_BWRAP_ROOT/usr/"{bin,lib} client/native/usr/
    rm client/usr/bin/bwrap
    cat >client/usr/bin/bwrap <<'BWRAP'
#!/bin/sh
exec /native/lib/ld-musl-x86_64.so.1 --library-path /native/lib:/native/usr/lib /native/usr/bin/bwrap "$@"
BWRAP
    chmod +x client/usr/bin/bwrap
fi
# Unprivileged user namespaces require userxattr, which also disables
# redirect_dir. Only adapt this chroot's checkout mount in that test mode.
if [[ ${TEST_ROOTLESS_OVERLAY:-0} == 1 ]]; then
    mkdir -p client/native
    cp /bin/mount client/native/mount
    cat >client/native/mount-test <<'MOUNT'
#!/bin/sh
if [ "$1" = -t ] && [ "$2" = overlay ]; then
    exec /native/mount -t overlay -o "${4%,redirect_dir=off},userxattr" "$5" "$6"
fi
exec /native/mount "$@"
MOUNT
    chmod +x client/native/mount-test
    mount --bind client/native/mount-test client/bin/mount
fi
echo '{}' > digests.json
ostree --repo=repo init --mode=archive
run_client() { HOME=/root chroot client /usr/bin/apk-ostree "$@"; }
push_image() {
    skopeo copy --preserve-digests --dest-tls-verify=false --digestfile digest "oci:$work/layout:$1" "docker://$name:$2"
}
publish_image() {
    # Stage an isolated release bundle for the real publisher. The copy
    # only has this fixture's descriptor, keys and loopback destination.
    local bundle="$work/publisher/.alcard-local/releases/v5/$version"
    mkdir -p "$bundle/assets" publisher/.alcard-local/work
    install -Dm755 "$root/tools/oci-guard.py" publisher/tools/oci-guard.py
    install -Dm755 "$root/scripts/publish-release-oci.sh" publisher/scripts/publish-release-oci.sh
    install -Dm644 client/usr/lib/apk-ostree/target.json publisher/board/cardputer-zero/targets/alcairn-alcard-v5.json
    install -Dm644 "$key" publisher/packaging/apk/alcard-keys/alcard-rc.pub
    install -Dm644 client/etc/containers/registries.conf "$XDG_CONFIG_HOME/containers/registries.conf"
    ln -s "$work/repo" "$bundle/history"
    skopeo copy --preserve-digests "oci:$work/layout:$n" "oci:$bundle/oci:dev"
    cat >"$bundle/assets/test-$version.json" <<RELEASE
{"version":"$version","target":"test","channels":{"dev":{"ref":"$branch","image":"registry:$name:dev","digest":"$(cat digest)","commit":"$commit"}}}
RELEASE
    ALCARD_COSIGN_KEY=$work/cosign.key ALCARD_COSIGN_PUBLIC_KEY=$work/cosign.pub \
        bash publisher/scripts/publish-release-oci.sh v5 "$version"
}
for n in 1 2; do
    version=3.25.1-rc$n
    printf 'ID=test\nNAME=Test\nPRETTY_NAME=Test\nVERSION_ID=%s\n' "$version" > tree/usr/lib/os-release
    commit=$(ostree --repo=repo commit -b "$branch" -s "$version" --tree=dir=tree \
        --add-metadata-string="version=$version" --add-metadata-string=org.alcairn.target=test \
        --sign-type=ed25519 --sign-from-file=secret)
    if [[ $n == 1 ]]; then
        first=$commit
        "${local_repo[@]}" pull-local "$work/repo" "$commit"
        printf '[origin]\nrefspec=vendor:%s\n[apk-ostree]\nimage=registry:%s:dev\n' "$branch" "$name" >origin
        "${admin[@]}" deploy --os=test --origin-file="$work/origin" --karg=quiet "$commit"
        run_client boot-config --json | grep -q quiet
        test ! -f client/sysroot/boot/loader/uEnv.txt
        if [[ -n ${TEST_APK_DIR:-} && -z ${TEST_OLD_APK_DIR:-} ]]; then
            run_client install /test.apk
            if run_client override remove musl --install musl --allow-inactive --dry-run >conflict.log 2>&1; then exit 1; fi
            grep -q 'conflicting requests for musl' conflict.log
            run_client status --json >first.json
            first=$(python3 -c 'import json; d=json.load(open("first.json"))["deployments"][0]; assert d["local-packages"]==["oniguruma"];print(d["checksum"])')
            rm client/test.apk
        fi
    fi
    history=$(python3 "$root/tools/oci-history.py" repo "$branch" "$key" digests.json)
    "$client" compose container-encapsulate repo "$commit" "oci:$work/layout:$n" \
        --label org.alcairn.target=test --label org.alcairn.architecture="$arch" \
        --label "org.alcairn.branch=$branch" --label "org.alcairn.history=$history" \
        --label "org.opencontainers.image.version=$version"
    push_image "$n" "$n"
    if [[ $n == 2 ]]; then
        push_image 2 dev
        if run_client system-update --check >error.log 2>&1; then exit 1; fi
        grep -q 'Cosign verification failed' error.log
    fi
    publish_image
    if [[ $n == 1 && -n ${TEST_OLD_APK_DIR:-} ]]; then
        # Change only the APK index. Keep the signed OCI manifest fixed.
        mkdir -p "packages/$arch"
        cp "$TEST_APK_DIR"/musl-[0-9]*.apk "$TEST_OLD_APK_DIR"/oniguruma-*.apk "$TEST_APK_DIR"/oniguruma-*.apk "packages/$arch/"
        cp "$TEST_OLD_APK_DIR/APKINDEX.tar.gz" "packages/$arch/"
        touch -t 202001010000 "packages/$arch/APKINDEX.tar.gz"
        python3 -m http.server 18137 --bind 127.0.0.1 --directory packages >http.log 2>&1 & http=$!
        trap 'kill "$server" "$http" 2>/dev/null || :' EXIT
        echo http://127.0.0.1:18137 >client/etc/apk/repositories
        sleep 1
        run_client install oniguruma
        run_client upgrade --check && exit 1
        test "$?" = 77
        cp "$TEST_APK_DIR/APKINDEX.tar.gz" "packages/$arch/"
        # A disabled repository left an unreadable index in the shared cache.
        echo stale >client/var/cache/apk-ostree/apk/APKINDEX.deadbeef.tar.gz
        start=$(wc -l < registry.log)
        run_client upgrade --check
        run_client db diff available --json >available.json
        python3 -c 'import json; a,b=json.load(open("available.json"))["oniguruma"]; assert a!=b and len(a.split())==len(b.split())==3'
        skopeo inspect --raw "oci:$work/layout:1" >manifest.json
        tail -n "+$((start+1))" registry.log >check.log
        python3 -c 'import json; assert all(x["digest"] not in open("check.log").read() for x in json.load(open("manifest.json"))["layers"])'
        run_client upgrade --download-only
        kill "$http" "$server"
        wait "$http" "$server" || true
        trap - EXIT
        run_client cleanup --repomd
        cp client/etc/apk/repositories repo-before
        echo '# changed' >>client/etc/apk/repositories
        if run_client upgrade --cache-only >error.log 2>&1; then exit 1; fi
        grep -q 'plan changed' error.log
        cp repo-before client/etc/apk/repositories
        file=$(find client/var/cache/apk-ostree/oci -name 'oniguruma*.apk' | head -1)
        cp "$file" saved.apk
        echo changed >>"$file"
        if run_client upgrade --cache-only >error.log 2>&1; then exit 1; fi
        cp saved.apk "$file"
        run_client upgrade --cache-only
        run_client db list default --json >applied.json
        python3 -c 'import json; assert json.load(open("applied.json"))["oniguruma"] == json.load(open("available.json"))["oniguruma"][1]'
        echo 'Verified APK-only update on a fixed OCI head, exact offline plan and no OS layer transfer during check'
        exit 0
    fi
    printf '{"%s":"%s"}\n' "$commit" "$(cut -d: -f2 digest)" >digests.json
done
sed -i 's/"name":"test"/"name":"another-board"/' client/usr/lib/apk-ostree/target.json
if run_client system-update --check >error.log 2>&1; then exit 1; fi
grep -q 'does not match this target' error.log
sed -i 's/"name":"another-board"/"name":"test"/' client/usr/lib/apk-ostree/target.json
if [[ -n ${TEST_APK_DIR:-} ]]; then
    echo http://127.0.0.1:1/broken >client/etc/apk/repositories
    run_client upgrade --check | grep -q "$commit"
    run_client status --json >partial.json
    python3 -c 'import json; u=json.load(open("partial.json"))["available"]; assert u["layer_error"] and u["version"]=="3.25.1-rc2"'
    : >client/etc/apk/repositories
fi
start=$(wc -l <registry.log)
run_client system-update --check | grep -q "$commit"
run_client system-update --releases > releases.json
# The next trust root can overlap the original one. A history-only
# key must not authenticate the mutable channel head.
mkdir rotated
(cd rotated && cosign generate-key-pair)
trust=client/usr/lib/apk-ostree
cp rotated/cosign.pub "$trust/next.pub"
echo '{"schema":1,"epoch":2,"active":["next.pub","cosign.pub"],"history":[],"revoked":[]}' >"$trust/trust.json"
run_client system-update --check | grep -q "$commit"
echo '{"schema":1,"epoch":3,"active":["next.pub"],"history":["cosign.pub"],"revoked":[]}' >"$trust/trust.json"
if run_client system-update --check >error.log 2>&1; then exit 1; fi
grep -q 'Cosign verification failed' error.log
rm "$trust/trust.json"
python3 -c 'import json; assert [x["version"] for x in json.load(open("releases.json"))] == ["3.25.1-rc2","3.25.1-rc1"]'
skopeo inspect --raw "oci:$work/layout:2" >manifest.json
tail -n "+$((start+1))" registry.log >check.log
python3 -c 'import json; assert all(x["digest"] not in open("check.log").read() for x in json.load(open("manifest.json"))["layers"])'
# Resolve the previous release by version through the signed digest list.
# Resume a verified publication under overlap. A new-only verifier can
# authenticate the re-signed head while history still uses the former key.
ALCARD_COSIGN_KEY=$work/cosign.key ALCARD_COSIGN_PUBLIC_KEY=$work/cosign.pub \
    ALCARD_COSIGN_BRIDGE_KEY=$work/rotated/cosign.key ALCARD_COSIGN_BRIDGE_PUBLIC=$work/rotated/cosign.pub \
    bash publisher/scripts/publish-release-oci.sh v5 "$version"
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["dev"]["phase"] == "verified"' \
    "publisher/.alcard-local/releases/v5/$version/promotion.json"
echo '{"schema":1,"epoch":3,"active":["next.pub"],"history":["cosign.pub"],"revoked":[]}' >"$trust/trust.json"
run_client system-update --check | grep -q "$commit"
run_client deploy 3.25.1-rc1 --check
old_hash=$(sha256sum "$trust/cosign.pub" | cut -d' ' -f1)
printf '{"schema":1,"epoch":4,"active":["next.pub"],"history":["cosign.pub"],"revoked":["%s"]}\n' "$old_hash" >"$trust/trust.json"
if run_client deploy 3.25.1-rc1 --check >error.log 2>&1; then exit 1; fi
grep -q 'Cosign verification failed' error.log
rm "$trust/trust.json"
echo 'Verified promotion resume, bridge signatures, history-only keys and revocation'
run_client deploy 3.25.1-rc1 --download-only
cp client/var/lib/apk-ostree/available.json before-check
run_client deploy 3.25.1-rc1 --check
cmp before-check client/var/lib/apk-ostree/available.json
if run_client db diff available >error.log 2>&1; then exit 1; fi
grep -q -- '--preview' error.log
# A real cache filesystem smaller than the recovery reserve must fail
# before layer transfer. The previous download remains usable underneath.
cache=client/var/cache/apk-ostree/oci
mount -t tmpfs -o size=8m tmpfs "$cache"
start=$(wc -l <registry.log)
if run_client upgrade --download-only >error.log 2>&1; then exit 1; fi
grep -q 'insufficient space for OCI transfer' error.log
tail -n "+$((start+1))" registry.log >capacity.log
python3 -c 'import json; assert all(x["digest"] not in open("capacity.log").read() for x in json.load(open("manifest.json"))["layers"])'
umount "$cache"
run_client deploy 3.25.1-rc1 --cache-only --check
echo 'Verified OCI recovery reserve on an 8 MiB filesystem'
# Lose the transaction worker at both helper completion boundaries. The
# previous receipt must still activate offline and a retry must reap scratch.
for tool in /usr/bin/skopeo /usr/libexec/apk-ostree/container; do
    mv "client$tool" "client$tool.real"
    cat >"client$tool" <<'FAULT'
#!/bin/sh
set -eu
"$0.real" "$@"
case "$1 ${2-}" in
    "copy "*|"container unencapsulate")
        touch /run/fault
        kill -KILL "$PPID" ;;
esac
FAULT
    chmod +x "client$tool"
    if run_client upgrade --download-only >error.log 2>&1; then exit 1; fi
    test -e client/run/fault
    rm client/run/fault
    mv "client$tool.real" "client$tool"
    run_client deploy 3.25.1-rc1 --cache-only --check
done
echo 'Verified interruption at Skopeo and OCI import boundaries'
# A failed adapter must leave the previous checkout selected.
sed -i 's/"platform_boot_required":false/"platform_boot_required":true/' client/usr/lib/apk-ostree/target.json
cat >client/usr/libexec/apk-ostree/platform-boot <<'MOCK'
#!/bin/sh
case $1 in
applicable) exit 0 ;;
abi-version) echo 2 ;;
transaction-status) echo '{}' ;;
prepare) echo "$3" >/run/test-trial; exit 1 ;;
abort) test "$(cat /run/test-trial)" = "$2" && rm /run/test-trial ;;
*) exit 2 ;;
esac
MOCK
chmod +x client/usr/libexec/apk-ostree/platform-boot
if run_client system-update >error.log 2>&1; then exit 1; fi
grep -q 'platform boot preparation failed' error.log
test ! -e client/run/test-trial
test ! -e client/var/lib/apk-ostree/system-update.json
# Check the exact trial and checkout recorded at publication. The worker
# has a private /run. Test online cancellation in the booted GRUB guest.
sed -i 's/test-trial; exit 1/test-trial; exit 0/' client/usr/libexec/apk-ostree/platform-boot
run_client system-update
run_client status --json > after-prepare.json
python3 - <<'READY'
import json
ready = json.load(open("client/run/apk-ostree-reboot-ready"))
assert ready["deployment"] == json.load(open("after-prepare.json"))["boot_default"]
assert ready["platform"] == {}
assert ready["deployment"]["checksum"] == open("client/run/test-trial").read().strip()
READY
chroot client /usr/libexec/apk-ostree/platform-boot abort "$(cat client/run/test-trial)"
test ! -e client/run/test-trial
rm client/run/apk-ostree-reboot-ready
run_client rollback
# Simulate a process dying after intent sync and before the BLS swap.
run_client status --json > before-interrupt.json
python3 - "$commit" <<'PYTHON'
import json, sys
from pathlib import Path
state = json.load(open("before-interrupt.json"))
journal = dict(previous=state["boot_default"], commit=sys.argv[1], platform=True, prepared=None)
Path("client/var/lib/apk-ostree/system-update.json").write_text(json.dumps(journal))
PYTHON
echo "$commit" > client/run/test-trial
"${local_repo[@]}" refs --create=apk-ostree/prepared-roots/test "$commit"
run_client cancel
test ! -e client/var/lib/apk-ostree/system-update.json
test ! -e client/run/test-trial
test -z "$("${local_repo[@]}" refs --list apk-ostree/prepared-roots/test)"
test "$("${admin[@]}" status --json | python3 -c 'import json,sys;print(json.load(sys.stdin)["deployments"][0]["checksum"])')" = "$first"
sed -i 's/"platform_boot_required":true/"platform_boot_required":false/' client/usr/lib/apk-ostree/target.json
echo 'Verified platform failure before BLS and preview isolation'
run_client upgrade --download-only
test -z "$(find "$cache" -maxdepth 2 -type d -name repo -print -quit)"
if run_client upgrade --download-only --install not-a-real-package-xyz >error.log 2>&1;then exit 1;fi
echo '{' > client/var/lib/apk-ostree/available.json
run_client status --json >check.json 2>diagnostic
grep -q 'available.json' diagnostic
# GC must keep the previous verified download and its private APK cache,
# and drop a failed plan and a stale digest while preserving foreign pins.
stale=$(printf '%064d' 9)
mkdir "client/var/cache/apk-ostree/oci/$stale"
"${local_repo[@]}" refs --create="apk-ostree/oci/other/$stale" "$commit"
run_client cleanup --repomd
test ! -d "client/var/cache/apk-ostree/oci/$stale"
test "$("${local_repo[@]}" rev-parse "apk-ostree/oci/other/$stale")" = "$commit"
kill "$server"
wait "$server" || true
trap - EXIT
cp cosign.pub saved.pub
echo changed > client/usr/lib/apk-ostree/cosign.pub
if run_client upgrade --cache-only >error.log 2>&1; then exit 1; fi
grep -q 'trust key changed' error.log
cp saved.pub client/usr/lib/apk-ostree/cosign.pub
run_client upgrade --cache-only
run_client status --json > status.json
run_client cleanup --base
test -z "$("${local_repo[@]}" refs --list apk-ostree/oci/test)"
python3 - "$commit" "$first" "${TEST_APK_DIR:-}" <<'PY'
import json, sys
a, b = json.load(open("status.json"))["deployments"]
assert a["default"] and a["base_digest"] == "sha256:" + sys.argv[1]
assert b["rollback"] and b["checksum"] == sys.argv[2]
assert a["base_signature_verified"] and b["base_signature_verified"]
if sys.argv[3]:
    assert a["local-packages"] == a["packages"] == ["oniguruma"]
else:
    assert a["checksum"] == sys.argv[1]
PY
# Simulate interruption after BLS publication, with a subsequently
# changed platform trial. Recovery must restore the former boot target.
sed -i 's/"platform_boot_required":false/"platform_boot_required":true/' client/usr/lib/apk-ostree/target.json
python3 - <<'AFTER'
import json
from pathlib import Path
prev = json.load(open("before-interrupt.json"))["boot_default"]
target = json.load(open("status.json"))["boot_default"]
Path("client/run/test-trial").write_text(target["checksum"])
journal = dict(previous=prev, commit=target["checksum"], platform=True,
               prepared=dict(deployment=prev, platform={"trial":"missing"}))
Path("client/var/lib/apk-ostree/system-update.json").write_text(json.dumps(journal))
AFTER
run_client cancel
test ! -e client/run/test-trial
test ! -e client/var/lib/apk-ostree/system-update.json
sed -i 's/"platform_boot_required":true/"platform_boot_required":false/' client/usr/lib/apk-ostree/target.json
run_client boot-config --json | grep -q quiet
test "$("${admin[@]}" status --json | python3 -c 'import json,sys;print(json.load(sys.stdin)["deployments"][0]["checksum"])')" == "$first"
# The same deployment API must regenerate the Cardputer backend as well.
"${local_repo[@]}" config set sysroot.bootloader uboot
touch client/sysroot/boot/loader/uEnv.txt
run_client kargs --append=panic=5
run_client boot-config --json | grep -q panic=5
grep '^bootargs=' client/sysroot/boot/loader/uEnv.txt | grep -q panic=5
# A stale backend file must never override the canonical BLS arguments.
echo 'bootargs=broken' > client/sysroot/boot/loader/uEnv.txt
run_client kargs | grep -q panic=5
run_client rollback
run_client kargs >rolled-back.args
grep -qx quiet rolled-back.args
# Only now provide a native server. Check explicit transport selection
# while the registry remains unavailable and its key is absent.
rm client/usr/lib/apk-ostree/cosign.pub
mkdir client/mirror
mount --bind "$work/repo" client/mirror
mount -o remount,bind,ro client/mirror
"${local_repo[@]}" remote add --no-gpg-verify --sign-verify=ed25519=file:/etc/apk-ostree/keys/vendor.pub vendor file:///mirror
run_client rebase "vendor:$branch"
run_client status --json >native.json
python3 - "$branch" "$commit" <<'PY'
import json, sys
d = json.load(open("native.json"))["deployments"][0]
assert d["default"] and d["base_signature_verified"]
assert d["origin"] == "vendor:" + sys.argv[1]
assert d["base_digest"] == "sha256:" + sys.argv[2]
PY
echo "Verified registry, metadata-only check, offline apply, BLS rollback, U-Boot and native transport"
# Cardputer identifies the pinned FAT target by checkout, even when the
# checksum is reused with another serial after a kernel argument edit.
# Give the second stateroot its actual hardware descriptor. Reusing
# the test/BLS descriptor would intentionally disable Cardputer policy.
sed -i 's/"stateroot":"test"/"stateroot":"alcard"/;s/"board":"test"/"board":"alcard-board-zero-v5"/;s/"boot":"bls"/"boot":"uboot"/;s/"recovery":"none"/"recovery":"fat-recovery"/' tree/usr/lib/apk-ostree/target.json
commit=$(ostree --repo=repo commit -b "$branch" -s card --tree=dir=tree --add-metadata-string="version=$version" --add-metadata-string=org.alcairn.target=test --sign-type=ed25519 --sign-from-file=secret)
"${local_repo[@]}" pull-local "$work/repo" "$commit"
"${admin[@]}" os-init alcard
printf '[origin]\nrefspec=vendor:%s\n' "$branch" >card.origin
"${admin[@]}" deploy --os=alcard --origin-file="$work/card.origin" --retain \
    --karg=rootflags=rw --karg="alcard.version=$version" "$commit"
"${admin[@]}" pin 0
ln -s "deploy/alcard/deploy/$commit.0" client/sysroot/ostree/alcard-factory
card() { run_client --stateroot=alcard "$@"; }
run_client status --json >multi.json
python3 -c 'import json; s=json.load(open("multi.json"));assert s["boot_default"]["stateroot"]=="alcard";assert [d["stateroot"] for d in s["deployments"] if d["default"]]==["test"]'
card kargs --append=panic=7
card status --json >card.json
python3 - <<'PY'
import json
a, b = [d for d in json.load(open("card.json"))["deployments"] if d["stateroot"] == "alcard"][:2]
assert a["default"] and not a["factory_recovery"]
assert a["checksum"] == b["checksum"] and a["serial"] != b["serial"]
assert b["pinned"] and b["factory_recovery"] and b["rollback"]
PY
grep '^bootargs=' client/sysroot/boot/loader/uEnv.txt | grep -F "alcard.version=$version" | grep -q panic=7
card rollback
card kargs >card.args
grep -qx rootflags=rw card.args
card status --json >factory.json
python3 -c 'import json; d=json.load(open("factory.json"))["deployments"][0];assert d["default"] and d["factory_recovery"] and d["pinned"]'
echo "Verified pinned Cardputer recovery identity across kargs and rollback"
