#!/usr/bin/env python3
"""Copy the OKF wiki bundle (docs/wiki) into a GitHub wiki checkout.

Usage: python3 publish.py <bundle-dir> <wiki-checkout> [--dry-run]
       python3 publish.py --log <bundle-dir>
       python3 publish.py --test

For each page it:
- drops the YAML frontmatter, because GitHub wiki shows it as plain text,
- names Korean pages (`*-ko.md`) after their `title`, with spaces as hyphens,
  so the page title on the wiki is the Korean title,
- rewrites links such as `Getting-Started-ko.md#anchor` to wiki page links
  such as `시작하기#anchor`,
- rewrites relative links to repository files outside the bundle, such as
  `../../src/app.rs`, to `https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs`,
  because those files are not in the wiki,
- drops the footnote markers and lists the footnotes at the end of the page,
  because GitHub wiki shows `[^app]` as plain text or as a broken link.

`index.md` and `log.md` are bundle files, not wiki pages, so they are not copied.
Markdown files in the wiki checkout that the bundle no longer produces are deleted.

`--log` adds the missing entries to `log.md`: one for each commit on origin/main that changed a page,
unless the commit brought an entry written by hand. Run it again at any time; written entries stay.
Standard library only.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

SKIP = {"index.md", "log.md"}
# Characters that GitHub wiki page names cannot hold.
BAD_NAME = re.compile(r'[\\/:*?"<>|#]')
REPO_URL = "https://github.com/teamBuzzle/cozzle/blob/main/"
# A link (not an image) whose target has no URL scheme: link text, target, optional anchor.
LINK = re.compile(r"(?<!!)(\[[^\]\n]*\]\()(?![a-z][a-z0-9+.-]*:|#|/)([^)\s#]+)(#[^)\s]*)?\)")
# A footnote text, on one line as everywhere in the bundle, and a marker that points to one.
FOOTNOTE = re.compile(r"^\[\^([^\]\s]+)\]:[ \t]*(.+)\n?", re.MULTILINE)
MARKER = re.compile(r"\[\^([^\]\s]+)\]")

COMMIT_URL = "https://github.com/teamBuzzle/cozzle/commit/"
# Before this commit every entry was written by hand.
LOG_START = "c21899367f8bb9628a539ae9c2d581fa6ad13df0"
# A generated entry ends with a link to its commit.
GENERATED = re.compile(r"^\* .*\]\(" + re.escape(COMMIT_URL) + r"([0-9a-f]{40})\)$")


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


def list_sources(body, heading):
    """Drop the footnote markers and list each footnote text once under `heading` at the end.

    Only markers that have a text go, so a pattern such as `[^/]` in code stays.
    """
    notes = dict(FOOTNOTE.findall(body))
    if not notes:
        return body
    body = MARKER.sub(lambda m: "" if m.group(1) in notes else m.group(0), FOOTNOTE.sub("", body))
    return f"{body.rstrip()}\n\n## {heading}\n\n" + "".join(f"- {text}\n" for text in dict.fromkeys(notes.values()))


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
            text = list_sources(rewrite_links(body, names, where), "출처" if path.stem.endswith("-ko") else "Sources")
        except SystemExit as error:
            raise SystemExit(f"{path.name}: {error}") from None
        out[names[path.stem] + ".md"] = text.rstrip("\n") + "\n"
    return out


def git(folder, *args):
    run = subprocess.run(["git", "-C", str(folder), *args], capture_output=True, text=True, encoding="utf-8")
    if run.returncode:
        raise SystemExit(f"git {args[0]}: {run.stderr.strip()}")
    return run.stdout


def complete_log(bundle, start=LOG_START, main="origin/main"):
    """Return (log.md text with the missing entries, how many were added).

    Reads `main`, not HEAD: a commit on a branch gets another hash when it is squashed.
    """
    log = bundle / "log.md"
    # Entries that main has already and this branch does not yet count as known.
    known = {m.group(1) for line in git(bundle, "show", f"{main}:./log.md").splitlines() if (m := GENERATED.match(line))}
    lines, kept = [], set()
    for line in log.read_text(encoding="utf-8").splitlines():
        if m := GENERATED.match(line):
            if m.group(1) in kept:  # two branches added the same entry
                continue
            kept.add(m.group(1))
        lines.append(line)
    added = 0
    pages = ("--", ".", ":(exclude)log.md")
    # Oldest first, and each entry goes to the top of its day, so the newest ends up first.
    for row in git(bundle, "log", "--reverse", "--format=%H %cs %s", f"{start}..{main}", *pages).splitlines():
        commit, date, subject = row.split(" ", 2)
        diff = git(bundle, "show", "--format=", "--unified=0", commit, "--", "log.md").splitlines()
        by_hand = any(line.startswith("+* ") and not GENERATED.match(line[1:]) for line in diff)
        if by_hand or commit in known | kept:
            continue
        entry = f"* **Update**: {subject} [{commit[:8]}]({COMMIT_URL}{commit})"
        days = [(i, line[3:].strip()) for i, line in enumerate(lines) if line.startswith("## ")]
        same = [i for i, day in days if day == date]
        if same:
            lines.insert(same[0] + 2, entry)
        else:
            at = next((i for i, day in days if day < date), len(lines))
            lines[at:at] = [f"## {date}", "", entry, ""]
        added += 1
    return "\n".join(lines).rstrip("\n") + "\n", added


def publish(bundle, wiki, dry_run):
    pages = build(bundle)
    if missing := complete_log(bundle)[1]:
        print(f"log.md lacks {missing} entries; add them with --log")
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
    # Footnotes in the middle of a page, two with the same text, and a pattern in code that is no footnote.
    page = "One.[^a][^b] `[^/]`\n\n[^a]: [x](u)\n[^b]: [x](u)\n\n### Next\n\nTwo.[^c]\n\n[^c]: [y](v), [z](w)\n"
    assert list_sources(page, "출처") == "One. `[^/]`\n\n\n### Next\n\nTwo.\n\n## 출처\n\n- [x](u)\n- [y](v), [z](w)\n"
    assert list_sources("No notes `[^/]`\n", "Sources") == "No notes `[^/]`\n"
    test_log()
    print("ok")


def test_log():
    with tempfile.TemporaryDirectory() as folder:
        repo = Path(folder)
        log, page = repo / "log.md", repo / "Home.md"

        def commit(subject, day):
            git(repo, "add", ".")
            os.environ["GIT_COMMITTER_DATE"] = f"{day}T12:00:00+0000"
            git(repo, "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false",
                "commit", "-q", "-m", subject)
            return git(repo, "rev-parse", "HEAD").strip()

        git(repo, "init", "-q", "-b", "main")
        log.write_text("# Bundle history\n\n## 2026-01-02\n\n* **Update**: by hand.\n")
        page.write_text("0")
        start = commit("start", "2026-01-02")
        page.write_text("1")
        first = commit("docs: first (#1)", "2026-01-02")
        page.write_text("2")
        log.write_text(log.read_text().replace("* **Update**: by", "* **Fix**: new by hand.\n* **Update**: by"))
        commit("docs: wrote its own entry (#2)", "2026-01-03")
        page.write_text("3")
        third = commit("docs: third (#3)", "2026-01-04")
        (repo / "other.txt").write_text("x")
        text, added = complete_log(repo, start, "main")
        assert added == 2 and text == (
            f"# Bundle history\n\n## 2026-01-04\n\n* **Update**: docs: third (#3) [{third[:8]}]({COMMIT_URL}{third})\n\n"
            f"## 2026-01-02\n\n* **Update**: docs: first (#1) [{first[:8]}]({COMMIT_URL}{first})\n"
            "* **Fix**: new by hand.\n* **Update**: by hand.\n"
        ), text
        # Again: nothing new. An entry that two branches added stays once.
        log.write_text(text)
        assert complete_log(repo, start, "main") == (text, 0)
        log.write_text(text + text.splitlines()[4] + "\n")
        assert complete_log(repo, start, "main") == (text, 0)
        # A commit that brings only generated entries still gets its own entry for its page.
        log.write_text(text)
        page.write_text("4")
        commit("docs: fourth (#4)", "2026-01-04")
        text, added = complete_log(repo, start, "main")
        assert added == 1 and text.index("(#4)") < text.index("(#3)"), text


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--test"]:
        test()
    elif len(args) == 2 and args[0] == "--log":
        content, count = complete_log(Path(args[1]))
        (Path(args[1]) / "log.md").write_text(content, encoding="utf-8")
        print(f"log.md: {count} entries added")
    elif len(args) in (2, 3) and args[2:] in ([], ["--dry-run"]):
        publish(Path(args[0]), Path(args[1]), dry_run=len(args) == 3)
    else:
        raise SystemExit(__doc__)
