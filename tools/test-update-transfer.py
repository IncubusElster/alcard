#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Test the native pull adapter against slow and stalled localhost HTTP in a disposable sysroot."""
import argparse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    helper = parser.parse_args().helper.resolve(strict=True)
    stall = threading.Event()
    finish = threading.Event()

    class Handler(SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def copyfile(self, source, target):
            if stall.is_set():
                target.write(source.read(8))
                target.flush()
                finish.wait(60)
                return
            while block := source.read(8192):
                target.write(block)
                if self.path.endswith(".filez"):
                    # Concurrent downloads must outlast the native progress interval.
                    time.sleep(0.18)

    with tempfile.TemporaryDirectory(prefix="alcard-http-") as tmp:
        work = Path(tmp)
        vendor = work / "vendor"
        env = dict(os.environ, OSTREE_SYSROOT=str(work / "sysroot"))
        def ost(*args):
            subprocess.run(["ostree", *args], env=env, cwd=work, check=True, capture_output=True)

        (work / "tree/usr/etc/apk").mkdir(parents=True)
        (work / "tree/usr/etc/apk/world").write_text("base\n")
        (work / "tree/usr/lib/apk/db").mkdir(parents=True)
        (work / "tree/usr/lib/apk/db/installed").write_text("P:fixture\n")
        for i in range(16):
            (work / f"tree/{i}").write_bytes(os.urandom(150000))
        ost("--repo=vendor", "init", "--mode=archive")
        ost("--repo=vendor", "commit", "-b", "dev", "-s", "parent", "--tree=dir=tree")
        ost("--repo=vendor", "commit", "-b", "dev", "-s", "test", "--tree=dir=tree")
        ost("--repo=vendor", "summary", "--update")
        (work / "sysroot").mkdir()
        ost("admin", "init-fs", "--modern", str(work / "sysroot"))
        server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=str(vendor)))
        threading.Thread(target=server.serve_forever, daemon=True).start()

        def pull(repo, mode, ref="dev"):
            if not (work / repo).exists():
                ost(f"--repo={repo}", "init", "--mode=bare-user")
                ost(f"--repo={repo}", "remote", "add", "--no-gpg-verify", "test",
                    f"http://127.0.0.1:{server.server_port}/")
            return subprocess.run([helper, "pull-progress", str(work / repo), "test", ref, mode],
                                  cwd=work, env=env, text=True, capture_output=True, timeout=45)

        try:
            head = pull("head", "commit")
            assert head.returncode == 0, head.stderr
            assert any(json.loads(row)["bytes"] > 0 for row in head.stdout.splitlines())
            objects = [p for p in (work / "head/objects").rglob("*") if p.is_file()]
            assert len([p for p in objects if p.suffix == ".commit"]) == 1, objects
            assert all(p.suffix in (".commit", ".commitmeta") for p in objects), objects
            partial_pull = pull("partial", "solver-config")
            assert partial_pull.returncode == 0, partial_pull.stderr
            ost("--repo=partial", "cat", "test:dev", "/usr/etc/apk/world")
            assert subprocess.run(
                ["ostree", "--repo=partial", "cat", "test:dev", "/0"],
                cwd=work, capture_output=True).returncode != 0
            partial_db = pull("partial", "database")
            assert partial_db.returncode == 0, partial_db.stderr
            ost("--repo=partial", "cat", "test:dev", "/usr/lib/apk/db/installed")
            full = pull("full", "all")
            assert full.returncode == 0, full.stderr
            rows = [json.loads(s) for s in full.stdout.splitlines()]
            assert any(0 < r["bytes"] < rows[-1]["bytes"] for r in rows[:-1]), rows
            missing = pull("missing", "metadata", "missing-branch")
            assert missing.returncode and "missing-branch" in missing.stderr, missing.stderr
            stall.set()
            start = time.monotonic()
            failed = pull("stalled", "metadata")
            elapsed = time.monotonic() - start
            assert failed.returncode and elapsed < 40, (elapsed, failed.stderr)
            stall.clear()
            finish.set()
            retry = pull("stalled", "metadata")
            assert retry.returncode == 0, retry.stderr
            print(f"PASS: APK subpaths, retry after interruption, {len(rows)} transfer events, missing ref, stalled HTTP failed in {elapsed:.1f}s")
            print("Missing ref:", missing.stderr.strip(), "\nStalled transfer:", failed.stderr.strip())
        finally:
            finish.set()
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main()
