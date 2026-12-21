#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Only injected into a disposable QEMU guest by test-bootctl-vm.py.
set -eu
trap 'rc=$?; echo "BOOTCTL_VM_EXIT $rc"; sync; poweroff -f' EXIT
test -f /run/ostree-booted
mock_mailbox() {
    # QEMU does not implement the CM0 firmware's reboot flag. Exercise
    # the installed mailbox adapter against an explicit, guest-only double.
    mailbox=$(command -v vcmailbox)
    cat >/run/test-mailbox <<'MOCK'
#!/bin/sh
case "$1" in
  0x00038064) echo "$4" >/run/test-flag ;;
  0x00030064) printf '0x1c 0x80000000 0x00030064 0x4 0x80000004 0x%s 0x0\n' "$(cat /run/test-flag)" ;;
  *) exit 1 ;;
esac
MOCK
    chmod 755 /run/test-mailbox
    echo 0 >/run/test-flag
    mount --bind /run/test-mailbox "$mailbox"
}
case " $(cat /proc/cmdline) " in
    *' bootprobe=stage '*)
        apk info --exists alcard-bootctl alcard-board-zero-v5
        adapter=/usr/libexec/apk-ostree/platform-boot
        "$adapter" applicable
        test "$("$adapter" abi-version)" = 3
        test "$("$adapter" transaction-status)" = "$(alcard-bootctl status --json)"
        alcard-bootctl status
        alcard-bootctl stage
        if alcard-bootctl confirm; then exit 1; fi
        mock_mailbox
        alcard-bootctl trial
        test "$(cat /run/test-flag)" = 1
        "$adapter" transaction-status | grep -q '"tryboot_armed":true'
        # A transaction must never disarm the operator's manual trial.
        "$adapter" abort "$(printf '%064d' 0)"
        test "$(cat /run/test-flag)" = 1
        "$adapter" transaction-status | grep -q '"tryboot_armed":true'
        alcard-bootctl cancel
        test "$(cat /run/test-flag)" = 0
        alcard-bootctl trial
        ;;
    *' bootprobe=recovery '*)
        grep -qw alcard.boot=fat /proc/cmdline
        mock_mailbox
        echo 1 >/run/test-flag
        if alcard-bootctl stage; then exit 1; fi
        alcard-bootctl cancel
        test "$(cat /run/test-flag)" = 0
        ;;
    *' bootprobe=fallback '*) if alcard-bootctl confirm; then exit 1; fi ;;
    *' bootprobe=confirm '*) alcard-bootctl confirm; alcard-bootctl confirm ;;
    *' bootprobe=default '*) alcard-bootctl status --json | grep '"active":"a"' ;;
    *) exit 1 ;;
esac
