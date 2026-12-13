#!/usr/bin/env python3
"""Exercise package identity changes, stale pins and non-executable metadata."""

from pathlib import Path
import json
import shutil
import subprocess
import sys
import tempfile

from package_metadata import Catalog, GROUPS, ROOT


def rejected(root, message):
    try:
        Catalog(root)
    except ValueError as error:
        assert message in str(error), error
    else:
        raise AssertionError("Invalid package metadata was accepted")


def main():
    current = Catalog()
    assert len(GROUPS["user"]) == len(set(GROUPS["user"])) == 14
    with tempfile.TemporaryDirectory(prefix="alcard-package-metadata-") as directory:
        root = Path(directory)
        shutil.copytree(ROOT / "packaging/apk", root / "packaging/apk")
        for filename in ("alcairn-aports.rev", "alcairn-aports.lock.json", "alcairn-base.lock.json"):
            shutil.copy(ROOT / "packaging" / filename, root / "packaging")
        base = json.loads((root / "packaging/alcairn-base.lock.json").read_text())
        for field, lines in (("revision", [base["revision"]]),
                             ("alpine_series", [base["profile"]["alpine_series"]]),
                             ("deployment", base["profile"]["deployment"])):
            output = subprocess.check_output(
                [sys.executable, ROOT / "tools/package_metadata.py", "--root", root,
                 "alcairn-base", field], text=True)
            assert output.splitlines() == lines
        atomic = Catalog(root)
        session = atomic["alcard-desktop-shell"]
        for name in ("alcard-shell", "alcard-lock", "alcard-polkit-agent", "alcard-files", "alcard-store", "alcard-settings-gui"):
            assert atomic[name].pin in session.dependencies
        lock_path = root / "packaging/alcairn-aports.lock.json"
        locked = json.loads(lock_path.read_text())
        del locked["packages"]["alcard-camera"]
        lock_path.write_text(json.dumps(locked))
        try:
            Catalog(root)
        except ValueError as error:
            assert "package owners" in str(error)
        else:
            raise AssertionError("Incomplete Atomic lock fell back to a legacy recipe")

        shutil.copy(ROOT / "packaging" / lock_path.name, lock_path)
        recipes = root / "packaging/apk"
        duplicate = recipes / "alcard-camera/APKBUILD"
        duplicate.parent.mkdir(exist_ok=True)
        duplicate.touch()
        rejected(root, "Duplicate local APKBUILD")
        duplicate.unlink()

        # The VM must reject a stale APK even if the artifact has the right count.
        artifacts = root / "artifacts"
        artifacts.mkdir()
        for name in GROUPS["user"]:
            repo = "alcairn" if name in current.aports else "alcard"
            directory = artifacts / repo / "aarch64"
            directory.mkdir(parents=True, exist_ok=True)
            (directory / current[name].filename).touch()
        check = [sys.executable, ROOT / "tools/package_metadata.py", "--root", root,
                 "check-archives", "user", artifacts]
        subprocess.run(check, check=True)
        (artifacts / "alcairn/aarch64" / current["alcard-hello"].filename).rename(
            artifacts / "alcard/aarch64" / current["alcard-hello"].filename)
        assert subprocess.run(check, capture_output=True).returncode != 0

        # Changing a pinned component must invalidate the old desktop dependency.
        original_lock = lock_path.read_text()
        locked = json.loads(original_lock)
        locked["packages"]["alcard-lock"]["pkgrel"] = "999"
        lock_path.write_text(json.dumps(locked))
        rejected(root, "stale dependency alcard-lock=")
        lock_path.write_text(original_lock)
        recipe = recipes / "alcard-keyboard-zero/APKBUILD"
        original = recipe.read_text()

        # Shell syntax is data here. Neither substitutions nor a declaration
        # after an unexpected duplicate can select a different package identity.
        marker = root / "executed"
        recipe.write_text(original.replace("pkgver=" + current["alcard-keyboard-zero"].pkgver,
                                           f"pkgver=$(touch {marker})", 1))
        rejected(root, "Shell expressions are not allowed")
        assert not marker.exists()
        recipe.write_text(original + "\npkgrel=99\n")
        rejected(root, "Expected one pkgrel assignment")
        recipe.write_text(original)

        # A copied checkout is self-contained: it reads its own recipes rather
        # than the caller's checkout. No package declarations are imported from
        # the running host's APK database.
        assert Catalog(root).manifest() == current.manifest()
        output = subprocess.check_output(
            [sys.executable, str(ROOT / "tools/package_metadata.py"),
             "--root", str(root), "pin", "--group", "user"], text=True)
        assert output.splitlines() == [current[name].pin for name in GROUPS["user"]]

        # The real installed-system verifier must still reject an old package,
        # even when its name and the complete base package set are present.
        database = root / "rootfs/usr/lib/apk/db/installed"
        database.parent.mkdir(parents=True)
        database.write_text("\n\n".join(
            f"P:{name}\nV:{'0-stale' if name == 'alcard-hello' else current[name].version}"
            for name in (*GROUPS["base"], *GROUPS["graphical"], *GROUPS["shell"])) + "\n")
        result = subprocess.run(
            [sys.executable, str(ROOT / "tools/verify-session-install.py"),
             "--root", str(root / "rootfs"), "--source", str(root)],
            text=True, capture_output=True)
        assert result.returncode != 0
        assert f"Expected {current['alcard-hello'].pin}, got 0-stale" in result.stderr, result.stderr
    print("PASS: APK owners, archives and dependencies agree; stale pins, shell expressions and duplicates fail; copied-checkout metadata is self-contained")


if __name__ == "__main__":
    main()
