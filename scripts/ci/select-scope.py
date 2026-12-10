#!/usr/bin/env python3
"""Validate the requested manual CI mode and record its source revision."""

import json
import os
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[2]


def choose_scope(event_name, mode, baseline):
    if event_name != "workflow_dispatch":
        raise ValueError("Alcard CI requires a manual workflow dispatch")
    if mode not in {"static", "source", "acceptance", "hello"}:
        raise ValueError("Manual CI mode must be static, source, acceptance or hello")
    if mode == "hello":
        if not isinstance(baseline, str) or not re.fullmatch(r"[1-9][0-9]{0,19}", baseline):
            raise ValueError("Hello continuation requires a numeric baseline_run")
    elif baseline:
        raise ValueError("baseline_run is only valid for Hello continuation")
    return mode


def main():
    def git(*arguments):
        return subprocess.check_output(["git", *arguments], cwd=ROOT, text=True,
                                       stderr=subprocess.DEVNULL)

    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    scope = choose_scope(os.environ["GITHUB_EVENT_NAME"], os.environ["ALCARD_CI_MODE"],
                         event.get("inputs", {}).get("baseline_run", ""))
    output = ROOT / ".alcard-local/ci"
    output.mkdir(parents=True, exist_ok=True)
    (output / "selection.json").write_text(json.dumps({
        "scope": scope, "reason": "Explicit manual selection", "changed_paths": [],
        "source_sha": git("rev-parse", "HEAD").strip(),
        "source_tree": git("rev-parse", "HEAD^{tree}").strip(),
        "event": os.environ["GITHUB_EVENT_NAME"],
    }, indent=2) + "\n")
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as stream:
        stream.write(f"scope={scope}\n")
    print(f"Selected manual mode {scope}")


if __name__ == "__main__":
    main()
