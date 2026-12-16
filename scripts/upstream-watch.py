#!/usr/bin/env python3
"""Compare tests/fixtures/agents/tested-versions.toml with the latest published versions.

Prints a Markdown issue body listing what is newer, or nothing when everything matches.
Only reads public registry metadata: it never installs or runs an agent CLI.
Usage: scripts/upstream-watch.py [tested-versions.toml]
"""

import json
import os
import re
import sys
import tomllib
import urllib.parse
import urllib.request

AGENT = "cozzle-upstream-watch (https://github.com/teamBuzzle/cozzle)"


def get(url):
    headers = {"User-Agent": AGENT, "Accept": "application/json"}
    token = os.environ.get("GH_TOKEN")
    if token and url.startswith("https://api.github.com/"):
        headers["Authorization"] = f"Bearer {token}"
    with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=30) as reply:
        return json.load(reply)


def latest(registry, package):
    if registry == "npm":
        return get(f"https://registry.npmjs.org/{urllib.parse.quote(package, safe='@')}/latest")["version"]
    if registry == "pypi":
        return get(f"https://pypi.org/pypi/{package}/json")["info"]["version"]
    if registry == "crates":
        return get(f"https://crates.io/api/v1/crates/{package}")["crate"]["max_stable_version"]
    if registry == "github":
        return get(f"https://api.github.com/repos/{package}/releases/latest")["tag_name"].lstrip("v")
    if registry == "cef":
        builds = get("https://cef-builds.spotifycdn.com/index.json")[package]["versions"]
        return max((b["cef_version"].split("+")[0] for b in builds if b["channel"] == "stable"), key=key)
    raise ValueError(f"unknown registry {registry}")


def key(version):
    """Numeric release parts, ignoring pre-release and build suffixes."""
    core = re.split(r"[-+]", version.lstrip("v"), maxsplit=1)[0]
    return tuple(int(part) if part.isdigit() else 0 for part in core.split("."))


def newer(found, tested):
    # Same release numbers with another suffix (such as a new ghostty-vt build) counts too.
    return found != tested and key(found) >= key(tested)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else "tests/fixtures/agents/tested-versions.toml"
    with open(path, "rb") as file:
        entries = tomllib.load(file)
    rows = []
    for name, entry in entries.items():
        try:
            found = latest(entry["registry"], entry["package"])
            # It goes into an issue, so it must be nothing but a version.
            if not re.fullmatch(r"[0-9A-Za-z.+_-]{1,64}", found):
                raise ValueError("not a version")
        except Exception as error:  # One unreachable registry must not hide the others.
            print(f"::warning::{name}: {error}", file=sys.stderr)
            continue
        if newer(found, entry["version"]):
            link = f"[changelog]({entry['changelog']})" if entry.get("changelog") else ""
            rows.append(f"| {name} | `{entry['package']}` | {entry['version']} | {found} | {link} |")
    if not rows:
        return
    print(
        "Newer upstream versions than `tests/fixtures/agents/tested-versions.toml` records:\n\n"
        "| Name | Package | Tested | Latest | Changes |\n|---|---|---|---|---|\n"
        + "\n".join(rows)
        + "\n\nCheck each one as `docs/MAINTAINING.md` describes, then raise its version in "
        "`tested-versions.toml`. This issue is rewritten by the daily upstream watch."
    )


if __name__ == "__main__":
    main()
