# UI text and docs rules

- Put all text shown on screen into `locales/*.json` in all 8 languages under the same key (a test catches missing keys). Do not hard-code text in code.
- Keep UI text short and concise. No prose explanations; write only the one or two words that are really needed.
- `src/agent_guide.md`, which is injected into agents, is in English and follows `.claude/skills/agent-prompt/SKILL.md`. When you change a feature agents use (CLI commands, behavior), update it in the same commit.
- Update the wiki in `docs/wiki` on both the English and the Korean (`*-ko.md`) page. Do not edit `docs/wiki/log.md` in the same pull request: every branch would change the same lines. `publish.py --log docs/wiki` writes its entries from the commits on main, so the commit subject must say what changed. Publish with `.claude/skills/cozzle-wiki/scripts/publish.py docs/wiki <wiki-checkout>`.
- Update the README in all 8 languages (`README*.md`) together. The install script (`scripts/install.sh`) output is in English.
- Keep the wiki and the landing docs (https://cozzle.buzzle.tools) in sync; `docs/landing-map.md` maps each wiki page to its landing pages and says how to edit them.
  - When a wiki change alters what users read (behavior, steps, commands, settings, names), update the mapped landing pages in Korean and English in the same task.
  - When the landing docs get new or corrected facts, update the mapped wiki pages (EN and KO) in the same task.
  - Keep the facts identical; the style may differ (the landing is task-focused, with more examples).
  - If a page has no mapping, add it to `docs/landing-map.md`.
  - The landing may name other products on its comparison page; the wiki and this repository may not (`naming.md`).
- Intros (README, wiki Home, landing hero, repository description) lead with the slogan: "The ADE for web developers" in English, "웹 개발자를 위한 ADE, cozzle" in Korean, and the same meaning written natively in other languages. Korean copy uses 해요체 with the user as the subject, plain words and one predicate per sentence: do not join sentences with `~고`, `~며`, `~는데` or `~지만` (`docs-writing.md`, section 3). English copy is written on its own, not translated: second person, contractions, short plain sentences, no hype words (seamless, supercharge, unleash, powerful, effortless), no lists of three, no em-dash slogans.
- Which language to write in is in `language.md`.
