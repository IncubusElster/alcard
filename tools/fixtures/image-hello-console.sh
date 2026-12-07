#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Installed only in a disposable copy of the final card, after OpenRC default.
set -eu
trap 'result=$?; echo "ALCARD_PROBE_EXIT $result"; sync; poweroff -f' EXIT
test "$(cat /run/openrc/softlevel)" = default
state=/var/lib/alcard/image-probe
step=$(cat "$state" 2>/dev/null || echo 0)
hello_session=${1:-console}
echo "ALCARD_PROBE_STEP $hello_session $step"
atomic=false
[ ! -f /run/ostree-booted ] || atomic=true
ssh_enabled=false
if "$atomic" && [ "$hello_session" != graphics ]; then ssh_enabled=true; fi
if [ "$step" = 0 ]; then
    apk info --exists openssh openssh-server openssh-client-default openssh-sftp-server openssh-server-common-openrc flatpak
    test ! -e /etc/runlevels/default/sshd
    test ! -f /etc/ssh/ssh_host_ed25519_key
    if "$atomic"; then
        apk-ostree cleanup --rollback
        test -d /sysroot/ostree/alcard-factory
        apk info --exists alcard-shell
    fi
    alcard-setupd --needs-hello
    alcard-setupd --arm-firstboot
    password=$(od -An -N18 -tx1 /dev/urandom | tr -d ' \n')
    apply_hello() {
        alcard-setupd --apply <<REQUEST
{"plan":{"schema_version":1,"language":"en","account":{"username":"cardtest","display_name":"VM","doas_enabled":true},"keyboard":{"layouts":["us"]},"session":"$hello_session","timezone":"UTC","ntp_enabled":false,"ssh_enabled":$ssh_enabled},"credentials":{"user_password":"$password","user_confirm":"$password","root_password":"","root_confirm":""}}
REQUEST
    }
    if "$atomic" && [ "$hello_session" = console ]; then
        # Inject a failure after the rebase but before completion, then retry.
        mkdir /run/alcard-hello-reboot
        if apply_hello; then exit 1; fi
        test -f /var/lib/alcard/hello.pending
        test ! -e /var/lib/alcard/hello.complete
        if ! apk-ostree db diff | grep '^alcard-shell .* -> -$'; then
            apk-ostree rebase alcard-base --cache-only --preview
            exit 1
        fi
        before=$(sha256sum /sysroot/boot/loader/uEnv.txt)
        rmdir /run/alcard-hello-reboot
        apply_hello
        test "$before" = "$(sha256sum /sysroot/boot/loader/uEnv.txt)"
        test "$(cat /run/alcard-hello-reboot)" = alcard-base
    else
        apply_hello
        if "$atomic" && [ "$hello_session" = graphics_minimal ]; then
            test "$(cat /run/alcard-hello-reboot)" = alcard-console
        else
            test ! -e /run/alcard-hello-reboot
        fi
    fi
    unset password
    su -s /bin/sh cardtest -c 'echo hello > ~/image-probe'
fi

test "$(cat /var/lib/alcard/hello.complete)" = cardtest
test ! -e /var/lib/alcard/hello.pending
su -s /bin/sh cardtest -c 'test "$(cat ~/image-probe)" = hello'
if "$ssh_enabled" && ! grep -qw 'alcard.boot=fat' /proc/cmdline; then
    rc-service sshd status
    test -L /etc/runlevels/default/sshd
    hostkey=/etc/ssh/ssh_host_ed25519_key.pub
    if [ "$step" = 0 ]; then
        sha256sum "$hostkey" > /var/lib/alcard/image-probe.hostkey
    fi
    sha256sum -c /var/lib/alcard/image-probe.hostkey
    ssh-keygen -lf "$hostkey"
elif ! "$ssh_enabled"; then
    test ! -e /etc/runlevels/default/sshd
    test ! -e /etc/ssh/ssh_host_ed25519_key
fi
if [ "${2:-0}" = 1 ] && ! grep -qw 'alcard.boot=fat' /proc/cmdline; then
    apk info --exists alcard-keys
    grep -Fxq alcard-keys /etc/apk/world
    rsa_keys=$(apk info -L alcard-keys | grep -E '^/?etc/apk/keys/[^/]+[.]rsa[.]pub$')
    for key in $rsa_keys; do
        test -s "/${key#/}"
    done
    test -s /etc/apk-ostree/keys/alcard-rc.pub
    echo ALCARD_RELEASE_KEYS_OK
