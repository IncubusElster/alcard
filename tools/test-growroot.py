#!/usr/bin/env python3
"""Check growroot admission and recovery without writing a real block device.

The integration cases use real sfdisk/growpart and ext4 tools on sparse regular
files. Only mounted-root discovery and the kernel partition-size ioctl boundary
are replaced. --require-tools makes missing integration prerequisites an error;
otherwise those cases are explicitly SKIP, never a simulated integration PASS.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
HELPER = ROOT / "scripts/boot/alcard-growroot"
SOURCE = HELPER.read_text()
ENTRY = 'growroot_main "$@"\n'
assert SOURCE.endswith(ENTRY), "Growroot must retain one explicit runtime entry point"
LIBRARY = SOURCE[:-len(ENTRY)]
TOOLS = ("sfdisk", "growpart", "mkfs.ext4", "mkfs.vfat", "resize2fs", "dumpe2fs",
         "debugfs", "blkid", "e2fsck", "getconf")
MISSING = tuple(tool for tool in TOOLS if shutil.which(tool) is None)
REQUIRE_TOOLS = "--require-tools" in sys.argv
if REQUIRE_TOOLS:
    sys.argv.remove("--require-tools")
    if MISSING:
        raise SystemExit("Required real growroot integration tools unavailable: " + ", ".join(MISSING))

MIB = 1024 * 1024
SECTOR = 512
STARTS = (2048, 67584)
PART_SECTORS = 65536


def run(*args, input=None, check=True):
    result = subprocess.run([str(arg) for arg in args], input=input,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if check and result.returncode:
        raise AssertionError(f"{args[0]} exited {result.returncode}: {result.stdout}\n{result.stderr}")
    return result


def table(disk="/dev/mmcblk0", prefix="/dev/mmcblk0p"):
    return (f"label: dos\nlabel-id: 0x1234abcd\ndevice: {disk}\nunit: sectors\n"
            "sector-size: 512\n\n" + "\n".join(
                f"{prefix}{i} : start={start}, size={PART_SECTORS}, type={'c' if i<2 else '83'}"
                + (", bootable" if i == 1 else "")
                for i, start in enumerate(STARTS, 1)) + "\n")


class ShellCase(unittest.TestCase):
    def setUp(self):
        local = ROOT / ".alcard-local"
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix="growroot-case-", dir=local)
        self.base = Path(self.temp.name)
        self.work = self.base / "runtime"
        self.work.mkdir()

    def tearDown(self):
        self.temp.cleanup()

    def shell(self, code):
        script = self.base / "harness.sh"
        script.write_text(LIBRARY + "\n" + f"GR_TMP={shlex.quote(str(self.work))}\n" + code)
        return run("sh", script, check=False)

    def parse(self, dump, total=1048576):
        path = self.base / "table.txt"
        path.write_text(dump)
        return self.shell(f"""
GR_DISK=/dev/mmcblk0
GR_PREFIX=/dev/mmcblk0p
GR_TOTAL={total}
GR_KERNEL_START={STARTS[1]}
sfdisk() {{ cat {shlex.quote(str(path))}; }}
growroot_read_layout
printf '%s\\n' "$GR_LAYOUT"
""")


class AdmissionTests(ShellCase):
    def test_valid_mbr_has_exact_identity(self):
        result = self.parse(table())
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(),
                         "0x1234abcd 2048 65536 67584 65536")

    def test_rejects_unsupported_or_ambiguous_tables(self):
        valid = table()
        cases = {
            "gpt": valid.replace("label: dos", "label: gpt"),
            "zero_id": valid.replace("0x1234abcd", "0x00000000"),
            "duplicate_id": valid + "label-id: 0x1234abcd\n",
            "no_disk_id": valid.replace("label-id: 0x1234abcd\n", ""),
            "different_disk": valid.replace("device: /dev/mmcblk0", "device: /dev/sda"),
            "4k_sectors": valid.replace("sector-size: 512", "sector-size: 4096"),
            "extended_root": valid.replace("type=83", "type=5"),
            "wrong_boot_type": valid.replace("type=c", "type=83", 1),
            "overlap": valid.replace("start=67584", "start=65536"),
            "wrong_root_start": valid.replace("start=67584", "start=69632"),
            "malformed_number": valid.replace("size=65536", "size=65536x", 1),
            "duplicate_size": valid.replace("size=65536", "size=65536,size=65536", 1),
            "missing_partition": "\n".join(line for line in valid.splitlines() if "mmcblk0p2 " not in line),
            "extra_partition": valid + "/dev/mmcblk0p5 : start=300000, size=65536, type=83\n",
            "duplicate_partition": valid + valid.splitlines()[-1] + "\n",
            "missing_boot_flag": valid.replace(", bootable", ""),
            "root_boot_flag": valid.replace("type=83", "type=83, bootable"),
            "unknown_field": valid.replace("type=83", "type=83, surprise=1"),
        }
        for name, text in cases.items():
            with self.subTest(name=name):
                result = self.parse(text)
                self.assertNotEqual(result.returncode, 0, result.stdout)

    def test_rejects_partition_beyond_actual_disk(self):
        self.assertNotEqual(self.parse(table(), total=STARTS[-1] + PART_SECTORS - 1).returncode, 0)

    def test_rejects_non_ext4_and_readonly_mounts(self):
        for kind, options in (("overlay", "rw"), ("ext4", "ro,relatime")):
            with self.subTest(kind=kind, options=options):
                result = self.shell(f"""
