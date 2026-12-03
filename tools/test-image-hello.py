#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise Hello or release-channel enrollment on a disposable v5 card in aarch64 QEMU."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import shutil
import subprocess
import time


def load_deep():
    path = Path(__file__).with_name("verify-image-deep-zero.py")
    spec = importlib.util.spec_from_file_location("alcard_verify_image", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def release_version(value):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+-(rc|r)[1-9][0-9]*", value):
        raise argparse.ArgumentTypeError("expected an Alcard version such as 3.24.4-rc5")
    return value


def test(image, work, session, enroll_rc=False, interrupt_from=None):
    deep = load_deep()
    _, parts = deep.get_partitions(image)
    identity = json.loads(image.with_suffix(".json").read_text())["identity"]
    atomic = identity.get("edition") == "atomic"
    if (enroll_rc or interrupt_from) and not atomic:
        raise ValueError("Release-channel probes require an Atomic image")
    ext4 = work / "root.ext4"
    deep.extract_partition(image, *parts[1], ext4)
    fs = deep.Ext4(ext4)
    if not atomic and session != "console":
        raise ValueError("This classic image probe exercises Hello Console")
    dest = "/etc"
    deployment = ""
    if atomic:
        deployment = "/ostree/deploy/alcard/deploy/" + identity["deployments"][0]["commit"] + ".0"
        dest = "/ostree/deploy/alcard/var/lib/alcard-etc/upper"
    inittab = work / "inittab"
    expect_keys = int("alcard-keys" in identity["packages"])
    probe_args = f"{session} {expect_keys}"
    if enroll_rc or interrupt_from:
        probe_args = str(int(time.time()))
        if interrupt_from:
            probe_args += f" {interrupt_from}"
    inittab.write_text(fs.text(deployment + "/etc/inittab") +
                       f"\n::wait:/bin/sh /etc/alcard-image-probe {probe_args}\n")
    tools = Path(__file__).resolve().parent
    fixture = tools / "fixtures" / ("image-rc-channel.sh" if enroll_rc else "image-hello-console.sh")
    if interrupt_from:
        fixture = tools / "fixtures/image-upgrade-retry.sh"
    ops = []
    if atomic:
        upper_parent = dest.rsplit("/", 1)[0]
        ops.extend([f"mkdir {upper_parent}", f"set_inode_field {upper_parent} mode 040700", f"mkdir {dest}"])
    else:
        ops.append("rm /etc/inittab")
    ops.extend([f'write "{inittab}" {dest}/inittab', f'write "{fixture}" {dest}/alcard-image-probe'])
    if enroll_rc:
        ops.append(f'write "{tools.parent / "packaging/apk/apk-ostree/alcard-enroll-rc"}" {dest}/alcard-enroll-rc')
    if interrupt_from:
        ops.append(f'write "{tools / "fixtures/image-upgrade-retry.py"}" {dest}/alcard-upgrade-check.py')
        ops.append(f'write "{tools.parent / "packaging/apk/alcard-keys/alcard-rc.pub"}" {dest}/alcard-probe-rc.pub')
    run("debugfs", "-w", "-f", "-", ext4, input="\n".join(ops) + "\n", text=True)
    if fs.cat(dest + "/alcard-image-probe") != fixture.read_bytes():
        raise RuntimeError("Could not inject disposable Hello probe")
    disk = work / "sd.img"
    with image.open("rb") as src, disk.open("wb") as target:
        target.write(src.read(parts[1][0]))
        with ext4.open("rb") as partition:
            shutil.copyfileobj(partition, target, 1024 * 1024)
        target.truncate(16 * 1024**3)
    dtb = work / "raspi3b.dtb"
    dtb.write_bytes(fs.cat(deployment + "/boot/bcm2710-rpi-3-b.dtb"))
    configure_uart(dtb)
    steps = ["initial", "base", "foot", "shell", "rollback-foot", "factory"] if atomic else ["initial"]
    if session == "graphics_minimal":
        steps = ["initial", "foot"]
    elif session == "graphics":
        steps = ["initial"]
    if enroll_rc:
        steps = ["offline-hello", "enrollment", "public-release"]
    if interrupt_from:
        steps = ["seed-release", "interrupt-upgrade", "surviving-default", "retry-upgrade", "updated-rollback", "rolled-back"]
    for step in steps:
        boot_step(deep, work, step, atomic)
        scenario = "RC channel" if enroll_rc or interrupt_from else session
        print(f"PASS {image.name}: {scenario} / {step}", flush=True)
    # Retain the serial logs. Keep large working media only for failed runs.
    disk.unlink()
    ext4.unlink()


def configure_uart(dtb):
    uart = "/soc/serial@7e201000"
    for node, key, value in ((uart + "/bluetooth", "status", "disabled"),
                             ("/aliases", "serial0", uart), ("/aliases", "serial1", "/soc/serial@7e215040"),
                             ("/chosen", "stdout-path", "serial0:115200n8")):
        run("fdtput", "-t", "s", dtb, node, key, value)


def boot_step(deep, work, step, atomic, reserve=False):
    # A deployment can publish a new boot checksum or kernel ABI between boots.
    disk = work / "sd.img"
    _, parts = deep.get_partitions(disk)
    kernel, initrd, dtb = work / "kernel", work / "initrd", work / "raspi3b.dtb"

    def fat(name):
        return deep.run(["mtype", "-i", f"{disk}@@{parts[0][0]}", "::/" + name])

    args = fat("cmdline.txt").decode().strip()
    if atomic and step != "factory":
        fs = deep.Ext4(f"{disk}?offset={parts[1][0]}")
        menu = dict(line.split("=", 1) for line in fs.text("/boot/loader/uEnv.txt").splitlines())
        suffix = "2" if reserve else ""
        kernel.write_bytes(fs.cat(menu["kernel_image" + suffix]))
        initrd.write_bytes(fs.cat(menu["ramdisk_image" + suffix]))
        cmdline = args + " " + menu["bootargs" + suffix] + " alcard.boot=ostree"
    else:
        kernel.write_bytes(fat("vmlinuz-rpi"))
        initrd.write_bytes(fat("initramfs-rpi"))
        cmdline = fat("cmdline-recovery.txt").decode().strip() if atomic else args
    cmdline += " console=ttyAMA0,115200 earlycon=pl011,mmio32,0x3f201000 panic=1"
    log = work / (step + ".log")
    network = ["-nic", "none"]
    if step in ("enrollment", "seed-release", "interrupt-upgrade", "retry-upgrade"):
        network = ["-netdev", "user,id=channel", "-device", "usb-net,netdev=channel"]
    with log.open("w") as stream:
        run("qemu-system-aarch64", "-M", "raspi3b", "-nographic", "-no-reboot",
            "-monitor", "none", *network, "-drive", f"if=sd,format=raw,file={disk}",
            "-dtb", dtb, "-kernel", kernel, "-initrd", initrd, "-append", cmdline,
            timeout=1800, stdout=stream, stderr=subprocess.STDOUT)
    lines = log.read_text(errors="replace").splitlines()
    if "ALCARD_PROBE_EXIT 0" not in lines or ((step == "base" or not atomic) and "ALCARD_PRUNED" not in lines):
        raise RuntimeError(f"Hello {step} failed: {log}")
    if step == "rolled-back" and "ALCARD_UPGRADE_RETRY_OK" not in lines:
        raise RuntimeError(f"Missing rollback acceptance result: {log}")
    if step == "public-release" and not any(line.startswith("ALCARD_RC_ENROLL_OK ") for line in lines):
        raise RuntimeError(f"Missing channel acceptance result: {log}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("work", type=Path, help="New empty directory on a filesystem with room for the VM")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--hello-session", choices=("console", "graphics_minimal", "graphics"), default="console")
    mode.add_argument("--enroll-rc", action="store_true", help="Provision offline, enroll over HTTPS and boot the public release")
    mode.add_argument("--interrupt-upgrade-from", metavar="VERSION", type=release_version,
                      help="Start on an older signed Shell release, disconnect during upgrade, retry and roll back")
    options = parser.parse_args()
    options.work.mkdir(mode=0o700)
    test(options.image.resolve(strict=True), options.work.resolve(), options.hello_session, options.enroll_rc, options.interrupt_upgrade_from)
