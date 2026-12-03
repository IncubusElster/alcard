# SPDX-License-Identifier: GPL-3.0-or-later
"""Guest assertions for a real interrupted HTTPS transfer in the disposable QEMU SD."""
import errno
import json
import os
from pathlib import Path
import pty
import re
import subprocess
import sys


def disconnect():
    # The CLI reports live byte counts on a terminal. Ignore metadata transfers.
    product = Path("/sys/class/net/usb0/device/../product").read_text().strip()
    if "QEMU" not in product:
        raise RuntimeError(f"Expected the QEMU Ethernet adapter, found {product}")
    master, slave = pty.openpty()
    with open("transfer.log", "wb") as log, os.fdopen(master, "rb") as output:
        with os.fdopen(slave, "wb") as terminal:
            child = subprocess.Popen(["su", "-s", "/bin/sh", "cardtest", "-c", "apk-ostree upgrade"],
                                     stdout=terminal, stderr=terminal)
        content = cut = False
        while True:
            try:
                line = output.readline()
            except OSError as e:
                if e.errno != errno.EIO:
                    raise
                break
            if not line:
                break
            log.write(line)
            sys.stdout.buffer.write(line)
            sys.stdout.buffer.flush()
            if line.strip() == b"Downloading system content":
                content = True
            count = re.fullmatch(rb"Downloaded ([0-9]+) bytes", line.strip())
            if content and not cut and count and int(count[1]) >= 32768:
                subprocess.run(["nmcli", "device", "disconnect", "usb0"], check=True)
                cut = True
                print("ALCARD_CONTENT_DISCONNECTED", int(count[1]), flush=True)
        rc = child.wait()
    if not cut or rc == 0 or b"OSTree download failed" not in Path("transfer.log").read_bytes():
        raise RuntimeError(f"Expected an interrupted content pull, disconnected={cut}, exit={rc}")
    if subprocess.check_output(["ip", "-4", "route", "show", "default"]).strip():
        raise RuntimeError("Guest still has a default route")


def one(rows, field):
    item, = (d for d in rows if d[field])
    return item


def status(phase):
    before = json.loads(Path("before.json").read_text())
    current = json.loads(subprocess.check_output(["apk-ostree", "status", "--json"]))
    rows = current["deployments"]
    old = one(before["deployments"], "booted")
    booted, default = one(rows, "booted"), one(rows, "default")
    factory = one(rows, "factory_recovery")
    assert factory["checksum"] == one(before["deployments"], "factory_recovery")["checksum"] and factory["pinned"]
    assert current["state"] == "idle"
    if phase == "baseline":
        assert old["version"] == sys.argv[2] and old["origin"] == "retry-probe:releases/v5/alcard-shell"
        assert old["base_signature_verified"] and old["default"]
    elif phase == "unchanged":
        assert not current["reboot_required"] and rows == before["deployments"]
    else:
        head = Path("head").read_text().strip()
        assert head != old["checksum"]
        old_first = phase in ("rollback-pending", "rolled-back")
        old_booted = phase in ("staged", "rolled-back")
        assert default["checksum"] == (old["checksum"] if old_first else head)
        assert booted["checksum"] == (old["checksum"] if old_booted else head)
        reserve, = (d for d in rows if d["menu_entry"] == 1)
        assert reserve["checksum"] == (head if old_first else old["checksum"])
        for deploy in (default, reserve):
            assert deploy["origin"] == old["origin"] and deploy["base_signature_verified"]
            assert deploy["requested-packages"] == old["requested-packages"]
        assert current["reboot_required"] == (old_first != old_booted)
    print("ALCARD_UPGRADE_STATE", phase, booted["version"], default["version"], default["checksum"])


if __name__ == "__main__":
    if sys.argv[1] == "disconnect":
        disconnect()
    else:
        status(sys.argv[1])