findmnt() {{ case "$2" in FSTYPE) echo {kind} ;; OPTIONS) echo {options} ;; *) exit 91 ;; esac; }}
growroot_discover
""")
                self.assertEqual(result.returncode, 1, result.stderr)

    def test_rejects_nonpartition_and_nonblock_root(self):
        fake = self.base / "sys/disk/partition2"
        fake.mkdir(parents=True)
        for name, value in (("partition", "2"), ("dev", "123:4"), ("start", "67584")):
            (fake / name).write_text(value + "\n")
        (fake.parent / "dev").write_text("123:0\n")
        setup = f"""
findmnt() {{ case "$2" in FSTYPE) echo ext4 ;; OPTIONS) echo rw ;; MAJ:MIN) echo 123:4 ;; esac; }}
readlink() {{ echo {shlex.quote(str(fake))}; }}
"""
        result = self.shell(setup + "growroot_discover\n")
        self.assertEqual(result.returncode, 1)
        self.assertIn("Root partition name", result.stderr)
        (fake / "partition").write_text("3\n")
        result = self.shell(setup + "growroot_discover\n")
        self.assertEqual(result.returncode, 1)
        self.assertIn("numbered 2", result.stderr)
        regular = self.base / "regular-file"
        regular.write_bytes(b"not a block device")
        result = self.shell(f"growroot_device_matches {shlex.quote(str(regular))} 123:4\n")
        self.assertNotEqual(result.returncode, 0)

    def test_ostree_requires_shared_writable_stateroot(self):
        guard = shlex.quote(str(ROOT / "scripts/boot/alcard-ostree-storage"))
        for fsroot, device, options, owner, accepted in (
            ("/ostree/deploy/alcard/var", "179:2", "rw,relatime", "0:755", True),
            ("/ostree/deploy/other/var", "179:2", "rw", "0:755", False),
            ("/ostree/deploy/alcard/var", "179:3", "rw", "0:755", False),
            ("/ostree/deploy/alcard/var", "179:2", "ro", "0:755", False),
            ("/ostree/deploy/alcard/var", "179:2", "rw", "0:777", False),
        ):
            with self.subTest(fsroot=fsroot, device=device, options=options, owner=owner):
                result = self.shell(f"""
