#!/usr/bin/env python3
"""Boot the composed v5 deployments directly with QEMU's Raspberry Pi 3 model."""
import base64
import csv
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def boot_guest(root, disk, dtb, env, suffix, log, timeout=600):
    args = "console=ttyAMA0,115200 earlycon=pl011,mmio32,0x3f201000 root=/dev/mmcblk0p2 rootfstype=ext4 panic=1"
    with log.open("w") as stream:
        run("qemu-system-aarch64", "-M", "raspi3b", "-nographic", "-no-reboot",
            "-monitor", "none", "-nic", "none", "-dtb", dtb,
            "-drive", f"if=sd,format=raw,file={disk}",
            "-kernel", root / env["kernel_image" + suffix].lstrip("/"),
            "-initrd", root / env["ramdisk_image" + suffix].lstrip("/"),
            "-append", args + " " + env["bootargs" + suffix],
            timeout=timeout, stdout=stream, stderr=subprocess.STDOUT)


def test(compose, work, transactions=False, apk_repo=None):
    root = work / "root"
    run("cp", "-a", "--reflink=auto", compose / "sysroot", root)
    with (compose / "roles.tsv").open() as stream:
        roles = list(csv.DictReader(stream, delimiter="\t"))
    for row in roles:
        deployed = root / "ostree/deploy/alcard/deploy" / (row["commit"] + ".0")
        # A deployment checkout may hardlink files. Replace the fixture's inittab.
        inittab = deployed / "etc/inittab"
        contents = inittab.read_text()
        inittab.unlink()
        inittab.write_text(contents + "\n::wait:/bin/sh /etc/alcard-boot-test\n")
        shutil.copyfile(Path(__file__).parent / "fixtures/ostree-boot.sh", deployed / "etc/alcard-boot-test")
    if transactions:
        shared = root / "ostree/deploy/alcard/var"
        run("cp", "-a", "--reflink=auto", compose / "repo", shared / "test-channel")
        fixture = shared / "lib/alcard-etc"
        fixture.mkdir(parents=True, exist_ok=True, mode=0o700)
        upper = fixture / "upper"
        upper.mkdir()
        shutil.copyfile(inittab, upper / "inittab")
        shutil.copyfile(Path(__file__).parent / "fixtures/ostree-transactions.sh", upper / "alcard-boot-test")
        if apk_repo:
            run("cp", "-a", apk_repo, shared / "test-apks")
            (upper / "apk").mkdir()
            (upper / "apk/repositories").write_text("/var/test-apks\n")
            shutil.copyfile(Path(__file__).parent / "fixtures/ostree-layers.sh", upper / "alcard-boot-test")
        # Generate a throwaway key pair specifically for the disposable VM.
        pem = run("openssl", "genpkey", "-algorithm", "ed25519", capture_output=True).stdout
        pub = run("openssl", "pkey", "-pubout", "-outform", "DER", input=pem, capture_output=True).stdout[-32:]
        seed = run("openssl", "pkey", "-outform", "DER", input=pem, capture_output=True).stdout[-32:]
        secret = shared / "test-secret"
        secret.touch(mode=0o600)
        secret.write_bytes(base64.b64encode(seed + pub) + b"\n")
        keys = upper / "apk-ostree/keys"
        keys.mkdir(parents=True)
        (keys / "trial.pub").write_bytes(base64.b64encode(pub) + b"\n")
    env = dict(line.split("=", 1) for line in (root / "boot/loader/uEnv.txt").read_text().splitlines())
    dtb = work / "raspi3b.dtb"
    shutil.copyfile(deployed / "boot/bcm2710-rpi-3-b.dtb", dtb)
    # The emulated PL011 is on the first serial backend. Release it from BT.
    uart = "/soc/serial@7e201000"
    run("fdtput", "-t", "s", dtb, uart + "/bluetooth", "status", "disabled")
    run("fdtput", "-t", "s", dtb, "/aliases", "serial0", uart)
    run("fdtput", "-t", "s", dtb, "/aliases", "serial1", "/soc/serial@7e215040")
    run("fdtput", "-t", "s", dtb, "/chosen", "stdout-path", "serial0:115200n8")
    # The initial ROOT occupies 4 GiB on an 8 GiB SD. Format regular files
    # directly at their partition offsets without host mounts or loop devices.
    disk = work / "sd.img"
    run("truncate", "-s", "8G", disk)
    run("sfdisk", disk, input="label: dos\nlabel-id: 0xabc01234\n"
        "start=2048, size=131072, type=c, bootable\n"
        "start=133120, size=8388608, type=83\n", text=True)
    fat = work / "boot.fat"
    run("truncate", "-s", "64M", fat)
    run("mkfs.vfat", "-F", "32", "-n", "ALCARDBOOT", fat)
    run("dd", f"if={fat}", f"of={disk}", "bs=1M", "seek=1", "conv=notrunc", "status=none")
    with fat.open("rb") as stream:
        boot_digest = hashlib.file_digest(stream, "sha256").hexdigest()
    root_uuid = str(uuid.uuid4())
    run("mkfs.ext4", "-q", "-F", "-b", "4096", "-U", root_uuid, "-L", "ALCARDROOT",
        "-E", f"offset={133120 * 512}", "-d", root, disk, "1048576")
    if transactions:
        test_transactions(work, root, disk, dtb, env, roles, apk_repo)
        return
    expected = []
    for step, role in enumerate((0, 1, 0)):
        suffix = ("", "2")[role]
        log = work / f"boot-{step}-{role}.log"
        boot_guest(root, disk, dtb, env, suffix, log)
        default = ("default", "not-default")[role]
        expected.append(f"{roles[role]['version']} {roles[role]['commit']} {default}")
        lines = log.read_text(errors="replace").splitlines()
        history = [line.removeprefix("ALCARD_HISTORY ") for line in lines if line.startswith("ALCARD_HISTORY ")]
        if f"ALCARD_STORAGE {root_uuid} {boot_digest}" not in lines or "Alcard VM probe exit 0" not in lines:
            raise RuntimeError(f"Guest storage verification failed, see {log}")
        receipt, = [line.removeprefix("ALCARD_STATUS ") for line in lines if line.startswith("ALCARD_STATUS ")]
        status = json.loads(receipt)
        if status["schema_version"] != 1 or status["boot_mode"] != "ostree":
            raise RuntimeError(f"Unexpected apk-ostree status format, see {log}")
        actual = sorted((d["menu_entry"], d["checksum"], d["version"], d["booted"], d["default"])
                        for d in status["deployments"])
        wanted = [(i, row["commit"], row["version"], i == role, i == 0) for i, row in enumerate(roles)]
        if actual != wanted:
            raise RuntimeError(f"apk-ostree status disagrees with the booted commit or menu, see {log}")
        table = json.loads(run("sfdisk", "--json", disk, capture_output=True).stdout)["partitiontable"]
        boot, data = table["partitions"]
        if (table["id"], boot["start"], boot["size"], boot.get("bootable"), data["start"]) != (
                "0xabc01234", 2048, 131072, True, 133120):
            raise RuntimeError(f"BOOT geometry or ROOT identity changed, see {log}")
        tail = disk.stat().st_size // 512 - data["start"] - data["size"]
        if not 0 <= tail <= 4096:
            raise RuntimeError(f"ROOT did not expand to card capacity, see {log}")
        if history != expected:
            raise RuntimeError(f"Unexpected guest evidence {history}, see {log}")
        print(f"Booted {role}: {history[-1]}", flush=True)


