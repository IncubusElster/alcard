#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Disposable Alpine integration fixture. CLIENT HELPER WORK (on the native architecture).
set -eu
client=$(realpath "$1")
helper=$(realpath "$2")
work=$(mktemp -d "$(realpath "$3")/compose-client-XXXXXX")
cd "$work"
echo "Disposable compose fixture: $work"
mkdir -p tree/usr/lib tree/etc/apk/keys
ln -s usr/lib tree/lib
cp -L /etc/apk/keys/*.pub tree/etc/apk/keys/
apk --root "$work/tree" --initdb --keys-dir /etc/apk/keys --repositories-file /etc/apk/repositories add alpine-baselayout alpine-release musl busybox apk-tools libgcc
cp /etc/apk/repositories tree/etc/apk/repositories
mv tree/etc tree/usr/etc
mkdir -p tree/usr/bin
cp "$client" tree/usr/bin/apk-ostree
mkdir -p tree/usr/lib
printf 'ID=alcard\nVERSION_ID=3.25.1-rc1\n' > tree/usr/lib/os-release
ostree init --repo=repo --mode=archive
ostree commit --repo=repo --tree=dir=tree --branch=base --subject=fixture --add-metadata-string=version=3.25.1-rc1
# Use a native base for the fixture. Device production recipes select aarch64.
printf '{"arch":"%s","base":"base","branch":"build","version":"3.25.1-rc2","repositories":"/etc/apk/repositories","packages":["jq"],"extensions":{"tools":["pv"]}}\n' "$(apk --print-arch)" > treefile.json
echo 'Alcard extension test' > overlay.txt
cat > custom.json <<'CFG'
{"add-files":[["overlay.txt","/etc/alcard-custom"]],"postprocess":["test -s /etc/alcard-custom && cp /etc/alcard-custom /usr/lib/alcard-custom"],"add-commit-metadata":{"test.suite":"apk-ostree"}}
CFG
sed 's/{"arch"/{"include":"custom.json","arch"/' treefile.json > input.json
mv input.json treefile.json
# git-init-template has install_if=git. The strong request must still win.
sed 's/"packages":\["jq"\]/"recommends":false,"packages":["git"]/' treefile.json > weak.json
"$client" compose install weak.json repo weak
if grep -qx P:git-init-template weak/root/usr/lib/apk/db/installed; then exit 1; fi
grep -qx P:git weak/root/usr/lib/apk/db/installed
sed 's/"packages":\["git"\]/"packages":["git","git-init-template"]/' weak.json > strong.json
"$client" compose install strong.json repo strong
grep -qx P:git-init-template strong/root/usr/lib/apk/db/installed
"$client" compose install treefile.json repo build
"$client" compose postprocess build
printf 'keep stamp data' > stamp
"$client" compose commit build --touch-if-changed stamp --write-composejson-to report.json
test "$(cat stamp)" = 'keep stamp data'
old=$(ostree --repo=repo rev-parse build)
rm stamp
"$client" compose commit build --touch-if-changed stamp
test ! -e stamp && test "$(ostree --repo=repo rev-parse build)" = "$old"
ostree cat --repo=repo build /usr/etc/alcard-custom | grep 'Alcard extension'
ostree cat --repo=repo build /usr/lib/alcard-custom | grep 'Alcard extension'
ostree show --repo=repo --print-metadata-key=test.suite build | grep -q apk-ostree
ostree cat --repo=repo build /usr/lib/apk/db/installed | grep '^P:jq$'
sed 's/"base":"base"/"lock":"build\/packages.lock.json","base":"base"/' treefile.json > locked.json
"$client" compose tree locked.json repo locked
cmp build/packages.lock.json locked/packages.lock.json
python3 - <<'LOCK'
import json
path = "build/packages.lock.json"
lock = json.load(open(path))
assert lock["archives"]["jq"]
lock["archives"]["jq"] = "0" * 64
with open(path, "w") as dest:
    json.dump(lock, dest)
LOCK
if "$client" compose install locked.json repo tampered >failed.log 2>&1; then exit 1; fi
grep -F 'artifact digest differs' failed.log
cp locked/packages.lock.json build/packages.lock.json
"$client" compose extensions treefile.json repo tools extension
test -s extension/extension.lock.json
"$client" compose extensions treefile.json repo tools extension --touch-if-changed extension-stamp
test ! -e extension-stamp
python3 - <<'PYTEST'
import json,pathlib
t=json.loads(pathlib.Path("treefile.json").read_text())
t["extensions"]["sdk"]={"kind":"development","packages":["musl-dev"],"match-base-evr":"musl","architectures":[t["arch"]]}
pathlib.Path("sdk.json").write_text(json.dumps(t))
PYTEST
"$client" compose extensions sdk.json repo sdk sdk
test -s sdk/extension.lock.json && test "$(ls sdk/*.apk | wc -l)" -eq 1

cat > variant.yaml <<'CFG'
include: treefile.json
variables:
  stream: preview
  level: 2
conditional-include:
  - if: ['level >= 2', 'stream == "preview"']
    include:
      add-commit-metadata:
        test.stream: "${stream}"
arch-include:
  aarch64:
    add-commit-metadata:
      test.arch: "aarch64"
  x86_64:
    add-commit-metadata:
      test.arch: "x86_64"
CFG
printf 'arch: %s\n' "$(apk --print-arch)" >>variant.yaml
"$client" compose tree variant.yaml repo variant
ostree --repo=repo show --print-metadata-key=test.stream build | grep -q preview
ostree --repo=repo show --print-metadata-key=test.arch build | grep -q "$(apk --print-arch)"
# Check metadata types, file ownership filtering, package database and account policy.
python3 - <<'PYTEST'
import json, pathlib
base=json.loads(pathlib.Path("treefile.json").read_text())
base["packages"].append("sd-tools")
base["postprocess"]=["mkdir -p /usr/lib/sysusers.d && echo 'u alcard-check 808 Fixture /var/empty' >/usr/lib/sysusers.d/alcard-check.conf"]
base.update({"branch":"controls","container":True,"edition":"2024","opt-usrlocal":"state-overlay","rpmdb":"target","rpmdb-normalize":True,
    "tmp-is-dir":True,"machineid-compat":False,"sysusers":"compose-forced","remove-from-packages":[["jq","^/usr/bin/jq$"]],
    "readonly-executables":True,"repo-metadata":"inline","advisories-metadata":"detached","advisories-file":"feeds.json",
    "check-passwd":{"type":"data","entries":{"root":[0,0]}},"check-groups":{"type":"data","entries":{"root":0}},
    "custom":{"url":"https://example.org/alcard","description":"trial"},"unconfigured-state":"enroll this installation",
    "mutate-os-release":"old","add-commit-metadata":{"test.numbers":[1,2],"test.bool":True},"platform-module":"alpine:3.25"})
feeds=[dict(distroversion="v3.25",reponame=n,archs=[base["arch"]],packages=[]) for n in ["main","community"]]
feeds[0]["packages"].append({"pkg":{"name":"jq","secfixes":{"100.0-r0":["TEST-001"]}}})
pathlib.Path("feeds.json").write_text(json.dumps(feeds))
pathlib.Path("controls.json").write_text(json.dumps(base))
base["check-passwd"]["entries"]["root"]=[1000,1000]
pathlib.Path("bad-account.json").write_text(json.dumps(base))
PYTEST
"$client" compose tree controls.json repo controls
test -d controls/root/tmp && test ! -L controls/root/tmp
test -L controls/root/opt && test -L controls/root/usr/etc/runlevels/boot/alcard-state-overlay
test ! -e controls/root/usr/bin/jq && grep -qx P:jq controls/root/usr/lib/apk/db/installed
test ! -e controls/root/usr/etc/machine-id
grep -q "^alcard-check:[^:]*:808:" controls/root/usr/etc/passwd
grep -q 'enroll this installation' controls/root/usr/lib/apk-ostree/unconfigured-state.json
ostree --repo=repo show --print-metadata-key=test.bool controls | grep -q true
ostree --repo=repo show --print-metadata-key=alcard.apk-repos controls | grep -q main
ostree --repo=repo show --print-detached-metadata-key=alcard.advisories controls | grep -q TEST-001
prior=$(ostree --repo=repo rev-parse controls)
if "$client" compose tree bad-account.json repo rejected; then exit 1; fi
test "$(ostree --repo=repo rev-parse controls)" = "$prior"
# A local archive is created only after a successful compose. Check both modes.
if "$client" compose image treefile.json repo archive-missing missing.tar --initialize-mode=query --format=ociarchive; then exit 1; fi
"$client" compose image variant.yaml repo archive-build image.tar --initialize-mode=if-not-exists --format=ociarchive
skopeo inspect "oci-archive:$work/image.tar" >/dev/null
archive_hash=$(sha256sum image.tar)
if "$client" compose image variant.yaml repo refused-overwrite image.tar --initialize-mode=never --format=ociarchive; then exit 1; fi
test "$archive_hash" = "$(sha256sum image.tar)"
# Both transports must reproduce the signed commit exactly.
python3 - <<'PY'
import base64, pathlib, subprocess
pem = subprocess.check_output(["openssl","genpkey","-algorithm","ed25519"])
def der(*args):
    return subprocess.check_output(["openssl","pkey",*args,"-outform","DER"],input=pem)[-32:]
pub=der("-pubout")
s=pathlib.Path("seed")
s.touch(mode=0o600)
s.write_bytes(base64.b64encode(der()+pub)+b"\n")
pathlib.Path("key.pub").write_bytes(base64.b64encode(pub)+b"\n")
PY
"$client" compose publish repo releases/test build seed
expected=$(ostree rev-parse --repo=repo releases/test)
# Release metadata and the installed version must agree before signing.
ostree --repo=repo commit --tree=ref=base --branch=invalid-release --subject=invalid --add-metadata-string=version=3.25.1-r999
if "$client" compose publish repo releases/test invalid-release seed; then exit 1; fi
test "$expected" = "$(ostree --repo=repo rev-parse releases/test)"

"$client" compose publish repo releases/controls controls seed
ostree --repo=repo show --print-detached-metadata-key=alcard.advisories releases/controls | grep -q TEST-001
mkdir -p auto/finalize.d
cat > auto/finalize.d/01-mark <<'HOOK'
#!/bin/sh
set -eu
test -d "$RPMOSTREE_WORKDIR/finalize.d"
echo hook > usr/lib/hook-result
HOOK
chmod +x auto/finalize.d/01-mark
printf '%%packages --exclude-weakdeps\njq\n-tcpdump\n%%end\n' > auto/packages.ks
python3 - <<'PYTEST'
import json,pathlib
t={"include":"packages.ks","base":"base","ref":"auto","repositories":"/etc/apk/repositories","arch":json.loads(pathlib.Path("treefile.json").read_text())["arch"],
   "automatic-version-prefix":"3.25.1-rc","edition":"2024","container":True}
pathlib.Path("auto/release.json").write_text(json.dumps(t))
PYTEST
"$client" compose tree auto/release.json repo first-auto
tip=$(ostree --repo=repo rev-parse auto)
ostree --repo=repo show --print-metadata-key=version auto | grep -q '3.25.1-rc1'
"$client" compose tree auto/release.json repo repeat-auto --touch-if-changed same-inputs
test ! -e same-inputs && test "$tip" = "$(ostree --repo=repo rev-parse auto)"
echo 'echo changed > usr/lib/hook-result' >> auto/finalize.d/01-mark
"$client" compose tree auto/release.json repo next-auto
ostree --repo=repo show --print-metadata-key=version auto | grep -q '3.25.1-rc2'
ostree --repo=repo cat auto /usr/lib/hook-result | grep -qx changed
for variant in container-encapsulate build-chunked-oci; do
    image="oci:$work/$variant:alcard"
    "$client" compose "$variant" repo releases/test "$image"
    dest="$work/import-$variant"
    ostree init --repo="$dest" --mode=bare
    ostree --repo="$dest" remote add --no-gpg-verify "--sign-verify=ed25519=file:$work/key.pub" trial file:///
    "$helper" container unencapsulate --repo="$dest" --write-ref=imported "ostree-remote-image:trial:$image"
    test "$(ostree rev-parse --repo="$dest" imported)" = "$expected"
    ostree fsck --repo="$dest"
done
python3 - "$work" <<'PYTEST'
import json,pathlib,sys
root=pathlib.Path(sys.argv[1])
t=json.loads((root/"treefile.json").read_text())
del t["base"]
t.update({"branch":"from-image","container-image-reference":f"trial:releases/test@oci:{root}/build-chunked-oci:alcard","image-key":"key.pub","sign-key":"seed"})
(root/"signed-image.json").write_text(json.dumps(t))
PYTEST
"$client" compose tree signed-image.json repo signed-image
ostree --repo=repo sign --verify --keys-file=key.pub from-image
"$client" compose install --offline signed-image.json repo cached-image
python3 - <<'PY'
import json, pathlib
def layers(name):
    p=pathlib.Path(name)
    (desc,)=json.loads((p/"index.json").read_text())["manifests"]
    return json.loads((p/"blobs"/desc["digest"].replace(":","/")).read_text())["layers"]
assert len(layers("container-encapsulate")) == 1
assert len(layers("build-chunked-oci")) > 1
PY
"$client" compose build-chunked-oci --rootfs locked/root --output "oci:$work/rootfs-image:alcard" --sign-commit seed --reference releases/test --max-layers 2 --label org.alcard.test=yes
# Apply a real container build layer, flatten it and sign the resulting tree.
umoci unpack --image "$work/rootfs-image:alcard" customized
root=customized/rootfs
touch "$root/.dockerenv"
mkdir -p "$root/tmp"
cp extension/pv-*.apk "$root/tmp/pv.apk"
chroot "$root" /usr/bin/apk-ostree install --dry-run --disablerepo=main --enablerepo=main --releasever=3.25 --cache-only /tmp/pv.apk
chroot "$root" /usr/bin/apk-ostree install --disablerepo='*' --cache-only /tmp/pv.apk
chroot "$root" /usr/bin/pv --version
rm "$root/.dockerenv" "$root/tmp/pv.apk"
umoci repack --image "$work/rootfs-image:alcard" customized
"$client" compose build-chunked-oci --from "oci:$work/rootfs-image:alcard" --output "oci:$work/repacked:alcard" --reference releases/test --sign-commit seed --format-version=2 --previous-build "oci:$work/build-chunked-oci:alcard" --compare-with-build "oci:$work/rootfs-image:alcard"
"$helper" container unencapsulate --repo="$work/import-build-chunked-oci" --write-ref=repacked "ostree-remote-image:trial:oci:$work/repacked:alcard"
ostree cat --repo="$work/import-build-chunked-oci" repacked /usr/lib/alcard-custom | grep 'Alcard extension'
ostree cat --repo="$work/import-build-chunked-oci" repacked /usr/lib/apk/db/installed | grep -qx P:pv
echo "Verified package lock, extension, signature and native/repacked OCI layouts"
