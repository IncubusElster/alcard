#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Test U-Boot and the installed updater on a disposable Atomic v5 card in QEMU."""

import argparse
import importlib.util
import json
from pathlib import Path
import shutil
import time
import subprocess
from package_metadata import Catalog


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def check_uboot(work, disk, dtb, fat, slot):
    # Use the real signed Alpine U-Boot, FAT script scan and nested source.
    # The raspi3b model has no Cardputer menu hardware, so stop at handoff.
    binary = work / "uboot.bin"
    path = f"alcard-{slot}/" if slot else ""
    binary.write_bytes(fat(path + ("uboot.bin" if slot else "alcard-uboot.bin")))
    args = fat(path + "cmdline.txt").decode().strip()
    log = work / ("uboot-" + (slot or "factory") + ".log")
    with log.open("wb") as stream:
        process = subprocess.Popen(
            [
                "qemu-system-aarch64",
                "-M",
                "raspi3b",
                "-nographic",
                "-no-reboot",
                "-monitor",
                "none",
                "-nic",
                "none",
                "-drive",
                f"if=sd,format=raw,file={disk},snapshot=on",
                "-dtb",
                dtb,
                "-kernel",
                binary,
                "-append",
                args,
            ],
            stdout=stream,
            stderr=subprocess.STDOUT,
        )
        try:
            deadline = time.monotonic() + 100
            while time.monotonic() < deadline:
                data = log.read_bytes()
                if f"Alcard boot script: {path}boot.scr".encode() in data and (
                    b"Starting kernel" in data
                ):
                    return
                if process.poll() is not None:
                    break
                time.sleep(0.5)
            raise RuntimeError(f"Missing U-Boot dispatcher and script receipts: {log}")
        finally:
            if process.poll() is None:
                process.terminate()
            process.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("work", type=Path, help="New scratch directory")
    parser.add_argument("--recovery", action="store_true", help="Cancel a pending trial from pinned FAT Recovery")
    args = parser.parse_args()
    work = args.work.resolve()
    work.mkdir()
    tools = Path(__file__).resolve().parent
    spec = importlib.util.spec_from_file_location(
        "hello", tools / "test-image-hello.py"
    )
    hello = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hello)
    deep = hello.load_deep()
    _, parts = deep.get_partitions(args.image)
    ext4 = work / "root.ext4"
    deep.extract_partition(args.image, *parts[1], ext4)
    fs = deep.Ext4(ext4)
    catalog = Catalog()
    identity = json.loads(fs.text("/boot/alcard-image.json"))
    if identity.get("edition") != "atomic" or identity["profile"] != "v5":
        raise ValueError("Expected a standard Atomic v5 image")
    deploy = "/ostree/deploy/alcard/deploy/" + identity["deployments"][0]["commit"] + ".0"
    menu = dict(line.split("=", 1) for line in fs.text("/boot/loader/uEnv.txt").splitlines())
    upper = "/ostree/deploy/alcard/var/lib/alcard-etc/upper"
    probe = tools / "fixtures/bootctl-vm.sh"
    inittab = work / "inittab"
    inittab.write_text("::sysinit:/sbin/openrc sysinit\n::wait:/bin/sh /etc/bootctl-probe\n")
    if fs.stat(deploy + "/etc/.alcairn-deployment-etc", required=False):
        if args.recovery:
            factory = "/ostree/deploy/alcard/deploy/" + identity["deployments"][1]["commit"] + ".0"
        upper = deploy + "/etc"
        ops = [f"rm {upper}/inittab"]
        if args.recovery:
            ops.extend([f"rm {factory}/etc/inittab", f'write "{inittab}" {factory}/etc/inittab',
                        f'write "{probe}" {factory}/etc/bootctl-probe'])
    else:
        ops = [f"mkdir {upper}", f'set_inode_field {upper} mode 040755']
    ops.extend([f'write "{inittab}" {upper}/inittab', f'write "{probe}" {upper}/bootctl-probe'])
    run("debugfs", "-w", "-f", "-", ext4, input="\n".join(ops) + "\n", text=True)
    assert fs.cat(upper + "/bootctl-probe") == probe.read_bytes()
    dtb = work / "guest.dtb"
    dtb.write_bytes(fs.cat(deploy + "/boot/bcm2710-rpi-3-b.dtb"))
    (work / "kernel").write_bytes(fs.cat(menu["kernel_image"]))
    (work / "initrd").write_bytes(fs.cat(menu["ramdisk_image"]))
    hello.configure_uart(dtb)
    run(
        "fdtput",
        "-t",
        "s",
        dtb,
        "/",
        "compatible",
        "raspberrypi,3-model-b",
        "brcm,bcm2837",
        "raspberrypi,0-compute-module",
    )
    pin = next(
        p
        for p in catalog["alcard-board-zero-v5"].dependencies
        if p.startswith("u-boot-raspberrypi=")
    )
    version = pin.split("=", 1)[1].rsplit("-r", 1)[0]
    run("fdtput", "-t", "s", dtb, "/chosen", "u-boot,version", version)
    run("fdtput", "-p", "-c", dtb, "/chosen/bootloader")
    disk = work / "sd.img"
    with args.image.open("rb") as src, disk.open("wb") as dest:
        dest.write(src.read(parts[1][0]))
        with ext4.open("rb") as part:
            shutil.copyfileobj(part, dest, 1024 * 1024)
        dest.truncate(8 * 1024**3)
    ext4.unlink()
    fataddr = f"{disk}@@{parts[0][0]}"

    def fat(name):
        return deep.run(["mtype", "-i", fataddr, "::/" + name])

    original = {
        n: fat(n)
        for n in (
            "boot.scr",
            "alcard-menu.img",
            "alcard-uboot.bin",
            "config.txt",
            "config-direct.txt",
            "cmdline.txt",
        )
    }
    steps = ("stage", "recovery") if args.recovery else ("stage", "fallback", "confirm", "default")
    for step in steps:
        managed = step in ("confirm", "default")
        line = (
            fat("alcard-a/cmdline.txt" if managed else "cmdline.txt").decode().strip()
        )
        if managed:
            line += " alcard.menu=a"
        run(
            "fdtput",
            "-t",
            "i",
            dtb,
            "/chosen/bootloader",
            "tryboot",
            "1" if step == "confirm" else "0",
        )
        if step == "recovery":
            line = fat("cmdline-recovery.txt").decode().strip()
            (work / "kernel").write_bytes(fat("vmlinuz-rpi"))
            (work / "initrd").write_bytes(fat("initramfs-rpi"))
            run("fdtput", "-d", dtb, "/chosen", "u-boot,version")
        else:
            line += f" {menu['bootargs']} alcard.boot=ostree"
        log = work / (step + ".log")
        with log.open("w") as stream:
            run(
                "qemu-system-aarch64",
                "-M",
                "raspi3b",
                "-nographic",
                "-no-reboot",
                "-monitor",
                "none",
                "-nic",
                "none",
                "-drive",
                f"if=sd,format=raw,file={disk}",
                "-dtb",
                dtb,
                "-kernel",
                work / "kernel",
                "-initrd",
                work / "initrd",
                "-append",
                f"{line} bootprobe={step} console=ttyAMA0,115200 panic=1",
                stdout=stream,
                stderr=subprocess.STDOUT,
                timeout=360,
            )
        if "BOOTCTL_VM_EXIT 0" not in log.read_text(errors="replace").splitlines():
            raise RuntimeError(f"Guest probe failed: {log}")
        for name, data in original.items():
            if name != "config.txt" or not managed:
                assert fat(name) == data, name
        if step == "stage":
            for slot in (None, "a"):
                check_uboot(work, disk, dtb, fat, slot)
        if step == "recovery":
            assert fat("tryboot.txt") == original["config-direct.txt"]
        if managed:
            assert b"kernel=alcard-a/uboot.bin" in fat("config.txt")
            assert fat("tryboot.txt") == original["config-direct.txt"]
        print(f"PASS {step}", flush=True)
    disk.unlink()


if __name__ == "__main__":
    main()