def test_transactions(work, root, disk, dtb, env, roles, apk_repo):
    # Follow the newly published default menu entry on the next QEMU boot.
    schedule = (0, 1, 1, 0, 1, 1) if apk_repo else (0, 1, 0, 1)
    for step, role in enumerate(schedule):
        log = work / f"transaction-{step}.log"
        boot_guest(root, disk, dtb, env, "", log, timeout=3600 if apk_repo else 600)
        lines = log.read_text(errors="replace").splitlines()
        if "ALCARD_TRANSACTION_OK" not in lines:
            raise RuntimeError(f"Transaction probe failed, see {log}")
        status_line, = (line for line in lines if line.startswith("ALCARD_BEFORE "))
        deployed = json.loads(status_line.split(" ", 1)[1])["deployments"]
        booted, = (d for d in deployed if d["booted"])
        if not booted["default"] or booted["version"] != roles[role]["version"]:
            raise RuntimeError(f"Unexpected booted release, see {log}")
        following, = (line for line in lines if line.startswith("ALCARD_NEXT "))
        if step and booted["checksum"] != expected:
            raise RuntimeError(f"Wrong commit after reboot, see {log}")
        expected = following.split()[1]
        env = dict(line.removeprefix("ALCARD_ENV ").split("=", 1)
                   for line in lines if line.startswith("ALCARD_ENV "))
        print(f"Transaction boot {step}: {booted['version']} {booted['checksum']}", flush=True)


if __name__ == "__main__":
    compose, output = (Path(arg).resolve(strict=True) for arg in sys.argv[1:3])
    work = Path(tempfile.mkdtemp(prefix="ostree-vm-", dir=output))
    print(f"Disposable VM and serial logs: {work}", flush=True)
    layers = len(sys.argv) == 5 and sys.argv[3] == "--layers"
    if not layers and sys.argv[3:] not in ([], ["--transactions"]):
        sys.exit("Expected COMPOSE WORK [--transactions | --layers APK-REPOSITORY]")
    test(compose, work, transactions=bool(sys.argv[3:]), apk_repo=Path(sys.argv[4]).resolve(strict=True) if layers else None)
