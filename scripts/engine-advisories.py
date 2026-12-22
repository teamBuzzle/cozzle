#!/usr/bin/env python3
"""Fails when the terminal engine that cozzle links misses the fix of a published security advisory.

    scripts/engine-advisories.py          checks the pinned engine; prints what is wrong as an issue body
    scripts/engine-advisories.py --test   tests this script without the network

cargo-deny reads RustSec, which covers Rust crates only. The engine (libghostty-vt) is not a crate: the
`ghostty-vt-sys` crate downloads the commit that its GHOSTTY.lock names. This compares that commit with the
advisories the engine's project publishes on GitHub.

How an advisory is judged, for every version range it lists:
- Its fix is a commit or a release (tag). The fix is in when it is an ancestor of the pinned commit.
- Otherwise the range does not matter when the commit that brought the hole in is not an ancestor either.
- Otherwise the check fails: the fix is missing, or it cannot be decided (no fix named, a commit that is gone, a
  fix on another branch). Undecided never counts as fine.

What it cannot see:
- An advisory with a version only is judged by that version's tag, not by the fix itself.
- An advisory can be about a part cozzle does not use, such as the engine project's own app. Such an advisory goes
  into engine-advisories.toml with the reason, after a person has read it. The entry holds for that engine commit
  only, so raising the engine asks for the review again.
- The libraries inside the engine have no commit in GHOSTTY.lock. Any advisory of theirs fails until a person has
  put it into engine-advisories.toml.
- A hole nobody has published an advisory for.

Exit status: 0 fine, 1 something is wrong with the engine, 2 the advisories could not be read. Status 2 is no
finding, but not a pass either. GITHUB_TOKEN is used when set, for its higher request limit; none is needed.
"""

import functools
import json
import os
import re
import subprocess
import sys
import time
import tomllib
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = "ghostty-org/ghostty"
# Linked into the engine. No advisory of theirs can be judged by commit (see above).
INSIDE = ["google/highway", "simdutf/simdutf", "google/wuffs", "jacobsandlund/uucode"]
PAUSES = [5, 20, 60]


class Unreadable(Exception):
    pass


def get(path, pause=time.sleep):
    """GitHub's answer, or None when there is no such thing. Tries again, because most failures pass quickly."""
    token = os.environ.get("GITHUB_TOKEN")
    for wait in [*PAUSES, None]:
        request = urllib.request.Request("https://api.github.com/" + path)
        request.add_header("Accept", "application/vnd.github+json")
        request.add_header("User-Agent", "engine-advisories")
        if token:
            request.add_header("Authorization", "Bearer " + token)
        try:
            with urllib.request.urlopen(request, timeout=30) as answer:
                return json.load(answer)
        except urllib.error.HTTPError as error:
            if error.code == 404:
                return None
            problem = f"HTTP {error.code}"
            if error.headers.get("x-ratelimit-remaining") == "0":
                problem += ", the request limit is used up" + ("" if token else " (GITHUB_TOKEN raises it)")
            elif error.code in (401, 403) and token:
                token = None  # The token may not be for public data; the data needs none.
        except (OSError, ValueError) as error:
            problem = str(error)
        if wait is None:
            raise Unreadable(f"{path}: {problem}")
        print(f"engine-advisories: {path}: {problem}; again in {wait} s", file=sys.stderr)
        pause(wait)


def advisories(repo, get):
    found, page = [], 1
    while True:
        part = get(f"repos/{repo}/security-advisories?state=published&per_page=100&page={page}")
        if part is None:
            raise Unreadable(f"{repo}: no such repository")
        found += [advisory for advisory in part if not advisory.get("withdrawn_at")]
        if len(part) < 100:
            return found
        page += 1


def refs(text):
    """The commits a text names, or else the tags of the versions it names."""
    commits = re.findall(r"\b(?=[0-9a-f]*[a-f])(?=[0-9a-f]*\d)[0-9a-f]{7,40}\b", text or "")
    return commits or ["v" + version for version in re.findall(r"\b\d+\.\d+\.\d+\b", text or "")]


