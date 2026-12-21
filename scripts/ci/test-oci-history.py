#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise publication and paging policy without registry credentials."""
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch


def module(name):
    path = Path(__file__).resolve().parents[2] / "tools" / (name + ".py")
    spec = importlib.util.spec_from_file_location(name, path)
    obj = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(obj)
    return obj


guard = module("oci-guard")
catalog = module("oci-history")


class History(unittest.TestCase):
    def test_thousand_release_chain(self):
        tip = 1000
        ref = "releases/v5/channels/dev/alcard-shell"
        pins = {f"{v:064x}": f"{v+1000:064x}" for v in range(1, tip)}

        def ostree(args, **kwargs):
            if args[2] == "rev-parse":
                return f"{tip:064x}"
            v = int(args[-1], 16)
            if args[2] == "sign":
                return ""
            if args[3].endswith("ref-binding"):
                return repr([ref])
            if args[3].endswith("version"):
                return repr(f"3.25.1-rc{v}")
            return f"Parent: {v-1:064x}" if v > 1 else ""

        out = []
        with patch.object(catalog.subprocess, "check_output", new=ostree):
            while tip > 1:
                raw = catalog.history("repo", ref, "key", pins)
                page = json.loads(raw)
                self.assertLessEqual(len(raw), 100000)
                self.assertTrue(0 < len(page) <= 64)
                out.extend(int(e["commit"], 16) for e in page)
                tip = out[-1]
        self.assertEqual(out, list(range(999, 0, -1)))

    def test_resume_only_verified_parent_or_same_digest(self):
        old = "sha256:" + "1" * 64
        new = "sha256:" + "2" * 64
        labels = {"org.alcairn.target": "board", "org.alcairn.architecture": "aarch64",
                  "org.alcairn.branch": "branch"}
        previous = {**labels, "ostree.commit": "a" * 64, "org.opencontainers.image.version": "v1"}
        labels["org.alcairn.history"] = json.dumps([dict(version="v1", commit="a" * 64, digest=old[7:])])
        head = "docker://registry/image:dev"
        registry = {"layout": (new, labels), head: (old, previous), head + "-v1": (old, previous)}
        args = ("layout", "registry/image", "dev", "v2", new, "key")
        with patch.object(guard, "inspect", lambda name, optional=False: registry.get(name, (None, None))), \
                patch.object(guard, "verify") as verify:
            guard.guard(*args)
            verify.assert_called_with("registry/image", old, "key")
            with self.assertRaises(ValueError):
                guard.guard(*args, promotion=True)
            registry[head + "-v2"] = (old, previous)
            with self.assertRaises(ValueError):
                guard.guard(*args)
            registry[head + "-v2"] = registry["docker://registry/image:v2"] = registry["layout"]
            guard.guard(*args, promotion=True)
            verify.assert_called_with("registry/image", new, "key")
            registry[head] = registry["layout"]
            guard.guard(*args, promotion=True)
            registry[head] = ("sha256:" + "3" * 64, {})
            with self.assertRaises(ValueError):
                guard.guard(*args)
            registry[head] = registry["layout"]
            verify.side_effect = ValueError("unsigned ancestor")
            with self.assertRaisesRegex(ValueError, "unsigned"):
                guard.guard(*args)
            del registry[head + "-v1"]
            with self.assertRaisesRegex(ValueError, "historical"):
                guard.guard(*args)


if __name__ == "__main__":
    unittest.main()
