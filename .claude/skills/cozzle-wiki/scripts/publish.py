#!/usr/bin/env python3
"""Copy the OKF wiki bundle (docs/wiki) into a GitHub wiki checkout.

Usage: python3 publish.py <bundle-dir> <wiki-checkout> [--dry-run]
       python3 publish.py --test

For each page it:
- drops the YAML frontmatter, because GitHub wiki shows it as plain text,
- names Korean pages (`*-ko.md`) after their `title`, with spaces as hyphens,
  so the page title on the wiki is the Korean title,
- rewrites links such as `Getting-Started-ko.md#anchor` to wiki page links
  such as `시작하기#anchor`,
- rewrites relative links to repository files outside the bundle, such as
  `../../src/app.rs`, to `https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs`,
  because those files are not in the wiki.

`index.md` and `log.md` are bundle files, not wiki pages, so they are not copied.
Markdown files in the wiki checkout that the bundle no longer produces are deleted.
Standard library only.
"""

import json
import os
import re
import sys
from pathlib import Path

SKIP = {"index.md", "log.md"}
# Characters that GitHub wiki page names cannot hold.
BAD_NAME = re.compile(r'[\\/:*?"<>|#]')
REPO_URL = "https://github.com/teamBuzzle/cozzle/blob/main/"
# A link (not an image) whose target has no URL scheme: link text, target, optional anchor.
LINK = re.compile(r"(?<!!)(\[[^\]\n]*\]\()(?![a-z][a-z0-9+.-]*:|#|/)([^)\s#]+)(#[^)\s]*)?\)")


def split_frontmatter(text):
    """Return (frontmatter lines, body). No frontmatter gives ([], text)."""
    lines = text.split("\n")
    if lines[0] != "---":
        return [], text
    end = lines.index("---", 1)
    return lines[1:end], "\n".join(lines[end + 1 :]).lstrip("\n")


def title_of(frontmatter):
    for line in frontmatter:
        if line.startswith("title:"):
            value = line[len("title:") :].strip()
            return json.loads(value) if value.startswith('"') else value
    return None


def page_name(path, frontmatter):
    """Wiki page name. Korean pages use their title; other pages keep the file name."""
    if not path.stem.endswith("-ko"):
        return path.stem
    title = title_of(frontmatter)
    if not title:
        raise SystemExit(f"{path.name}: a Korean page needs a title")
    return re.sub(r"\s+", "-", title.strip())


def rewrite_links(body, names, bundle_path="docs/wiki"):
    """Rewrite relative links. `bundle_path` is the bundle folder relative to the repository root.

    A link to a bundle page becomes the wiki page name. A link to any other file becomes
    its URL on GitHub. A link to a Markdown file in the bundle that is not a page stops the run.
    """

    def swap(match):
        text, target, anchor = match.group(1), match.group(2), match.group(3) or ""
        stem = target[:-3] if target.endswith(".md") else None
        if stem in names:
            return f"{text}{names[stem]}{anchor})"
        path = os.path.normpath(os.path.join(bundle_path, target))
        if path.startswith(".."):
            raise SystemExit(f"link {target!r} points outside the repository")
        if os.path.dirname(path) == os.path.normpath(bundle_path) and stem is not None:
            raise SystemExit(f"link {target!r} points to a page that is not in the bundle")
        return f"{text}{REPO_URL}{path}{anchor})"

    return LINK.sub(swap, body)


def repo_path(bundle):
    """The bundle folder relative to the repository root (the nearest folder with .git)."""
    bundle = bundle.resolve()
    for root in [bundle, *bundle.parents]:
        if (root / ".git").exists():
            return bundle.relative_to(root).as_posix()
    raise SystemExit(f"{bundle} is not inside a git repository")


def build(bundle):
    """Map of wiki file name -> content."""
    sources = {p: split_frontmatter(p.read_text(encoding="utf-8")) for p in sorted(bundle.glob("*.md")) if p.name not in SKIP}
    names = {p.stem: page_name(p, fm) for p, (fm, _) in sources.items()}
    where = repo_path(bundle)
    seen = {}
    for stem, name in names.items():
        if BAD_NAME.search(name):
            raise SystemExit(f"{stem}.md: page name {name!r} has a character that wiki page names cannot hold")
        if name.lower() in seen:
            raise SystemExit(f"{stem}.md and {seen[name.lower()]}.md both become the page {name!r}")
        seen[name.lower()] = stem
    out = {}
    for path, (_, body) in sources.items():
        try:
            text = rewrite_links(body, names, where)
        except SystemExit as error:
            raise SystemExit(f"{path.name}: {error}") from None
        out[names[path.stem] + ".md"] = text.rstrip("\n") + "\n"
    return out


def publish(bundle, wiki, dry_run):
    pages = build(bundle)
    for old in sorted(wiki.glob("*.md")):
        if old.name not in pages:
            print(f"delete {old.name}")
            if not dry_run:
                old.unlink()
    for name, text in pages.items():
        target = wiki / name
        if target.exists() and target.read_text(encoding="utf-8") == text:
            continue
        print(f"write  {name}")
        if not dry_run:
            target.write_text(text, encoding="utf-8")


def test():
    fm, body = split_frontmatter('---\ntype: Guide\ntitle: "시작하기"\n---\n\n[English](Getting-Started.md) | 한국어\n')
    assert title_of(fm) == "시작하기" and body.startswith("[English]")
    assert page_name(Path("Getting-Started-ko.md"), ['title: "AI 에이전트"']) == "AI-에이전트"
    assert page_name(Path("Getting-Started.md"), ['title: "Getting started"']) == "Getting-Started"
    names = {"Getting-Started-ko": "시작하기", "Home": "Home"}
    assert rewrite_links("[a](Getting-Started-ko.md#세션-복원) [b](Home.md)", names) == "[a](시작하기#세션-복원) [b](Home)"
    assert rewrite_links("![img](x.md)", names) == "![img](x.md)"
    # Repository files outside the bundle become GitHub URLs, normalized from docs/wiki.
    assert rewrite_links("[r](../../README.md) [s](../../src/app.rs#L10) [t](../../.github/ISSUE_TEMPLATE/)", names) == (
        f"[r]({REPO_URL}README.md) [s]({REPO_URL}src/app.rs#L10) [t]({REPO_URL}.github/ISSUE_TEMPLATE)"
    )
    assert rewrite_links("[d](../design.md)", names) == f"[d]({REPO_URL}docs/design.md)"
    # URLs, anchors and absolute paths stay as they are.
    kept = "[u](https://x.dev/a.md) [m](mailto:a@b.c) [h](#top) [p](/wiki/Home)"
    assert rewrite_links(kept, names) == kept
    for bad in ("[x](Missing.md)", "[y](../../../etc/passwd)"):
        try:
            rewrite_links(bad, names)
        except SystemExit:
            pass
        else:
            raise AssertionError(bad)
    print("ok")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--test"]:
        test()
    elif len(args) in (2, 3) and args[2:] in ([], ["--dry-run"]):
        publish(Path(args[0]), Path(args[1]), dry_run=len(args) == 3)
    else:
        raise SystemExit(__doc__)