findmnt() {{
    case "$2:$4" in
        FSROOT,FSTYPE:/sysroot) echo '/ ext4' ;;
        FSROOT,FSTYPE:/var) echo '{fsroot} ext4' ;;
        MAJ:MIN:/sysroot) echo '179:2' ;;
        MAJ:MIN:/var) echo '{device}' ;;
        OPTIONS:/var) echo '{options}' ;;
        *) return 1 ;;
    esac
}}
stat() {{ echo '{owner}'; }}
. {guard}
""")
                self.assertEqual(result.returncode == 0, accepted, result.stderr)

    def test_refuses_arbitrary_device_argument(self):
        result = run("sh", HELPER, "/dev/mmcblk0", check=False)
        self.assertEqual(result.returncode, 2)
        self.assertIn("Usage:", result.stderr)

    def test_runtime_and_openrc_scripts_parse(self):
        for path in (HELPER, ROOT / "scripts/boot/alcard-growroot.initd"):
            with self.subTest(path=path.name):
                self.assertEqual(run("sh", "-n", path, check=False).returncode, 0)


@unittest.skipIf(bool(MISSING), "Real sparse-disk/ext4 integration unavailable: " + ", ".join(MISSING))
class RealFilesystemTests(ShellCase):
    def setUp(self):
        super().setUp()
        self.disk = self.base / "disk.img"
        self.rootfs = self.base / "disk.img2"
        self.state = self.base / "state"
        self.state.mkdir()
        self.sysdisk = self.base / "sys/disk"
        self.sysdisk.mkdir(parents=True)
        self.capacity = 256 * MIB
        with self.disk.open("wb") as out:
            out.truncate(self.capacity)
        run("sfdisk", self.disk, input=table(str(self.disk), str(self.disk)))
        for i, start in enumerate(STARTS, 1):
            partition = self.base / f"disk.img{i}"
            with partition.open("wb") as out:
                out.truncate(PART_SECTORS * SECTOR)
            if i < 2:
                run("mkfs.vfat", "-F", "32", "-n", "ALCARDBOOT", partition)
            else:
                run("mkfs.ext4", "-q", "-F", "-L", "ALCARDROOT", partition)
            self.copy_sparse(partition, self.disk, start * SECTOR)
            node = self.sysdisk / partition.name
            node.mkdir()
            (node / "dev").write_text(f"123:{i}\n")
            (node / "start").write_text(f"{start}\n")
            (node / "size").write_text(f"{PART_SECTORS}\n")
        sentinel = self.base / "keep.txt"
        sentinel.write_text("Alcard growroot must preserve this ext4 payload.\n")
        run("debugfs", "-w", "-R", f"write {sentinel} /keep.txt", self.rootfs)
        self.old_uuid = self.uuid()
        self.old_fs_size = self.fs_size()
        self.boot_hash = self.boot_digest()
        self.old_table = self.partition_table()
        self.kernel_size = self.base / "kernel-size"
        self.kernel_size.write_text(str(PART_SECTORS))

    @staticmethod
    def copy_sparse(source, destination, offset):
        with source.open("rb") as inp, destination.open("r+b") as out:
            position = offset
            while data := inp.read(1024 * 1024):
                if data.strip(b"\0"):
                    out.seek(position)
                    out.write(data)
                position += len(data)

    def partition_table(self):
        return json.loads(run("sfdisk", "--json", self.disk).stdout)["partitiontable"]

    def uuid(self):
        return run("blkid", "-p", "-s", "UUID", "-o", "value", self.rootfs).stdout.strip()

    def fs_size(self):
        fields = dict(line.split(":", 1) for line in run("dumpe2fs", "-h", self.rootfs).stdout.splitlines() if ":" in line)
        return int(fields["Block count"]), int(fields["Block size"])

    def boot_digest(self):
        digest = hashlib.sha256()
        with self.disk.open("rb") as inp:
            inp.seek(STARTS[0] * SECTOR)
            left = (STARTS[1] - STARTS[0]) * SECTOR
            while left:
                data = inp.read(min(left, MIB))
                digest.update(data)
                left -= len(data)
        return digest.hexdigest()

    def execute(self, *, busy=False, resize_fail=False, crash_after_table=False,
                crash_before_mbr_backup=False, validate=True):
        q = shlex.quote
        result = self.shell(f"""
