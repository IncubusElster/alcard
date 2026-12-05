#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise the actual publisher and a cold signed client in disposable repositories."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", type=Path)
    args = parser.parse_args()
    client = args.client.resolve(strict=True)
    root = Path(__file__).resolve().parents[1]
    with tempfile.TemporaryDirectory(prefix="channels-", dir=root / ".alcard-local") as tmp:
        work = Path(tmp)

        def run(*argv, check=True):
            return subprocess.run(argv, cwd=work, check=check, text=True,
                                  capture_output=True, timeout=30)

        def ost(*args, repository="repo"):
            return run("ostree", f"--repo={repository}", *args).stdout.strip()

        # Always use a disposable key, even in a release builder's environment.
        subprocess.run(["python3", root / "tools/atomic-factory-key.py", "key", "key.pub"],
                       check=True, cwd=work,
                       env={k: v for k, v in os.environ.items() if k != "ALCARD_ATOMIC_SIGNING_KEY"})
        ost("init", "--mode=archive")
        ost("init", "--mode=bare-user", repository="cold")
        ost("remote", "add", "--no-gpg-verify", f"--sign-verify=ed25519=file:{work}/key.pub",
            "test", (work / "repo").as_uri(), repository="cold")
        tree = work / "tree/usr"
        (tree / "etc").mkdir(parents=True)
        (tree / "lib").mkdir()
        profiles = ("alcard-shell", "alcard-base", "alcard-console")

        def publish(version):
            alpine = version.split("-")[0]
            series = alpine.rsplit(".", 1)[0]
            (tree / "etc/alpine-release").write_text(alpine + "\n")
            (tree / "lib/os-release").write_text(f"VERSION_ID={version}\n")
            for profile in profiles:
                (tree / "lib/profile").write_text(profile)
                ost("commit", "-b", "input", "--tree=dir=tree", "-s", "fixture",
                    f"--add-metadata-string=version={version}")
                run(client, "compose", "publish", "repo", f"releases/v5/alpine-{series}/{profile}",
                    "input", "key")

        def check(channel, version):
            tips = []
            for profile in profiles:
                ref = f"releases/v5/channels/{channel}/{profile}"
                ost("pull", "--depth=-1", "test", ref, repository="cold")
                rev = f"test:{ref}"
                assert ost("show", "--print-metadata-key=version", rev, repository="cold") == repr(version)
                assert ost("cat", rev, "/usr/lib/profile", repository="cold") == profile
                assert repr(ref) in ost("show", "--print-metadata-key=ostree.ref-binding", rev, repository="cold")
                tips.append(ost("rev-parse", rev, repository="cold"))
            return tips

        publish("3.25.0-rc1")
        check("dev", "3.25.0-rc1")
        assert "/stable/" not in ost("refs") and "/3.25/" not in ost("refs")
        publish("3.25.0-r1")
        stable = check("stable", "3.25.0-r1")
        check("3.25", "3.25.0-r1")
        publish("3.25.0-rc2")
        dev = check("dev", "3.25.0-rc2")
        assert check("stable", "3.25.0-r1") == stable
        publish("3.26.0-rc1")
        check("dev", "3.26.0-rc1")
        assert check("stable", "3.25.0-r1") == stable
        publish("3.26.0-r1")
        latest = check("stable", "3.26.0-r1")
        for profile, parent in zip(profiles, stable):
            assert ost("rev-parse", f"releases/v5/channels/stable/{profile}^") == parent
        for profile, parent in zip(profiles, dev):
            assert ost("rev-parse", f"releases/v5/channels/dev/{profile}^") == parent
        publish("3.25.1-r1")
        pinned = check("3.25", "3.25.1-r1")
        publish("3.25.1-r1")
        assert check("3.25", "3.25.1-r1") == pinned
        assert check("stable", "3.26.0-r1") == latest
        assert run(client, "compose", "publish", "repo", "releases/v5/channels/dev/alcard-console",
                   "input", "key", check=False).returncode != 0
        ost("fsck")
        print("PASS: RC isolation, 3 profiles, signed cold pulls, stable rollover, pinned maintenance and retry")


if __name__ == "__main__":
    main()
