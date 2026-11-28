---
name: cozzle-wiki
description: Write or update the Cozzle GitHub wiki (https://github.com/teamBuzzle/cozzle/wiki) as an Open Knowledge Format (OKF) v0.3 bundle with English and Korean pages. Use this skill whenever you add, change, or review a wiki page, or when a Cozzle feature merged to main needs documentation.
---

# Write the Cozzle wiki

The Cozzle wiki is an OKF v0.3 bundle. Use the `okf-generate` skill in this project (`.claude/skills/okf-generate/`) for the format rules, the frontmatter fields, and the validator. This skill adds the rules that are specific to Cozzle.

## Sources

1. Write only what the code on `main` shows. Read the source files in `src/`, `src/agent_guide.md`, `src/shortcuts.rs` (the shortcut table), `src/commands.rs` (the CLI), `README.md`, and `.github/`.
2. Do not describe features that are only on a branch or still in progress.
3. Give each concept a `sources` list. Use the repository file as `resource`, for example `https://github.com/teamBuzzle/cozzle/blob/main/src/shortcuts.rs`.
4. Do not invent facts, such as a name origin, a version, or a platform that has not been tested. If you cannot find a source, leave the fact out and tell the user.

## Bundle layout

1. The bundle root is the root of the wiki repository (`https://github.com/teamBuzzle/cozzle.wiki.git`).
2. Write one page per concept, in English and in Korean. The English page is the default. The Korean page has the same name with the suffix `-ko`, for example `Getting-Started.md` and `Getting-Started-ko.md`. GitHub wiki page names must be unique in the whole repository, so do not reuse a file name in another folder.
3. Start every page with a language line: `English | [한국어](<Name>-ko)` on English pages, and `[English](<Name>) | 한국어` on Korean pages. Link only to pages in the same language in the body.
4. Keep `Home.md` (English) and `Home-ko.md` as the entry pages. GitHub shows `Home.md` first.
5. Keep `_Sidebar.md` and `_Footer.md` without frontmatter. The sidebar has one list for English and one for Korean.
6. Keep `index.md` and `log.md` at the root as the OKF bundle index and change log. The root `index.md` has the frontmatter `okf_version: "0.3"`, `title`, `description` and `license: MIT`.
7. Use `type: Guide` for how-to pages, `type: Reference` for tables such as shortcuts and CLI commands, and `type: Policy` for security and contribution rules. Reuse these types.

## Writing style

Follow the technical writing principles at https://technical-writing.dev/:

1. Know the reader and the task. State in the first paragraph who the page is for and what it helps them do.
2. Put the most important information first.
3. Use short sentences and plain words. Use one term for one thing, and keep the terms in the Cozzle UI, such as the names in the shortcut table.
4. Write steps as numbered lists, one action per step. Write options and facts as bulleted lists or tables.
5. Show a working example, such as a command or a shortcut, near the start.
6. Keep code, commands, file names, and UI labels exactly as they appear.
7. Do not use the names of other products for comparison. Name other products only when the feature needs them, such as Claude Code, Codex, GitHub, or an operating system.

The Korean page says the same thing as the English page. Write natural Korean, not a word-for-word translation.

## Publish

1. Run the OKF validator on the wiki checkout: `python3 .claude/skills/okf-generate/scripts/validate.py <wiki-root>`. Fix every error. A `W120` warning is expected only for `_Sidebar.md` and `_Footer.md`.
2. Check that every internal link points to a page that exists.
3. Commit to the wiki repository with a short message, and push only when the user has asked for the wiki to be published.
4. After you push, open the wiki in a browser and check that the frontmatter, the language line, and the sidebar look right.

## Expected validator warnings

- `W120` for `_Sidebar.md` and `_Footer.md`: these are GitHub wiki layout files, not concepts.
- `W115` for links such as `[Getting Started](Getting-Started)`: GitHub wiki links omit `.md`, and a link with `.md` opens the raw file instead of the page. Keep the wiki form.
