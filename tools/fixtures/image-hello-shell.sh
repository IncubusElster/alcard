#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Installed only in a disposable copy of the final card, after OpenRC default.
set -eu
trap 'result=$?; echo "ALCARD_PROBE_EXIT $result"; sync; poweroff' EXIT
test "$(cat /run/openrc/softlevel)" = default
state=/var/lib/alcard/image-probe
step=$(cat "$state" 2>/dev/null || echo 0)
test -f /run/ostree-booted
echo "ALCARD_PROBE_STEP $step"
if [ "$step" = 0 ]; then
    apk --no-network --repositories-file /dev/null info --exists openssh openssh-server openssh-client-default openssh-sftp-server openssh-server-common-openrc flatpak
    test ! -e /etc/runlevels/default/sshd
    test ! -f /etc/ssh/ssh_host_ed25519_key
    test -d /sysroot/ostree/alcard-factory
    apk --no-network --repositories-file /dev/null info --exists alcard-shell
    if apk --no-network --repositories-file /dev/null info --exists alcard-desktop-minimal; then exit 1; fi
    alcard-setupd --needs-hello
    alcard-setupd --arm-firstboot
    password=$(od -An -N18 -tx1 /dev/urandom | tr -d ' \n')
    apply_hello() {
        alcard-setupd --apply <<REQUEST
{"plan":{"schema_version":1,"language":"en","account":{"username":"cardtest","display_name":"VM","doas_enabled":true},"keyboard":{"layouts":["us"]},"session":"graphics","timezone":"UTC","ntp_enabled":false,"ssh_enabled":false},"credentials":{"user_password":"$password","user_confirm":"$password","root_password":"","root_confirm":""}}
REQUEST
    }
    # Interrupt after account creation by making a configuration write fail.
    test ! -d /etc/alcard-keyboards
    if [ -e /etc/alcard-keyboards ]; then mv /etc/alcard-keyboards /tmp/keyboards.before; fi
    mkdir /etc/alcard-keyboards
    if apply_hello; then exit 1; fi
    test -f /var/lib/alcard/hello.pending
    test ! -e /var/lib/alcard/hello.complete
    uid=$(id -u cardtest)
    su -s /bin/sh cardtest -c 'echo hello > ~/image-probe'
    rmdir /etc/alcard-keyboards
    if [ -e /tmp/keyboards.before ]; then mv /tmp/keyboards.before /etc/alcard-keyboards; fi
    before=$(sha256sum /sysroot/boot/loader/uEnv.txt)
    apply_hello
    test "$before" = "$(sha256sum /sysroot/boot/loader/uEnv.txt)"
    test "$uid" = "$(id -u cardtest)"
    echo ALCARD_HELLO_RETRY_OK
    unset password
    if [ -f /usr/lib/apk-ostree/target.json ]; then
        # Enrollment validates local trust and changes configuration offline.
        apk-ostree target --json >/tmp/target.json
        apk-ostree status --json >/tmp/atomic-status.json
        python3 - <<'TARGET'
import json
from pathlib import Path
target = json.loads(Path("/tmp/target.json").read_text())
status = json.loads(Path("/tmp/atomic-status.json").read_text())
default = Path("/usr/lib/apk-ostree/default-channel").read_text().strip()
assert status["target"] == target and default in target["channels"]
assert set(target["channels"]) == {"stable", "dev", "3.25"}
assert status["channel"] is None
TARGET
        apk --no-network --repositories-file /dev/null info --exists "$(apk-ostree target board)"
        alcard-enroll-rc >/tmp/enroll.log 2>&1 || { cat /tmp/enroll.log; exit 1; }
        cat /tmp/enroll.log
        if grep -qE 'WARNING: (updating|opening)|DNS:' /tmp/enroll.log; then exit 1; fi
        conf=/etc/ostree/remotes.d/$(apk-ostree target remote).conf
        sha256sum /etc/apk/repositories "$conf" >/tmp/enrolled.sha256
        alcard-enroll-rc
        sha256sum -c /tmp/enrolled.sha256
        test "$(ostree remote show-url "$(apk-ostree target remote)")" = "$(apk-ostree target history_url)"
        test "$(grep -Fxc "$(apk-ostree target apk_url)" /etc/apk/repositories)" = 1
        echo ALCARD_OFFLINE_ENROLLMENT_OK
    fi
