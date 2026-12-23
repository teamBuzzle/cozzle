---
name: cozzle-wiki
description: Write or update the cozzle wiki, an Open Knowledge Format (OKF) v0.3 bundle with English and Korean pages in docs/wiki/; scripts/publish.py copies it to the GitHub wiki (https://github.com/teamBuzzle/cozzle/wiki). Use whenever you add, change, or review a wiki page, or when a cozzle feature merged to main needs documentation.
---

# Write the cozzle wiki

Source: OKF v0.3 bundle in `docs/wiki/`. The GitHub wiki is a published copy without frontmatter, because GitHub wiki shows YAML frontmatter as plain text. Format rules, frontmatter fields and validator: `okf-generate` skill (`.claude/skills/okf-generate/`). Below: cozzle's own rules.

## Sources

1. Write only what the code on `main` shows. Read `src/`, `src/agent_guide.md`, `src/shortcuts.rs` (shortcut table), `src/commands.rs` (CLI), `README.md`, `.github/`.
2. Describe only features on `main`; leave out work on a branch or in progress.
3. Give each concept a `sources` list. `resource` is the repository file, for example `https://github.com/teamBuzzle/cozzle/blob/main/src/shortcuts.rs`.
4. Do not invent facts, such as a name origin, a version, or an untested platform. No source found: leave the fact out and tell the user.

## Bundle layout

1. Edit pages in `docs/wiki/`, not in the wiki checkout, because `publish.py` overwrites the checkout.
2. One page per concept, in English (default) and Korean. Korean file name has the suffix `-ko`: `Getting-Started.md`, `Getting-Started-ko.md`.
3. Give every Korean page a Korean `title`. The published page is named after it, spaces as hyphens: `Getting-Started-ko.md` with `title: "시작하기"` becomes `시작하기`. The page name must be unique, and the title must not contain `\ / : * ? " < > | #`. Example: the Korean CLI page is titled `Cozzle 명령` because `Cozzle-CLI` is the English page.
4. Link pages by file name with `.md`: `[시작하기](Getting-Started-ko.md#세션-복원)`. `publish.py` rewrites it to the wiki page name.
5. Link repository files relative to the page: `[src/app.rs](../../src/app.rs)`. Footnote sources too: `[^app]: [src/app.rs](../../src/app.rs)`. Do not write a bare path such as `src/app.rs`, because GitHub can turn names that end in a country domain (`.rs`, `.md`) into web links. `publish.py` rewrites these links to `https://github.com/teamBuzzle/cozzle/blob/main/<path>`.
6. Start every page body, right after the frontmatter, with a language line: `English | [한국어](<Name>-ko.md)` on English pages, `[English](<Name>.md) | 한국어` on Korean pages. Other body links go only to pages in the same language.
7. Entry pages: `Home.md` and `Home-ko.md` (`title: "홈"`). GitHub shows `Home` first.
8. `_Sidebar.md` and `_Footer.md` have no frontmatter. The sidebar has one list for English and one for Korean.
9. `index.md` and `log.md` at the bundle root are the OKF index and change log, not published to the wiki. Root `index.md` frontmatter: `okf_version: "0.3"`, `title`, `description`, `license: MIT`.
10. Reuse these types: `type: Guide` for how-to pages, `type: Reference` for tables such as shortcuts and CLI commands, `type: Policy` for security and contribution rules.

## Writing style

Follow https://technical-writing.dev/ and `.claude/rules/docs-writing.md`:

1. First paragraph: who the page is for and what it helps them do. Most important information first.
2. Short sentences, plain words. One term for one thing; keep cozzle UI terms, such as the names in the shortcut table.
3. Steps: numbered lists, one action per step. Options and facts: bulleted lists or tables.
4. Show a working example, such as a command or a shortcut, near the start.
5. Keep code, commands, file names and UI labels exactly as they appear. English pages use labels from `locales/en.json`, Korean pages from `locales/ko.json`; do not add Korean labels in parentheses to English pages.
6. Name other products only when the feature needs them, such as Claude Code, Codex, GitHub or an operating system (`.claude/rules/naming.md`).

The Korean page says the same thing as the English page, in natural Korean, not a word-for-word translation.

## Check

1. Validate: `python3 .claude/skills/okf-generate/scripts/validate.py docs/wiki`. Needs PyYAML (`uv run --with pyyaml python3 ...` works). Fix every error. Expect only `W120` for `_Sidebar.md` and `_Footer.md`: GitHub wiki layout files, not concepts.
2. Run `python3 .claude/skills/cozzle-wiki/scripts/publish.py --test`.
3. Commit the bundle change like any other change (`docs(wiki): ...`). Leave `log.md` alone: concurrent branches conflict on it.

## Log

`git fetch origin && python3 .claude/skills/cozzle-wiki/scripts/publish.py --log docs/wiki` adds the missing `log.md` entries: one per commit on origin/main that changed a page, unless the commit brought its own entry. Repeatable, never drops or repeats an entry. No fixed time: when `publish.py` reports missing entries, commit the result in a pull request of its own (`docs(wiki): update the log`).

## Publish

1. Clone or update the wiki checkout: `git clone https://github.com/teamBuzzle/cozzle.wiki.git`.
2. Run `python3 .claude/skills/cozzle-wiki/scripts/publish.py docs/wiki <wiki-checkout>`, first with `--dry-run` to see what it writes and deletes. The script:
   - drops the frontmatter, names each Korean page after its `title`, skips `index.md` and `log.md`,
   - rewrites page links and relative links to repository files,
   - drops footnote markers, lists the footnotes under **Sources** (**출처**) at the page end: GitHub wiki has no footnotes. Keep each footnote on one line,
   - deletes wiki pages that the bundle no longer produces,
   - stops with an error when a link points to a page that is not in the bundle or outside the repository, or when two pages would get the same name.
3. Commit in the wiki checkout with a short message. Push only when the user has asked for the wiki to be published, because the wiki is public as soon as it is pushed.
4. After the push, open the wiki in a browser. Check: no frontmatter text, no `[^` in the text, Korean titles on Korean pages, language line and sidebar links work.
