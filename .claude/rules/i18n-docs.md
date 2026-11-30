# UI text and docs rules

- Put all text shown on screen into `locales/*.json` in all 8 languages under the same key (a test catches missing keys). Do not hard-code text in code.
- Keep UI text short and concise. No prose explanations; write only the one or two words that are really needed.
- `src/agent_guide.md`, which is injected into agents, is in English and follows `.claude/skills/agent-prompt/SKILL.md`. When you change a feature agents use (CLI commands, behavior), update it in the same commit.
- Update the wiki in `docs/wiki` on both the English and the Korean (`*-ko.md`) page, and record it in `docs/wiki/log.md`. Publish with `.claude/skills/cozzle-wiki/scripts/publish.py docs/wiki <wiki-checkout>`.
- Update the README in all 8 languages (`README*.md`) together. The install script (`scripts/install.sh`) output is in English.
- Which language to write in is in `language.md`.
