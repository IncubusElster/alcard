#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by the isolated KVM guest only.
api() {
    op=$1
    shift
    dbus-send --system --print-reply --dest=org.alcard.ApkOstree1 /org/alcard/ApkOstree1 "org.alcard.ApkOstree1.$op" "$@"
}
extra() {
    case "$1" in
    0)
        apk-ostree status -J '$.deployments[?@.booted == true].version' | grep 'rc2'
        dbus-send --system --print-reply --dest=org.alcard.ApkOstree1 /org/alcard/ApkOstree1 org.freedesktop.DBus.Introspectable.Introspect | grep -q 'signal name="Finished"'
        api Moo boolean:false | grep -q Moo
        api RegisterClient string:alcard-test
        api Query array:string:boot-config,0,--json | grep -q kernel_image
        api Status | grep -q 'schema_version'
        api Query array:string:history,--json | grep -q boot_id
        if su -s /bin/sh nobody -c 'dbus-send --system --print-reply --dest=org.alcard.ApkOstree1 /org/alcard/ApkOstree1 org.alcard.ApkOstree1.Start array:string:rollback'; then exit 1; fi
        # Substitute a different, correctly signed commit at the requested digest.
        # Signature checks alone cannot establish the identity of a local object.
        (
            set -eu
            src=/var/check-source
            dst=/var/check-destination
            mkdir /var/check-tree
            ostree --repo="$src" init --mode=archive
            ostree --repo="$dst" init --mode=bare
            ostree --repo="$dst" remote add --no-gpg-verify --sign-verify=ed25519=file:/etc/apk-ostree/keys/trial.pub probe "file://$src"
            signed() {
                ostree --repo="$src" commit -b "$1" -s "$1" --tree=dir=/var/check-tree --sign-type=ed25519 --sign-from-file=/var/test-secret
            }
            object() {
                printf '%s/objects/%.2s/%s.commit' "$src" "$1" "$(echo "$1" | cut -c3-)"
            }
            good=$(object "$(signed original)")
            alt=$(object "$(signed other)")
            for suffix in '' meta; do
                mv "$good$suffix" "$good$suffix.saved"
                cp "$alt$suffix" "$good$suffix"
            done
            helper=/usr/libexec/apk-ostree/container
            if "$helper" pull-progress "$dst" probe original commit; then exit 1; fi
            for suffix in '' meta; do mv "$good$suffix.saved" "$good$suffix"; done
            "$helper" pull-progress "$dst" probe original commit
            ostree --repo="$dst" fsck
            echo VERIFIED_LOCAL_PROGRESS
        )
        current=$(default_commit)
        mkfifo /var/probe.apk
        id=$(api Start array:string:install,/var/probe.apk | sed -n 's/.*string "\([^"]*\)"/\1/p')
        test -n "$id"
        api Progress | grep -F "$id"
        for n in $(seq 1 50); do
            api Status | grep -Fq "$id" && break
            sleep .1
        done
        api Status | grep -Fq "$id"
        apk-ostree status --json | grep -Fq "$id"
        if api Start array:string:cleanup; then exit 1; fi
        api Cancel "string:$id"
        for n in $(seq 1 30); do
            api Progress | grep -q '"exit":143' && break
            sleep 0.1
        done
        api Progress | grep -q '"exit":143'
        apk-ostree install /var/probe.apk </dev/null &
        child=$!
        for n in $(seq 1 40); do
            grep -q "WRITE $child " /proc/locks && break
            sleep 0.05
        done
        grep -q "WRITE $child " /proc/locks
        apk-ostree cancel
        if wait "$child"; then exit 1; fi
        api ProgressFor "string:$id" | grep '"exit":143'
        rm /var/probe.apk
        id=$(api Start array:string:upgrade,--check | sed -n 's/.*string "\([^"]*\)"/\1/p')
        for n in $(seq 1 100); do
            api ProgressFor "string:$id" >/run/test-progress
            grep -Eq '"exit":[0-9]+' /run/test-progress && break
            sleep .1
        done
        cat /run/test-progress
        grep -Eq '"exit":(0|77)' /run/test-progress
        grep -q '"objects_requested":' /run/test-progress
        grep -q '"verified":true' /run/test-progress
        test "$(default_commit)" = "$current"
        ;;
    1)
        # A submitted deployment must leave the current /usr unchanged. Apply and
        # reset its package additions on the live mount before the first reboot.
        apk-ostree deploy --register-driver=acceptance
        if apk-ostree upgrade; then exit 1; fi
        apk-ostree upgrade --bypass-driver --cache-only
        apk-ostree repos list --json | grep -q /var/test-tag
        apk-ostree repos disable /var/test-tag
        apk-ostree repos list --json | grep -q '"enabled":false'
        apk-ostree repos enable /var/test-tag
        wrapper=/usr/libexec/apk-ostree/wrappers/apk
        before_apk=$(sha256sum /etc/apk/world /lib/apk/db/installed)
        for action in add del upgrade fix convdb; do
            if "$wrapper" --no-cache "$action" --root / --simulate jq 2>/run/apk-guard-error; then exit 1; fi
            grep -F 'booted Atomic deployment' /run/apk-guard-error
        done
        "$wrapper" info --exists apk-tools
        apkroot=$(mktemp -d)
        "$wrapper" -qp"$apkroot" --no-network --initdb add
        test -f "$apkroot/etc/apk/world"
        if "$wrapper" --root "$apkroot" --root / add --simulate jq 2>/run/apk-guard-error; then exit 1; fi
        grep -F 'booted Atomic deployment' /run/apk-guard-error
        test "$(sha256sum /etc/apk/world /lib/apk/db/installed)" = "$before_apk"
        apk-ostree apply-live
        jq -en true
        apk-ostree apply-live --reset
        hash -r
        findmnt -no SOURCE --mountpoint /usr
        test ! -e /usr/bin/jq
        apk-ostree uninstall pv --download-only
        before=$(default_commit)
        apk-ostree uninstall pv --dry-run | grep '^pv .* -> -$'
        test "$(default_commit)" = "$before"
        apk-ostree uninstall pv --cache-only
        apk-ostree apply-live --target="$(default_commit)"
        jq -en true
        test ! -e /usr/bin/pv
        apk-ostree apply-live --reset
        test ! -e /usr/bin/jq
        apk-ostree install --cache-only /var/test-apks/"$(apk --print-arch)"/pv-*.apk
        ;;
    2)
        apk-ostree search --cache-only jq --json | jq -e 'any(.[]; .name == "jq")'
        api DownloadPackages array:string:jq string: >/dev/null
        # Use a second actual OSTree sysroot while the original is running.
        target=/var/test-offline
        mkdir "$target"
        ostree admin init-fs --modern "$target"
        tr="$target/ostree/repo"
        ostree --repo="$tr" config set sysroot.bootloader uboot
        mkdir -p "$target/boot/loader.0"
        ln -s loader.0 "$target/boot/loader"
        touch "$target/boot/loader/uEnv.txt"
        ostree admin --sysroot="$target" os-init alcard
        ostree --repo="$tr" pull-local /var/test-channel releases/v5
        ostree admin --sysroot="$target" deploy --os=alcard --karg=rootflags=rw --karg=alcard.version=3.24.4-rc2 releases/v5
        main_before=$(default_commit)
        apk-ostree --sysroot="$target" install --cache-only /var/test-apks/"$(apk --print-arch)"/pv-*.apk
        apk-ostree db --sysroot="$target" list default pv | grep '^pv '
        apk-ostree --sysroot="$target" rollback
        apk-ostree --sysroot="$target" db list default --json | jq -e 'has("pv") | not'
        test "$(default_commit)" = "$main_before"
        branch=v$(cut -d. -f1,2 /etc/alpine-release)
        arch=$(apk --print-arch)
        printf '[{"distroversion":"%s","reponame":"main","archs":["%s"],"packages":[{"pkg":{"name":"jq","secfixes":{"999-r0":["TEST-UNFIXED"],"0.1-r0":["TEST-ALREADY-FIXED"]}}}]},{"distroversion":"%s","reponame":"community","archs":["%s"],"packages":[]}]' "$branch" "$arch" "$branch" "$arch" >"/var/cache/apk-ostree/$branch-secdb.json"
        apk-ostree db advisories booted --json | jq -e '[.fixes[].advisories[]] == ["TEST-UNFIXED"]'
        test "$(cat /etc/alcard-vendor)" = rc1
        echo local > /etc/alcard-vendor-edited
        apk-ostree history --all --json | jq -e 'length == 4'
        apk-ostree kargs --append=alcard.test=reserve '--append=alcard.caption="two kernels"' --lock-finalization
        if apk-ostree finalize-deployment 0000000000000000000000000000000000000000000000000000000000000000; then exit 1; fi
        pending=$(apk-ostree status --json | jq -r '.prepared.commit')
        apk-ostree finalize-deployment "$pending"
        apk-ostree kargs | grep -q 'alcard.test=reserve'
        ;;
    3)
        test "$(cat /etc/alcard-vendor)" = rc2
        test "$(cat /etc/alcard-vendor-edited)" = local
        grep -qw alcard.test=reserve /proc/cmdline
        grep -Fq 'alcard.caption="two kernels"' /proc/cmdline
        ;;
    4)
        apk-ostree usroverlay --transient --verbose
        if touch /usr/alcard-transient-test; then exit 1; fi
        test "$(cat /etc/alcard-vendor)" = rc1
        test "$(cat /etc/alcard-vendor-edited)" = local
        ;;
    5)
        # Switching to a chunked container verifies the embedded signature and
        # then goes through the same OSTree transaction as the native channel.
        image=oci:/var/test-oci:alcard
        apk-ostree compose build-chunked-oci /var/test-channel releases/v5 "$image"
        apk-ostree rebase "trial:releases/v5@$image"
        test "$(default_commit)" = "$(ostree --repo=/var/test-channel rev-parse releases/v5)"
        ;;
    6)
        apk-ostree upgrade --cache-only --unchanged-exit-77 && exit 1
        test "$?" -eq 77
        echo early-boot-config > /etc/alcard-early-test
        apk-ostree initramfs --enable --arg=-C --arg=gzip
        apk-ostree initramfs-etc --track /etc/alcard-early-test
        apk-ostree initramfs-etc | grep -q /etc/alcard-early-test
        ramdisk=$(sed -n 's/^ramdisk_image=//p' /sysroot/boot/loader/uEnv.txt)
        grep -aq early-boot-config "/sysroot$ramdisk"
        apk-ostree usroverlay
        echo transient > /usr/alcard-overlay-test
        ;;
    7)
        test ! -e /usr/alcard-overlay-test
        apk-ostree reset --initramfs
        current=$(default_commit)
        if apk-ostree install jq; then exit 1; fi
        if apk-ostree install --allow-inactive 'jq<0'; then exit 1; fi
        test "$(default_commit)" = "$current"
        echo '@old /var/test-tag' >>/etc/apk/repositories
        apk-ostree override replace --experimental --freeze --from repo=old jq
        apk-ostree db list default jq | grep '^jq 1.7.1'
        apk-ostree override reset jq
        apk-ostree override replace /var/test-replace/jq-*.apk
        apk-ostree db diff | grep '^jq '
        apk-ostree status --verbose --json | jq -e '.deployments[] | select(.default) | .requests.replacements.jq | startswith("file:")'
        apk-ostree override reset jq
        apk-ostree install --allow-inactive jq
        apk-ostree install --idempotent --unchanged-exit-77 jq && exit 1
        test "$?" -eq 77
        ip link set lo up
        reg=/var/test-registry
        certs=/etc/containers/certs.d/127.0.0.1:5443
        mkdir -p "$certs"
        cp "$reg/ca.crt" "$certs/ca.crt"
        "$reg/registry" serve "$reg/registry.yml" >"$reg/log" 2>&1 &
        server=$!
        for n in $(seq 1 50); do curl -fsS --cacert "$reg/ca.crt" https://127.0.0.1:5443/v2/ && break; sleep .1; done
        registry=registry:127.0.0.1:5443/alcard/test:trial
        skopeo copy oci:/var/test-oci:alcard docker://127.0.0.1:5443/alcard/test:trial
        apk-ostree rebase "trial:releases/v5@$registry"
        echo '{"countme_url":"https://127.0.0.1:5443/v2/"}' >/etc/apk-ostree/automatic.json
        CURL_CA_BUNDLE="$reg/ca.crt" apk-ostree countme
        jq -e '.[0] == .[1]' /var/lib/apk-ostree/countme.json
        # A new signed channel head drops jq from the base. Re-resolve the
        # retained request through OCI and reboot into the new package set.
        apk-ostree compose publish /var/test-channel releases/v5 alcard/v5/1 /var/test-secret
        apk-ostree compose build-chunked-oci /var/test-channel releases/v5 oci:/var/test-oci:alcard
        skopeo copy oci:/var/test-oci:alcard docker://127.0.0.1:5443/alcard/test:trial
        apk-ostree upgrade --download-only
        kill "$server"
        wait "$server" || :
        CURL_CA_BUNDLE="$reg/ca.crt" apk-ostree countme
        echo '{}' >/etc/apk-ostree/automatic.json
        apk-ostree upgrade --cache-only
        ;;
    8)
        /etc/init.d/alcard-state-overlay start
        echo shared > /usr/local/state-test
        echo shared > /usr/lib/opt/state-test
        jq -en true
        apk-ostree status --verbose --booted --json | jq -e '.deployments[0] | (.origin | contains("@registry:")) and (.requests.packages.jq == "jq")'
        test "$(cat /etc/alcard-vendor)" = rc1
        apk-ostree rollback
        ;;
    9)
        /etc/init.d/alcard-state-overlay start
        test "$(cat /usr/local/state-test)" = shared && test "$(cat /usr/lib/opt/state-test)" = shared
        jq -en true
        test "$(cat /etc/alcard-vendor)" = rc2
        printf '{"packages":["jq","%s"]}\n' /var/test-apks/"$(apk --print-arch)"/pv-*.apk >/etc/apk-ostree/packages.json
        apk-ostree deploy --ex-cliwrap=true
        sha=$(default_commit)
        ostree --repo=/sysroot/ostree/repo cat "$sha" /usr/etc/profile.d/apk-ostree.sh | grep -q wrappers
        apk-ostree deploy --ex-cliwrap=false
        apk-ostree ex rebuild
        apk-ostree db list default pv | grep '^pv '
        apk-ostree uninstall --all
        apk-ostree db list default --json | jq -e 'has("pv") | not'
        echo '{"idle_exit_seconds":1}' >/etc/apk-ostree/automatic.json
        api Status >/dev/null
        check_owner() {
            dbus-send --system --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner string:org.alcard.ApkOstree1
        }
        for n in $(seq 1 8); do check_owner | grep -q 'boolean false' && break; sleep 1; done
        check_owner | grep -q 'boolean false'
        api Status | grep -q schema_version
        ;;
    10)
        apk-ostree usroverlay --hotfix
        echo persistent > /usr/alcard-hotfix-test
        ;;
    11)
        test "$(cat /usr/alcard-hotfix-test)" = persistent
        backup=$(sed -n 's/^bootargs2=.* ostree=\([^ ]*\).*/\1/p' /sysroot/boot/loader/uEnv.txt)
        test -n "$backup" && test ! -e "/sysroot$backup/usr/alcard-hotfix-test"
        apk-ostree rebase --skip-purge trial:releases/v5
        ;;
    12)
        apk-ostree compose publish /var/test-channel releases/v5 alcard/v5/0 /var/test-secret
        # An explicit stage lets us record the expected layered checksum.
        # A dry scheduling pass must preserve the current boot selection.
        echo '{"policy":"stage"}' >/etc/apk-ostree/automatic.json
        sh /etc/periodic/daily/apk-ostree
        apk-ostree status --jsonpath '$.prepared.locked' | grep -q false
        apk-ostree cancel
        echo '{"policy":"apply"}' >/etc/apk-ostree/automatic.json
        echo 13 > /var/test-step
        sync
        trap - EXIT
        echo ALCARD_TRANSACTION_OK
        sh /etc/periodic/daily/apk-ostree
        exit 0
        ;;
    13)
        test ! -e /var/lib/apk-ostree/prepared.json
        test "$(cat /etc/alcard-vendor)" = rc2
        echo '{"policy":"none"}' >/etc/apk-ostree/automatic.json
        ;;
    esac
}