def is_in(ref, pinned, get):
    """Whether `ref` is in the pinned commit's history. None: cannot be decided."""
    answer = get(f"repos/{ENGINE}/compare/{ref}...{pinned}?per_page=1")
    return {"ahead": True, "identical": True, "behind": False}.get((answer or {}).get("status"))


def judge(advisory, pinned, get):
    """What is wrong with the pinned engine by this advisory, or None."""
    ranges = advisory.get("vulnerabilities") or []
    if not ranges:
        return "it names no versions"
    for entry in ranges:
        fixes = [is_in(ref, pinned, get) for ref in refs(entry.get("patched_versions"))]
        if True in fixes:
            continue
        affected = entry.get("vulnerable_version_range") or ""
        start = re.search(r"(?:>=|from)\s*([0-9a-f.]+)", affected)
        if start and [is_in(ref, pinned, get) for ref in refs(start[1])] == [False]:
            continue
        if fixes and None not in fixes:
            return f"the pinned engine does not have the fix ({entry['patched_versions']})"
        return f"cannot be decided (affected: {affected or '?'}; fixed: {entry.get('patched_versions') or '?'})"
    return None


def problems(pinned, reviewed, get):
    found, seen = [], set()
    for repo in [ENGINE, *INSIDE]:
        for advisory in advisories(repo, get):
            seen.add(advisory["ghsa_id"])
            if reviewed.get(advisory["ghsa_id"]) == pinned:
                continue
            wrong = judge(advisory, pinned, get) if repo == ENGINE else "nobody has reviewed it yet"
            if wrong and advisory["ghsa_id"] in reviewed:
                wrong = "it was reviewed for another engine; read it again and correct its entry"
            if wrong:
                link = f"https://github.com/{repo}/security/advisories/{advisory['ghsa_id']}"
                found.append(f"- [{advisory['ghsa_id']}]({link}) ({advisory.get('severity')}): {advisory['summary']}: {wrong}")
    return found, len(seen)


def pinned_commit():
    meta = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"], check=True, stdout=subprocess.PIPE, cwd=ROOT
    ).stdout
    crate = [p for p in json.loads(meta)["packages"] if p["name"] == "ghostty-vt-sys"]
    if len(crate) != 1:
        sys.exit(f"engine-advisories: {len(crate)} versions of ghostty-vt-sys, expected one")
    lock = os.path.join(os.path.dirname(crate[0]["manifest_path"]), "GHOSTTY.lock")
    with open(lock, encoding="utf-8") as file:
        commit = re.search(r"^commit = ([0-9a-f]{40})$", file.read(), re.M)
    if not commit:
        sys.exit(f"engine-advisories: {lock} names no commit")
    return commit[1]


def reviewed_commits():
    """The engine commit each reviewed advisory was checked against."""
    with open(os.path.join(ROOT, "engine-advisories.toml"), "rb") as file:
        entries = tomllib.load(file).get("reviewed", [])
    for entry in entries:
        if not entry.get("reason", "").strip():
            sys.exit(f"engine-advisories: {entry.get('id')} needs a reason in engine-advisories.toml")
        if not re.fullmatch(r"[0-9a-f]{40}", entry.get("commit", "")):
            sys.exit(f"engine-advisories: {entry['id']} needs the full engine commit in engine-advisories.toml")
    return {entry["id"]: entry["commit"] for entry in entries}


def main():
    pinned = pinned_commit()
    try:
        # Many advisories name the same release; without a token GitHub answers only 60 requests an hour.
        found, count = problems(pinned, reviewed_commits(), functools.cache(get))
    except Unreadable as error:
        print(
            f"engine-advisories: could not read GitHub's security advisories ({error}).\n"
            "This says nothing about the engine or this change. Run the job again; see https://www.githubstatus.com.",
            file=sys.stderr,
        )
        return 2
    if found:
        print(f"The pinned terminal engine (commit {pinned}) has open security advisories:\n")
        print("\n".join(found))
        print(
            "\nRaise `ghostty-vt` as `docs/MAINTAINING.md` describes. When an advisory does not concern cozzle, add it "
            "to `engine-advisories.toml` with the reason and the engine commit."
        )
        return 1
    print(f"engine-advisories: {count} advisories, none open for {pinned}", file=sys.stderr)
    return 0


