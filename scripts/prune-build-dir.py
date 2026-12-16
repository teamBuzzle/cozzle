#!/usr/bin/env python3
"""Keep cozzle's own files in the shared cargo build directory small.

    scripts/prune-build-dir.py [--dry-run] [<build-dir>]
    scripts/prune-build-dir.py --test

Every worktree gets its own copy of cozzle's programs there (.claude/settings.json), so the folder
would grow with each worktree. This removes copies that nobody built for a day, then the oldest ones
until the rest fits in 10 GB. Copies younger than two hours stay: their tests may still run.
Dependencies are shared and stay; scripts/clean-dev.sh clears the whole folder when it is too large.
Removing a copy is safe: cargo builds it again. A profile folder that cargo is using is skipped.
Standard library only; macOS and Linux.
"""

import fcntl
import os
import re
import shutil
import sys
import tempfile
import time
from pathlib import Path

DAY, BUSY, LIMIT = 24 * 3600, 2 * 3600, 10 * 1000**3
HASH = re.compile(r"-([0-9a-f]{16})(?=$|\.)")
INCREMENTAL = re.compile(r"-[0-9a-z]{13}$")
LOCK = ".cargo-build-lock"


def size(path):
    if path.is_symlink() or not path.is_dir():
        return path.lstat().st_blocks * 512
    return sum(size(child) for child in path.iterdir())


def own_copies(profile):
    """Lists of paths, one list per compiled unit of the cozzle package."""
    units = {}
    for mark in (profile / ".fingerprint").glob("cozzle-*"):
        units[mark.name[-16:]] = [mark]
    names = set()
    for folder in ("deps", "build"):
        for path in (profile / folder).glob("*-*"):
            found = HASH.search(path.name)
            if found and found.group(1) in units:
                units[found.group(1)].append(path)
                names.add(path.name[: found.start()].removeprefix("lib"))
    # rustc's incremental folders have a hash of their own; the crate name tells whose they are.
    for path in (profile / "incremental").glob("*-*"):
        found = INCREMENTAL.search(path.name)
        if found and path.name[: found.start()] in names:
            units[path.name] = [path]
    return list(units.values())


def prune(root, dry_run=False, now=None, limit=LIMIT):
    """Remove old copies. Returns (bytes removed, bytes kept)."""
    now = now or time.time()
    locks, copies = [], []
    try:
        for mark in sorted([*root.glob("*/.fingerprint"), *root.glob("*/*/.fingerprint")]):
            # Cargo holds this lock while it builds in the folder.
            lock = open(mark.parent / LOCK, "a")
            locks.append(lock)
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except OSError:
                print(f"prune-build-dir: {mark.parent} is in use, skipped")
                continue
            for paths in own_copies(mark.parent):
                age = now - max(path.lstat().st_mtime for path in paths)
                copies.append((age, sum(size(path) for path in paths), paths))
        removed, kept = 0, sum(copy[1] for copy in copies)
        for age, bytes_, paths in sorted(copies, key=lambda copy: -copy[0]):
            if age < BUSY or (age < DAY and kept <= limit):
                break
            removed, kept = removed + bytes_, kept - bytes_
            for path in [] if dry_run else paths:
                shutil.rmtree(path) if path.is_dir() and not path.is_symlink() else path.unlink()
        return removed, kept
    finally:
        for lock in locks:
            lock.close()


def test():
    with tempfile.TemporaryDirectory() as folder:
        root, now = Path(folder), time.time()
        profile = root / "release"

        def unit(name, number, hours):
            key = f"{number:016x}"
            for path in (profile / ".fingerprint" / f"{name}-{key}" / "dep", profile / "deps" / f"{name}-{key}.o"):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"x" * 8192)
                for changed in (path, path.parent):
                    os.utime(changed, (now - hours * 3600,) * 2)
            return profile / "deps" / f"{name}-{key}.o"

        old, middle, new = unit("cozzle", 1, 30), unit("cozzle", 2, 5), unit("cozzle", 3, 1)
        dependency = unit("serde", 4, 900)
        prune(root, dry_run=True, now=now)
        assert old.exists()
        prune(root, now=now)
        assert not old.exists() and middle.exists() and new.exists() and dependency.exists()
        with open(profile / LOCK) as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            prune(root, now=now, limit=0)
            assert middle.exists(), "cargo is building"
        # Over the limit: the oldest goes, one that may be running stays.
        prune(root, now=now, limit=0)
        assert not middle.exists() and new.exists() and dependency.exists()
    print("ok")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--test"]:
        test()
        sys.exit()
    dry_run = "--dry-run" in args
    args = [arg for arg in args if arg != "--dry-run"]
    home = os.environ.get("CARGO_HOME") or Path.home() / ".cargo"
    removed, kept = prune(Path(args[0]) if args else Path(home) / "build" / "cozzle", dry_run)
    print(f"prune-build-dir: {'would remove' if dry_run else 'removed'} {removed / 1e9:.1f} GB, {kept / 1e9:.1f} GB of cozzle's own files left")
