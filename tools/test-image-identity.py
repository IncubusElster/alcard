#!/usr/bin/env python3
"""Credential regressions and real FAT/ext4 provenance/tamper checks.

The optional integration runs only on temporary regular files. --require-tools
turns unavailable filesystem tools into a failure instead of an explicit skip.
"""
import base64
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import uuid

from image_identity import boot_files, checksum, identity, provision, public_key, source_identity, validate_root
from package_metadata import Catalog, GROUPS

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ("mkfs.vfat", "mkfs.ext4", "mcopy", "mdir", "mtype", "debugfs", "e2fsck")
MISSING = [name for name in TOOLS if shutil.which(name) is None]
if "--require-tools" in sys.argv:
    sys.argv.remove("--require-tools")
    if MISSING:
        raise SystemExit("Required image integration tools unavailable: " + ", ".join(MISSING))


def module(name, file):
    spec = importlib.util.spec_from_file_location(name, ROOT / "tools" / file)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


IMAGE = module("image_zero", "image-zero.py")
DEEP = module("verify_image_zero", "verify-image-deep-zero.py")
HASH = "$6$alcardtest$" + "a" * 86


def shadow(password):
    return f"root:{password}:20000:0:99999:7:::\nnobody:!:20000:0:99999:7:::\n"


class Credentials(unittest.TestCase):
    def test_normal_rejects_missing_empty_unlocked_and_duplicate_root(self):
        for text in ("", shadow(""), shadow(HASH), shadow("x"), shadow("!") + shadow("!")):
            with self.subTest(text=text[:5]):
                with self.assertRaises(ValueError):
                    validate_root(text, "normal")
        for value in ("!", "*", "!!", "!" + HASH):
            validate_root(shadow(value), "normal")

    def test_developer_requires_complete_hash_and_explicit_variant(self):
        validate_root(shadow(HASH), "developer")
        for value in ("!", "", "$6$truncated", HASH + "extra", "*" + HASH):
            with self.subTest(value=value[:6]):
                with self.assertRaises(ValueError):
                    validate_root(shadow(value), "developer")
        with self.assertRaises(ValueError):
            validate_root(shadow("!"), "unknown")

    def test_public_key_rejects_private_keys_options_and_malformed_wire_data(self):
        kind = b"ssh-ed25519"
        data = struct.pack(">I", len(kind)) + kind + struct.pack(">I", 32) + bytes(range(32))
        key = "ssh-ed25519 " + base64.b64encode(data).decode()
        self.assertEqual(public_key(key + " user@machine\n"), key + "\n")
        for value in ("-----BEGIN OPENSSH " + "PRIVATE KEY-----", "command=bad " + key,
                      key + "\n" + key, "ssh-rsa " + key.split()[1],
                      "ssh-ed25519 " + base64.b64encode(data[:-1]).decode(),
                      "ssh-ed25519 " + base64.b64encode(data + b"extra").decode()):
            with self.subTest(value=value[:20]):
                with self.assertRaises(ValueError):
                    public_key(value)

    def test_provision_preserves_locked_normal_and_requires_private_hash_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "etc").mkdir()
            path = root / "etc/shadow"
            original = shadow("!")
            path.write_text(original)
            path.chmod(0o600)
            provision(root, "normal")
            self.assertEqual(path.read_text(), original)
            path.write_text(shadow(""))
            provision(root, "normal")
            self.assertEqual(path.read_text(), original)
            password = root / "password.hash"
            password.write_text(HASH + "\n")
            password.chmod(0o644)
            with self.assertRaises(ValueError):
                provision(root, "developer", password)
            password.chmod(0o600)
            provision(root, "developer", password)
            validate_root(path.read_text(), "developer")
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            with self.assertRaises(ValueError):
                provision(root, "normal")

    def test_manifest_records_actual_versions_hashes_and_both_vendor_revisions(self):
        catalog = Catalog()
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory)
            sysroot, boot, repo = (base / name for name in ("sysroot", "boot", "repo"))
            (sysroot / "lib/apk/db").mkdir(parents=True)
            (sysroot / "etc").mkdir()
            (sysroot / "etc/alpine-release").write_text("3.24.4\n")
            repo.mkdir()
            names = ("alcard-keys", "alcard-bootctl", "alcard-kmods-rpi", "alcard-firmware-zero", "alcard-boot-zero",
                     "alcard-bsp-zero", "alcard-board-zero-v5", "alcairn-atomic-init", "apk-ostree", "apk-ostree-oci", *GROUPS["user"])
            installed = catalog.versions(names)
            installed["linux-rpi"] = catalog.kernel_version
            (sysroot / "lib/apk/db/installed").write_text("\n\n".join(
                f"P:{name}\nV:{version}" for name, version in installed.items()))
            for name in names:
                (repo / catalog[name].filename).write_bytes(b"signed-apk-fixture")
            for name in boot_files("v5"):
                target = boot / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"boot-file-fixture")
            before = identity(ROOT, sysroot, boot, repo, "v5", "normal", False)
            self.assertEqual(before["packages"], installed)
            self.assertEqual(before["kernel"]["abi"], catalog.kernel_abi)
            self.assertRegex(before["bsp_revision"], r"^[a-f0-9]{40}$")
            self.assertRegex(before["firmware_revision"], r"^[a-f0-9]{40}$")
            name = "alcard-boot-zero"
            (repo / catalog[name].filename).write_bytes(b"different-apk-bytes")
            after = identity(ROOT, sysroot, boot, repo, "v5", "normal", False)
            self.assertNotEqual(before["local_apks"][name]["sha256"], after["local_apks"][name]["sha256"])
            aports = base / "alcairn"
            aports.mkdir()
            for name in set(names) & catalog.aports.keys():
                filename = catalog[name].filename
                (repo / filename).rename(aports / filename)
            split = identity(ROOT, sysroot, boot, repo, "v5", "normal", False, aports)
            self.assertEqual(split["alcairn_aports_revision"], catalog.aports_revision)
            self.assertEqual(split["local_apks"], after["local_apks"])

    @unittest.skipUnless(shutil.which("git"), "git unavailable for source provenance test")
    def test_source_digest_catches_uncommitted_and_untracked_build_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def git(*args):
                subprocess.run(["git", "-C", directory, *args], check=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            git("init", "-q")
            source = root / "source.c"
            source.write_text("original\n")
            git("add", "source.c")
            git("-c", "user.name=Alcard test", "-c", "user.email=test@example.invalid",
                "commit", "-qm", "fixture")
            before = source_identity(root)
            self.assertFalse(before["dirty"])
            source.write_text("modified\n")
            changed = source_identity(root)
            self.assertTrue(changed["dirty"])
            self.assertEqual(changed["commit"], before["commit"])
            self.assertNotEqual(changed["tree_sha256"], before["tree_sha256"])
            (root / "new-build-input").write_text("new\n")
            self.assertNotEqual(source_identity(root)["tree_sha256"], changed["tree_sha256"])


class UBootPayload(unittest.TestCase):
    def test_ext4_pair_and_packaged_loader_match_fat(self):
        direct = "[all]\narm_64bit=1\nkernel=vmlinuz-rpi\ninitramfs initramfs-rpi followkernel\ninclude alcard.cfg\n"
        config = direct.replace("vmlinuz-rpi", "alcard-uboot.bin").replace(
            "initramfs initramfs-rpi followkernel", "auto_initramfs=0")
        files = {
            "/usr/share/u-boot/rpi_arm64/u-boot.bin": b"u-boot",
            "/usr/share/alcard/boot/boot.scr": b"script",
            "/usr/share/alcard/boot/menu.img": b"menu",
            f"/boot/alcard/{DEEP.ABI}/vmlinuz-rpi": b"kernel",
            f"/boot/alcard/{DEEP.ABI}/initramfs-rpi": b"initramfs",
        }
        class Root:
            def cat(self, path):
                return files[path]
        hashes = {name: hashlib.sha256(data).hexdigest() for name, data in zip(
            ("alcard-uboot.bin", "boot.scr", "alcard-menu.img", "vmlinuz-rpi", "initramfs-rpi"),
            files.values(), strict=True)}
        DEEP.check_uboot_payload(Root(), config, direct, hashes)
        files[f"/boot/alcard/{DEEP.ABI}/initramfs-rpi"] = b"stale initramfs"
        with self.assertRaisesRegex(DEEP.VerificationError, "differs from FAT"):
            DEEP.check_uboot_payload(Root(), config, direct, hashes)
        self.assertEqual(boot_files("v5-lite"), boot_files("v5"))


class FactoryRecovery(unittest.TestCase):
    def test_reserve_uses_its_own_kernel_and_config_after_an_upgrade(self):
        abi = "6.18.66-0-rpi" if DEEP.ABI != "6.18.66-0-rpi" else "6.18.64-0-rpi"
        modules = f"/reserve/usr/lib/modules/{abi}"
        files = {f"{modules}/vmlinuz": b"reserve kernel",
                 f"{modules}/initramfs.img": b"reserve initramfs",
                 f"/reserve/boot/config-{abi}": b"CONFIG_EXT4_FS=y\n"}

        class Root:
            def cat(self, path):
                return files[path]

        hashes = {"vmlinuz-rpi": hashlib.sha256(b"reserve kernel").hexdigest(),
                  "initramfs-rpi": hashlib.sha256(b"reserve initramfs").hexdigest()}
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            config = DEEP.check_factory_kernel(Root(), "/reserve", abi, hashes, temp)
            self.assertEqual(config.read_bytes(), files[f"/reserve/boot/config-{abi}"])
            for name in hashes:
                stale = {**hashes, name: hashlib.sha256(b"active payload").hexdigest()}
                with self.assertRaisesRegex(DEEP.VerificationError, "FAT recovery ABI mismatch"):
                    DEEP.check_factory_kernel(Root(), "/reserve", abi, stale, temp)


@unittest.skipIf(bool(MISSING), "Real image integration unavailable: " + ", ".join(MISSING))
class ImageFiles(unittest.TestCase):
    def test_pack_identity_partition_bounds_and_boot_tamper(self):
        local = ROOT / ".alcard-local"
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="image-contract-", dir=local) as directory:
            work = Path(directory)
            root = work / "rootfs"
            deployed = root / "ostree/deploy/alcard/deploy" / ("1" * 64 + ".0")
            (deployed / "etc").mkdir(parents=True)
            (root / "ostree/alcard-factory").symlink_to(deployed.relative_to(root / "ostree"))
            (root / "boot").mkdir()
            (deployed / "etc/shadow").write_text(shadow("!"))
            profile = "dtoverlay=alcard-zero-v5\ndtoverlay=alcard-bq27220-v5\n"
            (root / "boot/alcard.cfg").write_text(profile)
            root_uuid = str(uuid.uuid4())
            stage = work / "boot"
            for file in boot_files("v5"):
                target = stage / file
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"fixture payload\n")
            (stage / "config.txt").write_text("[all]\ninclude alcard.cfg\n")
            (stage / "cmdline.txt").write_text(f"root=UUID={root_uuid} rootfstype=ext4 rootwait rw\n")
            (stage / "alcard.cfg").write_text(profile)
            identity = {"edition": "atomic", "profile": "v5", "variant": "normal",
                        "boot_sha256": {name: checksum(stage / name) for name in boot_files("v5")}}
            identity_file = work / "identity.json"
            identity_file.write_text(json.dumps(identity))
            (root / "boot/alcard-image.json").write_text(json.dumps(identity))
            image = work / "test.img"
            command = [sys.executable, str(ROOT / "tools/image-zero.py"), "pack",
                       "--work", str(work), "--output", str(image), "--profile", "v5",
                       "--disk-id", "1234abcd", "--root-uuid", root_uuid,
                       "--identity", str(identity_file),
                       "--boot-mib", "32", "--root-mib", "256"]
            classic = dict(identity)
            del classic["edition"]
            identity_file.write_text(json.dumps(classic))
            denied = subprocess.run(command, capture_output=True, text=True)
            self.assertNotEqual(denied.returncode, 0)
            self.assertIn("Atomic image identity", denied.stderr)
            identity_file.write_text(json.dumps(identity))
            # An unlocked normal root must fail before creating a disk.
            (deployed / "etc/shadow").write_text(shadow(HASH))
            denied = subprocess.run(command, capture_output=True, text=True)
            self.assertNotEqual(denied.returncode, 0)
            self.assertIn("locked root", denied.stderr)
            self.assertFalse(image.exists())
            (deployed / "etc/shadow").write_text(shadow("!"))
            built = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(built.returncode, 0, built.stderr)
            manifest = json.loads(image.with_suffix(".json").read_text())
            disk_id, parts = DEEP.get_partitions(image)
            ext4 = work / "inspect.ext4"
            DEEP.extract_partition(image, *parts[1], ext4)
            DEEP.fsck(ext4)
            DEEP.root_metadata(ext4, manifest, disk_id, "v5", parts)
            fs = DEEP.Ext4(ext4)
            self.assertEqual(json.loads(fs.text("/boot/alcard-image.json")), identity)
            self.assertEqual(IMAGE.fat_file(image, manifest["partitions"][0], "vmlinuz-rpi"),
                             (stage / "vmlinuz-rpi").read_bytes())
            manifest["partitions"][1]["sectors"] -= 1
            with self.assertRaisesRegex(DEEP.VerificationError, "partition bounds"):
                DEEP.root_metadata(ext4, manifest, disk_id, "v5", parts)
            replacement = work / "replacement"
            replacement.write_bytes(b"wrong kernel\n")
            subprocess.run(["mcopy", "-o", "-i", f"{image}@@{parts[0][0]}",
                            str(replacement), "::/vmlinuz-rpi"], check=True)
            with self.assertRaisesRegex(DEEP.VerificationError, "BOOT: payload differs"):
                DEEP.check_boot(image, parts, "v5", fs, work, identity, root_uuid)


if __name__ == "__main__":
    unittest.main(verbosity=2)