fi

test "$(cat /var/lib/alcard/hello.complete)" = cardtest
test ! -e /var/lib/alcard/hello.pending
su -s /bin/sh cardtest -c 'test "$(cat ~/image-probe)" = hello'
test ! -e /etc/runlevels/default/sshd
test ! -e /etc/ssh/ssh_host_ed25519_key
if [ "${1:-0}" = 1 ] && ! grep -qw 'alcard.boot=fat' /proc/cmdline; then
    apk --no-network --repositories-file /dev/null info --exists alcard-keys
    grep -Fxq alcard-keys /etc/apk/world
    rsa_keys=$(apk --no-network --repositories-file /dev/null info -L alcard-keys | grep -E '^/?etc/apk/keys/[^/]+[.]rsa[.]pub$')
    for key in $rsa_keys; do
        test -s "/${key#/}"
    done
    test -s /etc/apk-ostree/keys/alcard-rc.pub
    echo ALCARD_RELEASE_KEYS_OK
fi
test "$(cat /usr/lib/alcard/default-session)" = alcard-shell
apk --no-network --repositories-file /dev/null info --exists alcard-shell alcard-desktop-shell alcard-meshterm alcard-camera
if ! grep -qw 'alcard.boot=fat' /proc/cmdline; then
    su -s /bin/sh cardtest -c 'flatpak --version && flatpak --user list'
fi
# Exercise the selected login target with a headless Wayland output under the
# provisioned user. The real Cardputer display and PAM VT login are separate.
shell_frame() {
    awk '
        /\[rs\].*set_app_id.*"alcard-shell"/ { shell = 1 }
        shell && /\[rs\].*wl_surface@[0-9]+[.]attach\(wl_buffer@/ {
            match($0, /wl_surface@[0-9]+/)
            surface = substr($0, RSTART, RLENGTH)
        }
        surface && /\[rs\]/ && index($0, surface ".commit()") { frame = 1 }
        END { exit !frame }
    ' /tmp/image-session.log
}
headless_session() {
    runtime=/run/alcard-image-session
    mkdir -m 700 "$runtime"
    chown cardtest "$runtime"
    su -s /bin/sh cardtest -c "export XDG_RUNTIME_DIR=$runtime WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WAYLAND_DEBUG=client; exec /usr/libexec/alcard/start-session" > /tmp/image-session.log 2>&1 &
    launcher=$!
    for i in $(seq 1 60); do
        if pidof alcard-shell >/dev/null && shell_frame; then break; fi
        if ! kill -0 "$launcher" 2>/dev/null; then break; fi
        sleep 1
    done
    shell_frame || { tail -50 /tmp/image-session.log; return 1; }
    echo ALCARD_SHELL_FIRST_FRAME
    kill -TERM $(pidof labwc)
    wait "$launcher" || :
}
case "$step" in
    0) ostree admin status --is-default | grep -qx default
       su -s /bin/sh cardtest -c 'apk-ostree status --booted' | grep -Fx 'State: idle'
       flock /run/apk-ostree.lock su -s /bin/sh cardtest -c 'apk-ostree status --booted' | grep -Fx 'State: busy' ;;
    1) grep -qw "alcard.version=$2" /proc/cmdline ;;
    2) grep -qw 'alcard.boot=fat' /proc/cmdline
       test "$(readlink -f /sysroot/ostree/alcard-factory)" = "/sysroot$(awk '$5 == "/" {print $4}' /proc/self/mountinfo)" ;;
    *) exit 1 ;;
esac
if [ "$step" = 0 ]; then
    mv /etc/alcard/default-session /etc/alcard/default-session.probe
    printf 'console\n' > /etc/alcard/default-session
fi
headless_session
if [ "$step" = 0 ]; then mv -f /etc/alcard/default-session.probe /etc/alcard/default-session; fi
apk-ostree status --json
echo "$((step + 1))" > "$state"
