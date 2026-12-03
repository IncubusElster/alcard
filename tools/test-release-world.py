"""Regress the layered upgrade failure caused by rc7's stale APK world pins."""
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest

check = runpy.run_path(str(Path(__file__).with_name("check-release-world.py")))["check"]


class ReleaseWorldTest(unittest.TestCase):
    def test_reconcile_project_pins_only(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            db = root / "usr/lib/apk/db/installed"
            world = root / "etc/apk/world"
            db.parent.mkdir(parents=True)
            world.parent.mkdir(parents=True)
            db.write_text("P:alcard-camera\nV:0.1.0-r7\n\nP:linux-rpi\nV:6.18.64-r0\n")
            world.write_text("alcard-keys\nalcard-camera=0.1.0-r6\nlinux-rpi=6.18.64-r0\n")
            with self.assertRaisesRegex(ValueError, "alcard-camera"):
                check(root, False)
            check(root, True)
            check(root, False)
            self.assertEqual(world.read_text(), "alcard-keys\nalcard-camera=0.1.0-r7\nlinux-rpi=6.18.64-r0\n")
            for entry in ("linux-rpi=6.18.63-r0", "alcard-shell=0.1.0-r20"):
                world.write_text(entry + "\n")
                with self.assertRaises(ValueError):
                    check(root, True)
                self.assertEqual(world.read_text(), entry + "\n")


if __name__ == "__main__":
    unittest.main()