GR_DISK={q(str(self.disk))}
GR_PREFIX=$GR_DISK
GR_ROOT={q(str(self.rootfs))}
GR_TOTAL={self.capacity // SECTOR}
GR_KERNEL_START={STARTS[1]}
GR_SYS_DISK={q(str(self.sysdisk))}
GR_STATE={q(str(self.state))}
GR_READY=1
cp() {{
    {'''case "$2" in "$GR_STATE/mbr.new") exit 98 ;; esac''' if crash_before_mbr_backup else ':'}
    command cp "$@"
}}
growroot_device_matches() {{ return 0; }}
growroot_kernel_size() {{
    GR_KERNEL_SIZE=$(cat {q(str(self.kernel_size))})
    [ "$GR_KERNEL_SIZE" -le "$GR_SIZE" ] || growroot_fail 'Mock kernel has inconsistent size'
}}
partx() {{
    {'return 1' if busy else ':'}
    truncate -s "$((GR_SIZE * 512))" "$GR_ROOT" || return 1
    printf '%s' "$GR_SIZE" > {q(str(self.kernel_size))}
}}
resize2fs() {{ {'return 1' if resize_fail else 'command resize2fs "$@"'}; }}
growpart() {{
    command growpart "$@"
    code=$?
    {'exit 99' if crash_after_table else 'return "$code"'}
}}
growroot_read_layout
{'growroot_validate_filesystems' if validate else 'GR_UUID=$(blkid -p -s UUID -o value "$GR_ROOT")'}
growroot_resize
""")
        return result

    def verify_preserved_and_full(self):
        current = self.partition_table()
        self.assertEqual(current["id"], self.old_table["id"])
        self.assertEqual(current["partitions"][:1], self.old_table["partitions"][:1])
        self.assertEqual(current["partitions"][1]["start"], STARTS[1])
        self.assertEqual(self.boot_digest(), self.boot_hash)
        self.assertEqual(self.uuid(), self.old_uuid)
        root = current["partitions"][1]
        self.assertLessEqual(self.capacity // SECTOR - root["start"] - root["size"], 4096)
        blocks, blocksize = self.fs_size()
        page = os.sysconf("SC_PAGESIZE")
        self.assertEqual(blocks, root["size"] * SECTOR // page * page // blocksize)
        self.assertEqual(run("debugfs", "-R", "cat /keep.txt", self.rootfs).stdout,
                         "Alcard growroot must preserve this ext4 payload.\n")
        self.assertEqual(run("e2fsck", "-fn", self.rootfs, check=False).returncode, 0)
        self.assertIn("state=complete", (self.state / "status").read_text())

    def test_grows_table_and_ext4_then_is_idempotent(self):
        result = self.execute()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.verify_preserved_and_full()
        with self.disk.open("rb") as file:
            before = file.read(SECTOR)
        result = self.execute()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        with self.disk.open("rb") as file:
            self.assertEqual(file.read(SECTOR), before)
        self.verify_preserved_and_full()

    def test_busy_kernel_defers_without_reboot_and_resumes(self):
        result = self.execute(busy=True)
        self.assertEqual(result.returncode, 75, result.stdout + result.stderr)
        self.assertEqual(self.fs_size(), self.old_fs_size)
        self.assertIn("state=pending-reboot", (self.state / "status").read_text())
        self.assertGreater(self.partition_table()["partitions"][1]["size"], PART_SECTORS)
        enlarged = self.partition_table()
        result = self.execute(busy=True)
        self.assertEqual(result.returncode, 75, result.stdout + result.stderr)
        self.assertEqual(self.partition_table(), enlarged)
        self.assertEqual(self.fs_size(), self.old_fs_size)
        result = self.execute()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.verify_preserved_and_full()

    def test_resumes_after_interruption_between_table_and_kernel(self):
        result = self.execute(crash_after_table=True)
        self.assertEqual(result.returncode, 99, result.stdout + result.stderr)
        self.assertEqual(self.fs_size(), self.old_fs_size)
        result = self.execute()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.verify_preserved_and_full()

    def test_interrupted_backup_is_completed_before_any_partition_write(self):
        result = self.execute(crash_before_mbr_backup=True)
        self.assertEqual(result.returncode, 98, result.stdout + result.stderr)
        self.assertEqual(self.partition_table(), self.old_table)
        self.assertTrue((self.state / "table-1234abcd-02.sfdisk").is_file())
        self.assertFalse((self.state / "mbr-1234abcd-02.bin").exists())
        result = self.execute()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual((self.state / "mbr-1234abcd-02.bin").stat().st_size, SECTOR)
        self.verify_preserved_and_full()

    def test_retries_filesystem_after_resize_failure(self):
        result = self.execute(resize_fail=True)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("state=failed", (self.state / "status").read_text())
        self.assertEqual(self.fs_size(), self.old_fs_size)
        result = self.execute()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.verify_preserved_and_full()

    def test_wrong_root_label_cannot_modify_partition_table(self):
        run("debugfs", "-w", "-R", "set_super_value volume_name OTHER", self.rootfs)
        result = self.execute()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(self.partition_table(), self.old_table)
        self.assertEqual(self.boot_digest(), self.boot_hash)

    def test_filesystem_larger_than_kernel_view_fails_before_table_write(self):
        self.kernel_size.write_text(str(PART_SECTORS // 2))
        result = self.execute()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Filesystem is larger", result.stderr)
        self.assertEqual(self.partition_table(), self.old_table)


if __name__ == "__main__":
    unittest.main(verbosity=2)