fi
session=$(cat /etc/alcard/default-session)
if "$atomic"; then
    test "$(cat /usr/lib/alcard/default-session)" = "$session"
fi
case "$session" in
console)
    for name in flatpak alcard-shell alcard-desktop-minimal alcard-desktop-shell alcard-meshterm alcard-camera greetd labwc foot; do
        if apk info --exists "$name"; then exit 1; fi
    done
    echo ALCARD_PRUNED ;;
labwc)
    apk info --exists labwc foot greetd alcard-desktop-minimal
    if apk info --exists alcard-shell || apk info --exists flatpak; then exit 1; fi ;;
alcard-shell)
    apk info --exists alcard-shell alcard-desktop-shell alcard-desktop-minimal
    if ! grep -qw 'alcard.boot=fat' /proc/cmdline; then
        su -s /bin/sh cardtest -c 'flatpak --version && flatpak --user list'
    fi ;;
*) exit 1 ;;
esac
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
    client=$1
    runtime=/run/alcard-image-session
    mkdir -m 700 "$runtime"
    chown cardtest "$runtime"
    debug=0
    if [ "$client" = alcard-shell ]; then debug=client; fi
    su -s /bin/sh cardtest -c "export XDG_RUNTIME_DIR=$runtime WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WAYLAND_DEBUG=$debug; exec /usr/libexec/alcard/start-session" > /tmp/image-session.log 2>&1 &
    launcher=$!
    for i in $(seq 1 60); do
        if pidof "$client" >/dev/null; then
            if [ "$client" != alcard-shell ] || shell_frame; then break; fi
        fi
        if ! kill -0 "$launcher" 2>/dev/null; then break; fi
        sleep 1
    done
    if ! pidof "$client" >/dev/null; then cat /tmp/image-session.log; return 1; fi
    if [ "$client" = alcard-shell ]; then
        shell_frame || { tail -50 /tmp/image-session.log; return 1; }
        echo ALCARD_SHELL_FIRST_FRAME
    fi
    echo "ALCARD_SESSION $client"
    kill -TERM $(pidof labwc)
    wait "$launcher" || :
}
if "$atomic"; then
    if [ "$hello_session" = graphics_minimal ] && [ "$step" = 1 ]; then
        test "$session" = labwc
    elif [ "$hello_session" = graphics ]; then
        test "$session" = alcard-shell
        ostree admin status --is-default | grep -qx default
        headless_session alcard-shell
    else
    case $step in
    0) test "$session" = alcard-shell ;;
    1) test "$session" = console
       if apk info --exists 'apk-ostree>=0.1.0-r9' >/dev/null; then
           if su -s /bin/sh nobody -c 'apk-ostree rebase alcard-console --preview'; then exit 1; fi
           su -s /bin/sh cardtest -c 'apk-ostree rebase alcard-console --preview && apk-ostree rebase alcard-console'
       else
           apk-ostree rebase alcard-console --preview
           apk-ostree rebase alcard-console
       fi ;;
    2) test "$session" = labwc
       headless_session foot
       apk-ostree rebase alcard-shell ;;
    3) test "$session" = alcard-shell
       headless_session alcard-shell
       apk-ostree rollback ;;
    4) test "$session" = labwc ;;
    5) test "$session" = alcard-shell
       grep -qw 'alcard.boot=fat' /proc/cmdline
       test "$(readlink -f /sysroot/ostree/alcard-factory)" = "/sysroot$(awk '$5 == "/" {print $4}' /proc/self/mountinfo)" ;;
    *) exit 1 ;;
    esac
    fi
    if apk info --exists 'apk-ostree>=0.1.0-r10' >/dev/null; then
        report=$(su -s /bin/sh cardtest -c 'apk-ostree status --booted')
        echo "$report" | grep -Fx 'State: idle'
        echo "$report" | grep '^● ostree-image-signed: factory:releases/v5/'
        echo "$report" | grep -E '^[[:space:]]+LayeredPackages: \(none\)$'
        flock /run/apk-ostree.lock su -s /bin/sh cardtest -c 'apk-ostree status --booted' | grep -Fx 'State: busy'
    fi
    apk-ostree status --json
    sed 's/^/ALCARD_ENV /' /sysroot/boot/loader/uEnv.txt
fi
echo "$((step + 1))" > "$state"