def test():
    history = {"aaaaaa1": "ahead", "bbbbbb2": "behind", "cccccc3": "diverged", "v1.4.0": "ahead", "v2.0.0": "behind"}

    def fake(path):
        ref = path.split("/compare/")[1].split("...")[0]
        return {"status": history[ref]} if ref in history else None

    def verdict(affected, fixed):
        entry = {"vulnerable_version_range": affected, "patched_versions": fixed}
        return judge({"vulnerabilities": [entry]}, "pinned", fake)

    # The fix is in: by commit, by version, by one of several.
    assert verdict("< aaaaaa1", "aaaaaa1") is None
    assert verdict("<= 1.3.1", "1.4.0") is None
    assert verdict("main up to aaaaaa1", "main at aaaaaa1, bbbbbb2") is None
    # The fix is missing.
    assert "does not have the fix" in verdict("< bbbbbb2", "bbbbbb2")
    assert "does not have the fix" in verdict(">= aaaaaa1, < bbbbbb2", "bbbbbb2")
    assert "does not have the fix" in verdict("<= 1.9.0", "2.0.0")
    # The hole came later than the pinned commit.
    assert verdict(">= bbbbbb2, < 2.0.0", "2.0.0") is None
    # Cannot be decided: no fix, an unknown commit, another branch.
    for fixed in ["", None, "soon", "ddddddd4", "cccccc3"]:
        assert "cannot be decided" in verdict("<= 1.3.1", fixed), fixed
    assert "names no versions" in judge({"vulnerabilities": []}, "pinned", fake)
    # Every range counts.
    both = [{"vulnerable_version_range": "<= 1", "patched_versions": fix} for fix in ("1.4.0", "2.0.0")]
    assert "does not have the fix" in judge({"vulnerabilities": both}, "pinned", fake)

    def pages(path):
        if "/compare/" in path:
            return fake(path)
        if path.startswith(f"repos/{ENGINE}/"):
            entry = {"vulnerable_version_range": "<= 1.9.0", "patched_versions": "2.0.0"}
            open_one = {"ghsa_id": "GHSA-open", "severity": "high", "summary": "s", "vulnerabilities": [entry]}
            return [open_one, open_one | {"ghsa_id": "GHSA-gone", "withdrawn_at": "2026-01-01"}]
        return [{"ghsa_id": "GHSA-inside", "severity": "low", "summary": "s"}] if INSIDE[0] in path else []

    assert [line[3:15].split("]")[0] for line in problems("pinned", {}, pages)[0]] == ["GHSA-open", "GHSA-inside"]
    assert problems("pinned", {"GHSA-open": "pinned", "GHSA-inside": "pinned"}, pages) == ([], 2)
    # A review holds for the engine it was made for only.
    stale = problems("pinned", {"GHSA-open": "older", "GHSA-inside": "older"}, pages)[0]
    assert len(stale) == 2 and all("reviewed for another engine" in line for line in stale)

    # Reading fails: it is tried again, then it is an error and never "no advisories".
    real, pauses = urllib.request.urlopen, []

    def broken(request, timeout):
        raise urllib.error.URLError("no network")

    try:
        urllib.request.urlopen = broken
        try:
            advisories(ENGINE, lambda path: get(path, pauses.append))
            raise SystemExit("engine-advisories: a failed read passed")
        except Unreadable as error:
            assert "no network" in str(error)
    finally:
        urllib.request.urlopen = real
    assert pauses == PAUSES
    try:
        advisories(ENGINE, lambda path: None)
        raise SystemExit("engine-advisories: a missing repository passed")
    except Unreadable:
        pass
    print("engine-advisories: tests passed")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        sys.exit(main())
