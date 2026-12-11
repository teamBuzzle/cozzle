# UI text and docs rules

- Put all text shown on screen into `locales/*.json` in all 8 languages under the same key (a test catches missing keys). Do not hard-code text in code.
- Keep UI text short and concise. No prose explanations; write only the one or two words that are really needed.
- `src/agent_guide.md`, which is injected into agents, is in English and follows `.claude/skills/agent-prompt/SKILL.md`. When you change a feature agents use (CLI commands, behavior), update it in the same commit.
- Update the wiki in `docs/wiki` on both the English and the Korean (`*-ko.md`) page, and record it in `docs/wiki/log.md`. Publish with `.claude/skills/cozzle-wiki/scripts/publish.py docs/wiki <wiki-checkout>`.
- Update the README in all 8 languages (`README*.md`) together. The install script (`scripts/install.sh`) output is in English.
- Keep the wiki and the landing docs (https://cozzle.buzzle.tools) in sync; `docs/landing-map.md` maps each wiki page to its landing pages and says how to edit them.
  - When a wiki change alters what users read (behavior, steps, commands, settings, names), update the mapped landing pages in Korean and English in the same task, and record it in `docs/wiki/log.md`.
  - When the landing docs get new or corrected facts, update the mapped wiki pages (EN and KO) in the same task.
  - Keep the facts identical; the style may differ (the landing is task-focused, with more examples).
  - If a page has no mapping, add it to `docs/landing-map.md`.
  - The landing may name other products on its comparison page; the wiki and this repository may not (`naming.md`).
- Which language to write in is in `language.md`.
