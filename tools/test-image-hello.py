#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise Console provisioning on a disposable copy of a finished v5 card in aarch64 QEMU."""
import argparse
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess


def load_deep():
    path = Path(__file__).with_name("verify-image-deep-zero.py")
    spec = importlib.util.spec_from_file_location("alcard_verify_image", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def test(image, work, session):
    deep = load_deep()
    _, parts = deep.get_partitions(image)
    identity = json.loads(image.with_suffix(".json").read_text())["identity"]
    atomic = identity.get("edition") == "atomic"
    ext4 = work / "root.ext4"
    deep.extract_partition(image, *parts[1], ext4)
    fs = deep.Ext4(ext4)
    if not atomic and session != "console":
        raise ValueError("This classic image probe exercises Hello Console")
    dest = "/etc"
    deployment = ""
    menu = {}
    if atomic:
        menu = dict(line.split("=", 1) for line in fs.text("/boot/loader/uEnv.txt").splitlines())
        deployment = "/ostree/deploy/alcard/deploy/" + identity["deployments"][0]["commit"] + ".0"
        dest = "/ostree/deploy/alcard/var/lib/alcard-etc/upper"
    inittab = work / "inittab"
    expect_keys = int("alcard-keys" in identity["packages"])
    inittab.write_text(fs.text(deployment + "/etc/inittab") +
                       f"\n::wait:/bin/sh /etc/alcard-image-probe {session} {expect_keys}\n")
    fixture = Path(__file__).resolve().parent / "fixtures/image-hello-console.sh"
    ops = []
    if atomic:
        upper_parent = dest.rsplit("/", 1)[0]
        ops.extend([f"mkdir {upper_parent}", f"set_inode_field {upper_parent} mode 040700", f"mkdir {dest}"])
    else:
        ops.append("rm /etc/inittab")
    ops.extend([f'write "{inittab}" {dest}/inittab', f'write "{fixture}" {dest}/alcard-image-probe'])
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
    uart = "/soc/serial@7e201000"
    for node, key, value in ((uart + "/bluetooth", "status", "disabled"),
                             ("/aliases", "serial0", uart), ("/aliases", "serial1", "/soc/serial@7e215040"),
                             ("/chosen", "stdout-path", "serial0:115200n8")):
        run("fdtput", "-t", "s", dtb, node, key, value)
    kernel, initrd = work / "kernel", work / "initrd"
    # All factory profiles and the Hello transaction in this scenario use the
    # image's original ABI. Read the actual payload for each initial entry.
    def fat(name):
        return deep.run(["mtype", "-i", f"{image}@@{parts[0][0]}", "::/" + name])
    args = fat("cmdline.txt").decode().strip()
    steps = ["initial", "base", "foot", "shell", "rollback-foot", "factory"] if atomic else ["initial"]
    if session == "graphics_minimal":
        steps = ["initial", "foot"]
    elif session == "graphics":
        steps = ["initial"]
    for step in steps:
        if atomic and step != "factory":
            kernel.write_bytes(fs.cat(menu["kernel_image"]))
            initrd.write_bytes(fs.cat(menu["ramdisk_image"]))
            cmdline = args + " " + menu["bootargs"] + " alcard.boot=ostree"
        else:
            kernel.write_bytes(fat("vmlinuz-rpi"))
            initrd.write_bytes(fat("initramfs-rpi"))
            cmdline = fat("cmdline-recovery.txt").decode().strip() if atomic else args
        cmdline += " console=ttyAMA0,115200 earlycon=pl011,mmio32,0x3f201000 panic=1"
        log = work / (step + ".log")
        with log.open("w") as stream:
            run("qemu-system-aarch64", "-M", "raspi3b", "-nographic", "-no-reboot",
                "-monitor", "none", "-nic", "none", "-drive", f"if=sd,format=raw,file={disk}",
                "-dtb", dtb, "-kernel", kernel, "-initrd", initrd, "-append", cmdline,
                timeout=1800, stdout=stream, stderr=subprocess.STDOUT)
        lines = log.read_text(errors="replace").splitlines()
        if "ALCARD_PROBE_EXIT 0" not in lines or ((step == "base" or not atomic) and "ALCARD_PRUNED" not in lines):
            raise RuntimeError(f"Hello {step} failed: {log}")
        if atomic:
            menu = dict(line.removeprefix("ALCARD_ENV ").split("=", 1)
                        for line in lines if line.startswith("ALCARD_ENV "))
        print(f"PASS {image.name}: {session} / {step}", flush=True)
    # Retain the serial logs. Keep large working media only for failed runs.
    disk.unlink()
    ext4.unlink()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("work", type=Path, help="New empty directory on a filesystem with room for the VM")
    parser.add_argument("--hello-session", choices=("console", "graphics_minimal", "graphics"), default="console")
    options = parser.parse_args()
    options.work.mkdir(mode=0o700)
    test(options.image.resolve(strict=True), options.work.resolve(), options.hello_session)
