#!/usr/bin/env python3
"""Writes the license notices of the crates and other components in a release file.

    scripts/third-party-notices.py <output file> <target> [<target>...]
    scripts/third-party-notices.py --sbom <CycloneDX file>    completes the bill of materials with the same data
    scripts/third-party-notices.py --check                    tests this script and every release target

The list comes from the locked dependency graph of each target, dev-dependencies left out. Crates that only run
while building stay in, because some of them write code into the program. The texts come from the crates
themselves; packaging/notices adds what a crate leaves out and what no crate stands for. Nothing is downloaded
besides the locked crates, and the same input gives the same bytes. An unknown license, one that deny.toml does not
allow or a missing text fails.
"""

import fnmatch
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXTRA = os.path.join(ROOT, "packaging", "notices")
# Every crate that can be in a release; the workflow turns this feature on for one target only.
FEATURES = "chromium-engine"
TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
]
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


def load(*path):
    with open(os.path.join(ROOT, *path), "rb") as file:
        return tomllib.load(file)


def allows(expression, allowed):
    """Whether the SPDX expression can be met with the `allowed` licenses. `/` is the old way to write OR."""
    words = re.findall(r"[()]|[^\s()/]+|/", expression) + [""]

    def term():
        word = words.pop(0)
        if word == "(":
            met = either()
            if words.pop(0) != ")":
                raise ValueError(expression)
            return met
        if words[0].upper() == "WITH":
            words.pop(0)
            word += " WITH " + words.pop(0)
        return word in allowed

    def both():
        met = term()
        while words[0].upper() == "AND":
            words.pop(0)
            met = term() and met
        return met

    def either():
        met = both()
        while words[0] == "/" or words[0].upper() == "OR":
            words.pop(0)
            met = both() or met
        return met

    met = either()
    return met and words == [""]


def collect(crates, targets, extra, deny):
    """(name, version, license, link, note, texts) of each crate and bundled component."""
    rows, problems = [], []

    def add(name, version, license, link, note, own):
        allowed = set(deny["licenses"]["allow"])
        for exception in deny["licenses"].get("exceptions", []):
            if exception["crate"] == name:
                allowed.update(exception["allow"])
        if not license:
            problems.append(f"{name} {version}: no license; add it to packaging/notices/extra.toml")
        elif not allows(license, allowed):
            problems.append(f"{name} {version}: deny.toml does not allow {license}")
        if not own:
            problems.append(f"{name} {version}: no license text; add it to packaging/notices")
        rows.append((name, version, license or "", link or "", note, own))

    for package in crates.values():
        name, version = package["name"], package["version"]
        entries = (e for e in extra["crate"] if e.get("version", version) == version)
        entry = next((e for e in entries if any(fnmatch.fnmatchcase(name, n) for n in e["names"])), {})
        # The crate's own text first, so an entry never hides what the crate says.
        own = texts(os.path.dirname(package["manifest_path"])) or (extra_texts(entry) if "files" in entry else [])
        note = entry.get("note", "")
        if package["source"] is None and not note:
            problems.append(f"{name} {version}: a changed copy in vendor/ needs a note about the changes")
        add(name, version, package["license"] or entry.get("license"), package["repository"], note, own)
    for part in extra["component"]:
        if set(targets) & set(part.get("targets", TARGETS)):
            add(part["name"], part.get("version", ""), part["license"], part["link"], "", extra_texts(part))
    if problems:
        raise SystemExit("third-party-notices: " + "\nthird-party-notices: ".join(sorted(problems)))
    return sorted(rows)


def check_engine(crates, extra):
    """The engine's version is written by hand; a raised crate must not leave the old one in the notices."""
    crate = next(p["version"] for p in crates.values() if p["name"] == "ghostty-vt-sys")
    listed = next(part["version"] for part in extra["component"] if part["name"] == "libghostty-vt")
    if not crate.endswith(f"ghostty-vt.{listed}"):
        raise SystemExit(f"third-party-notices: extra.toml lists libghostty-vt {listed}, the crate is {crate}")


def build(targets):
    crates = {}
    for target in targets:
        crates.update(packages(target, os.path.join(ROOT, "Cargo.toml")))
    extra = load("packaging", "notices", "extra.toml")
    check_engine(crates, extra)
    return collect(crates, targets, extra, load("deny.toml"))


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


def complete_sbom(bom, extra):
    """Names the licenses `cargo cyclonedx` calls Unknown and adds the code that no crate stands for."""
    named = {name: entry["license"] for entry in extra["crate"] if "license" in entry for name in entry["names"]}
    for component in bom["components"]:
        for choice in component.get("licenses", []):
            license = choice.get("license", {})
            if license.get("name") == "Unknown":
                if component["name"] not in named:
                    raise SystemExit(f"third-party-notices: {component['name']} has an unknown license in the SBOM")
                del license["name"]
                license["id"] = named[component["name"]]
    for part in extra["component"]:
        component = {"type": "library", "bom-ref": "component:" + part["name"], "name": part["name"]}
        if "version" in part:
            component["version"] = part["version"]
        component["licenses"] = [{"expression": part["license"]}]
        component["externalReferences"] = [{"type": "website", "url": part["link"]}]
        bom["components"].append(component)


