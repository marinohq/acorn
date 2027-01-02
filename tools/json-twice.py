#!/usr/bin/env python3
"""Fails when a JSON file of the repository has the same key twice in one place.

Programs keep the last one and drop the other without a word. That way a package lost what it needs.
"""
import json
import os
import subprocess
import sys


def twice(text):
    """The keys that are there more than once. Raises ValueError when it isn't JSON."""
    found = []

    def once(pairs):
        names = [name for name, _ in pairs]
        found.extend(sorted({n for n in names if names.count(n) > 1}))
        return dict(pairs)

    json.loads(text, object_pairs_hook=once)
    return found


def ours():
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "*.json"],
        capture_output=True,
        text=True,
    )
    if listed.returncode == 0:
        # One that was deleted stays in the list until the next commit.
        return [path for path in listed.stdout.split("\0") if os.path.isfile(path)]
    # In the container, a second working copy has no git: that is in a folder outside of it.
    skip = {".git", "node_modules", "target", "dist", "localspace"}
    found = []
    for folder, below, names in os.walk("."):
        below[:] = [name for name in below if name not in skip]
        found += [os.path.join(folder, name) for name in names if name.endswith(".json")]
    return found


def main():
    assert twice('{"a":{"b":1,"b":2}}') == ["b"], "this check finds nothing any more"
    files = sys.argv[1:] or ours()
    assert files, "no JSON file found: started in the wrong folder?"
    bad = 0
    for path in files:
        with open(path, encoding="utf-8") as file:
            try:
                keys = twice(file.read())
            except ValueError as error:
                # Not skipped: a broken file would otherwise never be checked again.
                print(f"{path} can't be read as JSON: {error}", file=sys.stderr)
                bad = 1
                continue
        for key in keys:
            print(f'{path}: "{key}" is there twice', file=sys.stderr)
            bad = 1
    return bad


if __name__ == "__main__":
    sys.exit(main())
