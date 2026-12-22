#!/usr/bin/env python3
"""Writes the license notices of everything a release file contains besides cozzle's own code.

    scripts/third-party-notices.py <output file> <target> [<target>...]

The list comes from the locked dependency graph of each target, dev-dependencies left out. Crates that only run
while building stay in, because some of them write code into the program. The texts come from the crates
themselves; packaging/notices adds what a crate leaves out and what no crate stands for. Nothing is downloaded
besides the locked crates, and the same input gives the same bytes. An unknown license or a missing text fails.
"""

import fnmatch
import json
import os
import re
import subprocess
import sys
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXTRA = os.path.join(ROOT, "packaging", "notices")
# Every crate that can be in a release; the workflow turns this feature on for one target only.
FEATURES = "chromium-engine"
TEXT = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense|ofl|authors)([-_.].*)?$", re.I)
CODE = (".rs", ".py", ".html", ".svg", ".toml", ".json", ".sh")
# Folders of a crate whose files are not part of a build.
UNUSED = {"tests", "test", "examples", "benches", "fuzz", "scripts", "node_modules", "docs", "target", ".git"}


def packages(target, manifest):
    """The packages in a build for `target`, by id."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    command += ["--manifest-path", manifest]
    if manifest == os.path.join(ROOT, "Cargo.toml"):
        command += ["--features", FEATURES]
    meta = json.loads(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)
    known = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = meta["resolve"]["root"]
    found, todo = {}, [root]
    while todo:
        package = todo.pop()
        if package in found:
            continue
        found[package] = known[package]
        for dep in nodes[package]["deps"]:
            if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    del found[root]
    return found


def read(path):
    with open(path, encoding="utf-8", errors="replace") as file:
        lines = [line.rstrip() for line in file.read().lstrip("\ufeff").splitlines()]
    return "\n".join(lines).strip("\n")


def texts(folder):
    """The license files in a crate, with those of the code it bundles."""
    found = []
    for at, folders, files in os.walk(folder):
        folders[:] = sorted(f for f in folders if f not in UNUSED)
        found += [os.path.join(at, f) for f in sorted(files) if TEXT.match(f) and not f.lower().endswith(CODE)]
    return [text for text in map(read, found) if text]


def extra_texts(entry):
    return [read(os.path.join(EXTRA, name)) for name in entry["files"]]


def collect(targets):
    """(name, version, license, link, note, texts) of each package and bundled component."""
    with open(os.path.join(EXTRA, "extra.toml"), "rb") as file:
        extra = tomllib.load(file)
    crates = {}
    for target in targets:
        crates.update(packages(target, os.path.join(ROOT, "Cargo.toml")))
    rows, problems, used = [], [], set()
    for package in crates.values():
        name, version = package["name"], package["version"]
        entry = next((e for e in extra["crate"] if any(fnmatch.fnmatchcase(name, n) for n in e["names"])), {})
        own = texts(os.path.dirname(package["manifest_path"]))
        # Only for a crate without its own text, so an entry never hides what the crate says.
        if not own and entry.get("files"):
            own = extra_texts(entry)
            used.update(entry["files"])
        license = package["license"] or entry.get("license")
        if not license:
            problems.append(f"{name} {version}: no license; add it to packaging/notices/extra.toml")
        if not own:
            problems.append(f"{name} {version} ({license}): no license text; add it to packaging/notices")
        note = entry.get("note", "")
        if package["source"] is None and not note:
            problems.append(f"{name} {version}: a changed copy in vendor/ needs a note about the changes")
        rows.append((name, version, license or "?", package["repository"] or "", note, own))
    for part in extra["component"]:
        if any(fnmatch.fnmatchcase(t, pattern) for t in targets for pattern in part.get("targets", ["*"])):
            rows.append((part["name"], part.get("version", ""), part["license"], part["link"], "", extra_texts(part)))
    if problems:
        sys.exit("third-party-notices: " + "\nthird-party-notices: ".join(sorted(problems)))
    return sorted(rows)


def render(rows):
    out = [
        "Third-party notices for cozzle",
        "",
        "cozzle itself is under the MIT license (see LICENSE). It contains the software listed here, each part",
        "under its own license. The full texts follow the list; [n] is the number of a text.",
        "",
    ]
    numbers = {}
    for name, version, license, link, note, own in rows:
        marks = "".join(f"[{numbers.setdefault(text, len(numbers) + 1)}]" for text in dict.fromkeys(own))
        out.append(" ".join(part for part in (name, version, "-", license, link, marks) if part))
        if note:
            out.append(f"    {note}")
    for text, number in numbers.items():
        out += ["", "=" * 100, f"[{number}]", "", text]
    return "\n".join(out) + "\n"


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    rows = collect(sys.argv[2:])
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as file:
        file.write(render(rows))
    print(f"third-party-notices: {len(rows)} parts in {sys.argv[1]}")


if __name__ == "__main__":
    main()
