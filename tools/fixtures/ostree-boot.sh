#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Injected only into the disposable QEMU sysroot after OpenRC default.
set -eu
umask 077
finish() {
    result=$?
    set +e
    if [ "$result" != 0 ]; then
        cat /var/log/alcard-growroot.log /proc/swaps
        findmnt -o TARGET,FSROOT,FSTYPE,MAJ:MIN,OPTIONS -M /var
        findmnt -o TARGET,FSROOT,FSTYPE,MAJ:MIN,OPTIONS -M /sysroot
    fi
    echo "Alcard VM probe exit $result"
    sync
    poweroff -f
}
trap finish EXIT
test "$(cat /run/openrc/softlevel)" = default
test -f /run/ostree-booted
rc-service dbus status
rc-service networkmanager status
grep -Eq '^[a-f0-9]{32}$' /etc/machine-id
. /etc/os-release
deployment=$(awk '$5 == "/" {print $4}' /proc/self/mountinfo)
sha=${deployment##*/}
test -d "/sysroot$deployment"
grep -Eq ' /usr ro[, ]' /proc/self/mountinfo
grep -Eq ' /etc rw[, ].* - overlay ' /proc/self/mountinfo
state=/var/lib/ostree-boot-test
history=/var/alcard-boot-test
home=/home/alcardci
profile=alcard-ostree-test
rc-service alcard-growroot status
rc-service alcard-swap status
grep -qx state=complete /var/lib/alcard/growroot/status
grep -qx partuuid=abc01234-02 /var/lib/alcard/growroot/status
swap=/var/alcard.swap
test "$(stat -c '%u:%a:%h:%s' "$swap")" = 0:600:1:4294967296
test ! -e /alcard.swap
test ! -e /sysroot/alcard.swap
test "$(blkid -p -s LABEL -o value "$swap")" = ALCARDSWAP
# Also exercise a second start while this very swapfile is active.
/usr/libexec/alcard/swapfile start
awk -v file="$swap" 'NR == 2 && $1 == file && $3 > 4194200 { ok=1 } END { exit !(ok && NR == 2) }' /proc/swaps
rootdev=/dev/mmcblk0p2
blocks=$(dumpe2fs -h "$rootdev" 2>/dev/null | awk '/^Block count:/ {print $3}')
test "$blocks" = "$(($(blockdev --getsz "$rootdev") / 8))"
swap_id="$(stat -c %i "$swap") $(blkid -p -s UUID -o value "$swap")"
if ! test -e "$history"; then
    mkdir -m 700 "$state"
    echo "$swap_id" > "$state/swap-id"
    alcard-setupd --needs-hello
    alcard-setupd --arm-firstboot
    # Disposable credential exists only in guest memory and setupd's stdin.
    password=$(od -An -N18 -tx1 /dev/urandom | tr -d ' \n')
    alcard-setupd --apply <<REQUEST
{"plan":{"schema_version":1,"language":"es","account":{"username":"alcardci","display_name":"Alcard Test","doas_enabled":true},"keyboard":{"layouts":["us","es"]},"session":"graphics_minimal","timezone":"America/Montevideo","ntp_enabled":true},"credentials":{"user_password":"$password","user_confirm":"$password","root_password":"","root_confirm":""}}
REQUEST
    unset password
    su -s /bin/sh alcardci -c 'umask 077; cp /etc/machine-id ~/ostree-boot-test'
    nmcli connection add type ethernet con-name "$profile" ifname eth0 \
        connection.autoconnect no ipv4.method manual ipv4.addresses 192.0.2.20/24
    nmcli -g connection.uuid connection show "$profile" > "$state/profile-uuid"
    sha256sum /etc/passwd /etc/shadow /etc/group /etc/doas.d/alcard.conf \
        /etc/polkit-1/rules.d/49-alcard-admin.rules /etc/profile.d/alcard-locale.sh \
        /etc/alcard-keyboards /etc/alcard/keyboard-xkb.env /etc/keymap/alcard.bmap.gz \
        /etc/conf.d/loadkmap /etc/localtime /etc/timezone /etc/alcard/default-session \
        /var/lib/alcard/hello.complete > "$state/config.sha256"
fi
if alcard-setupd --needs-hello; then exit 1; else test "$?" = 1; fi
test "$(cat /var/lib/alcard/hello.complete)" = alcardci
test ! -e /var/lib/alcard/hello.pending
test "$(cat /etc/alcard/default-session)" = labwc
test "$(cat /etc/alcard-keyboards)" = us,es
test "$(cat /etc/timezone)" = America/Montevideo
test "$(stat -c %u:%a /etc/doas.d/alcard.conf)" = 0:600
test "$(stat -c %U:%a "$home/ostree-boot-test")" = alcardci:600
cmp /etc/machine-id "$home/ostree-boot-test"
sha256sum -c "$state/config.sha256" >/dev/null
id -nG alcardci | grep -qw alcard-cap
doas -C /etc/doas.d/alcard.conf
nmcli connection reload
uuid=$(cat "$state/profile-uuid")
test "$(nmcli -g connection.id connection show "$uuid")" = "$profile"
test "$(nmcli -g ipv4.addresses connection show "$uuid")" = 192.0.2.20/24
test "$(stat -c %u:%a /etc/NetworkManager/system-connections/"$profile".nmconnection)" = 0:600
# Read through the installed client as the ordinary Hello user.
client_status=$(su -s /bin/sh alcardci -c 'apk-ostree status --json')
echo "ALCARD_STATUS $client_status"
su -s /bin/sh alcardci -c 'apk-ostree status'
default=$(ostree admin status --is-default)
if test "$default" = not-default; then
    nmcli connection modify "$uuid" ipv4.dns 192.0.2.53
fi
if test -s "$history"; then
    test "$(nmcli -g ipv4.dns connection show "$uuid")" = 192.0.2.53
fi
echo "$VERSION_ID ${sha%.*} $default" >> "$history"
test "$(cat "$state/swap-id")" = "$swap_id"
boot_hash=$(sha256sum /dev/mmcblk0p1)
echo "ALCARD_STORAGE $(blkid -p -s UUID -o value "$rootdev") ${boot_hash%% *}"
sed 's/^/ALCARD_HISTORY /' "$history"
