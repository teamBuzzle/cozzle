#!/usr/bin/env python3
"""Copy the OKF wiki bundle (docs/wiki) into a GitHub wiki checkout.

Usage: python3 publish.py <bundle-dir> <wiki-checkout> [--dry-run]
       python3 publish.py --test

For each page it:
- drops the YAML frontmatter, because GitHub wiki shows it as plain text,
- names Korean pages (`*-ko.md`) after their `title`, with spaces as hyphens,
  so the page title on the wiki is the Korean title,
- rewrites links such as `Getting-Started-ko.md#anchor` to wiki page links
  such as `시작하기#anchor`.

`index.md` and `log.md` are bundle files, not wiki pages, so they are not copied.
Markdown files in the wiki checkout that the bundle no longer produces are deleted.
Standard library only.
"""

import json
import re
import sys
from pathlib import Path

SKIP = {"index.md", "log.md"}
# Characters that GitHub wiki page names cannot hold.
BAD_NAME = re.compile(r'[\\/:*?"<>|#]')
# A relative link to a Markdown file in the same folder. URLs and paths with "/" are left alone.
LINK = re.compile(r"(?<!!)\]\(([^)\s#:/]+)\.md(#[^)\s]*)?\)")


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


def rewrite_links(body, names):
    def swap(match):
        stem, anchor = match.group(1), match.group(2) or ""
        if stem not in names:
            return match.group(0)  # not a bundle page, such as an external .md file
        return f"]({names[stem]}{anchor})"

    return LINK.sub(swap, body)


def build(bundle):
    """Map of wiki file name -> content."""
    sources = {p: split_frontmatter(p.read_text(encoding="utf-8")) for p in sorted(bundle.glob("*.md")) if p.name not in SKIP}
    names = {p.stem: page_name(p, fm) for p, (fm, _) in sources.items()}
    seen = {}
    for stem, name in names.items():
        if BAD_NAME.search(name):
            raise SystemExit(f"{stem}.md: page name {name!r} has a character that wiki page names cannot hold")
        if name.lower() in seen:
            raise SystemExit(f"{stem}.md and {seen[name.lower()]}.md both become the page {name!r}")
        seen[name.lower()] = stem
    out = {}
    for path, (_, body) in sources.items():
        text = rewrite_links(body, names)
        missing = LINK.findall(text)
        if missing:
            raise SystemExit(f"{path.name}: links to pages that are not in the bundle: {missing}")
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
    assert rewrite_links("[a](Getting-Started-ko.md#세션-복원) [b](Home.md) [c](README.md)", names) == (
        "[a](시작하기#세션-복원) [b](Home) [c](README.md)"
    )
    assert rewrite_links("![img](x.md)", names) == "![img](x.md)"
    print("ok")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--test"]:
        test()
    elif len(args) in (2, 3) and args[2:] in ([], ["--dry-run"]):
        publish(Path(args[0]), Path(args[1]), dry_run=len(args) == 3)
    else:
        raise SystemExit(__doc__)