def check():
    deny = {"licenses": {"allow": ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception"],
                         "exceptions": [{"crate": "font", "allow": ["OFL-1.1"]}]}}
    allowed = set(deny["licenses"]["allow"])
    for expression in ["MIT", "MIT/GPL-3.0", "GPL-3.0 OR MIT", "(MIT OR X) AND Apache-2.0", "Apache-2.0 WITH LLVM-exception"]:
        assert allows(expression, allowed), expression
    for expression in ["GPL-3.0", "MIT AND GPL-3.0", "(MIT OR X) AND GPL-3.0", "MIT WITH GPL-exception", "MIT Apache-2.0"]:
        assert not allows(expression, allowed), expression

    with tempfile.TemporaryDirectory() as folder:
        def crate(name, license, text=True, source="registry"):
            at = os.path.join(folder, name)
            os.makedirs(at, exist_ok=True)
            if text:
                with open(os.path.join(at, "LICENSE"), "w", encoding="utf-8") as file:
                    file.write(f"text of {name}\n")
            return {name: {"name": name, "version": "1.0.0", "license": license, "repository": None, "source": source,
                           "manifest_path": os.path.join(at, "Cargo.toml")}}

        def run(crates, entries=(), parts=()):
            try:
                return collect(crates, TARGETS[:1], {"crate": list(entries), "component": list(parts)}, deny)
            except SystemExit as error:
                return str(error)

        assert run(crate("good", "MIT"))[0][5] == ["text of good"]
        assert "no license;" in run(crate("unnamed", None))
        assert run(crate("unnamed", None), [{"names": ["unnamed"], "license": "MIT"}])[0][2] == "MIT"
        assert "no license text" in run(crate("silent", "MIT", text=False))
        assert "does not allow GPL-3.0" in run(crate("copyleft", "GPL-3.0"))
        assert "does not allow OFL-1.1" in run(crate("other", "OFL-1.1"))
        assert isinstance(run(crate("font", "OFL-1.1")), list)
        assert "needs a note" in run(crate("vendored", "MIT", source=None))
        part = {"name": "engine", "license": "GPL-3.0", "link": "https://example.com", "files": []}
        assert "does not allow GPL-3.0" in run({}, parts=[part]) and "no license text" in run({}, parts=[part])
        assert run({}, parts=[part | {"targets": TARGETS[1:]}]) == []

    engine = {"component": [{"name": "libghostty-vt", "version": "1.0.1"}]}
    check_engine({"x": {"name": "ghostty-vt-sys", "version": "0.9.0+ghostty-vt.1.0.1"}}, engine)
    try:
        check_engine({"x": {"name": "ghostty-vt-sys", "version": "0.10.0+ghostty-vt.1.1.0"}}, engine)
    except SystemExit:
        pass
    else:
        raise AssertionError("an outdated engine version passed")

    bom = {"components": [{"name": "a", "licenses": [{"license": {"name": "Unknown", "text": {"content": "t"}}}]}]}
    part = {"name": "engine", "version": "1", "license": "MIT", "link": "https://example.com"}
    complete_sbom(bom, {"crate": [{"names": ["a"], "license": "MIT"}], "component": [part]})
    assert bom["components"][0]["licenses"] == [{"license": {"text": {"content": "t"}, "id": "MIT"}}]
    assert bom["components"][1]["name"] == "engine"
    try:
        complete_sbom({"components": [{"name": "b", "licenses": [{"license": {"name": "Unknown"}}]}]}, {"crate": [], "component": []})
    except SystemExit:
        pass
    else:
        raise AssertionError("an unknown license in the SBOM passed")

    for target in TARGETS:
        print(f"third-party-notices: {target}: {len(build([target]))} parts, all with a license and its text")


def main():
    args = sys.argv[1:]
    if args == ["--check"]:
        check()
    elif len(args) == 2 and args[0] == "--sbom":
        with open(args[1], encoding="utf-8") as file:
            bom = json.load(file)
        complete_sbom(bom, load("packaging", "notices", "extra.toml"))
        with open(args[1], "w", encoding="utf-8", newline="\n") as file:
            json.dump(bom, file, indent=2, ensure_ascii=False)
            file.write("\n")
    elif len(args) >= 2 and not args[0].startswith("-"):
        rows = build(args[1:])
        with open(args[0], "w", encoding="utf-8", newline="\n") as file:
            file.write(render(rows))
        print(f"third-party-notices: {len(rows)} parts in {args[0]}")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
