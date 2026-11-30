---
name: agent-prompt
description: Write or edit the prompt that cozzle injects into Claude Code and Codex (src/agent_guide.md, passed with --append-system-prompt-file and the Codex equivalent). Use it whenever you add, change or remove an agent-facing feature, CLI command, rule or warning in that file, or write any other text cozzle sends to a model.
---

# Writing cozzle's agent prompt

cozzle appends only a three-sentence note (`BRIEF` in `src/agent_skill.rs`) to the system prompt of Claude Code and Codex. `src/agent_guide.md` is the body of the `cozzle` skill (a Claude Code plugin passed with `--plugin-dir`, or a Codex skill the user installs from Settings) and what `cozzle guide` prints; when the plugin cannot be written, the whole guide is appended as before. The skill `description` in `src/agent_skill.rs` is what every session loads, so it must say exactly when to use the skill. Agents follow the guide literally, so it has to be short, exact and unambiguous. Keep `ALLOWED_COMMANDS` (commands the skill runs without a permission prompt) read-only.

This skill follows Anthropic's prompting best practices for current Claude models:
https://platform.claude.com/docs/en/build-with-claude/prompt-engineering/claude-prompting-best-practices

## Rules

1. **English only.** Write the whole prompt in English, including examples and error strings that you quote. Leave UI labels in quotes only when the agent must match them literally on screen (for example a button text), and then give the English meaning next to them.
2. **Address the agent directly and say what it is.** Open with one or two sentences: where the agent is running (a cozzle terminal tab), what the `cozzle` command does, and the output and error conventions (TOON on stdout, errors on stderr with exit code 1).
3. **Say what to do, not only what not to do.** Write "Run long-lived programs in a cozzle terminal tab with `cozzle tab new terminal --run ...`", not just "Don't use nohup". When you add a prohibition, give the allowed alternative in the same item.
4. **Give the reason in one clause.** A short "because ..." lets the model generalize to cases the rule does not list. Example: "Do not start hidden background processes (`&`, `nohup`, `tmux` detach), because the user cannot see or stop them."
5. **Calibrated wording, no shouting.** Current models follow instructions closely and over-trigger on aggressive language. Use plain imperatives ("Use X when Y"). Do not use CRITICAL, MUST, ALWAYS or all-caps for emphasis. Keep a "never" only for real safety boundaries (credentials, passkeys, destructive actions) and state the reason there too.
6. **Scope each rule with a trigger.** Write "when you need to show the user a web page, use `cozzle browser open --split`", not "always use the cozzle browser". Unscoped rules make the agent call tools it does not need.
7. **Structure with XML tags for distinct kinds of content.** Wrap each major section in a descriptive tag, nested where natural, and keep tag names consistent across the file: `<cozzle_environment>`, `<background_programs>`, `<browser>`, `<saved_logins>`, `<passkeys>`, `<tabs>`, `<notifications>`, `<settings>`, `<command_reference>`. Use Markdown inside tags only for short lists and code blocks.
8. **Order by when the agent needs it.** Environment and hard rules first, then workflows (observe, act, verify), then the command reference. Put long reference material (full command lists) last.
9. **Workflows as numbered steps, reference as compact lists.** Use numbered steps only when order matters. Use one line per command in the reference: `cozzle browser click <ref|text:...>` then a short description.
10. **Examples in `<example>` tags.** Add an example only when the format is easy to get wrong, keep it realistic, and use several varied examples rather than one, so the model does not copy one pattern.
11. **Facts must match the code.** Every command, flag, default and limit in the prompt must exist in `src/commands.rs` / `src/bin/cozzle-cli.rs`. Check them before you write them, and update the prompt in the same commit as the code change.
12. **No secrets, no user data, no internal brand comparisons.** The prompt never contains tokens, paths under a specific user's home, or names of other products used for comparison.
13. **Keep it short.** The same text is also what `cozzle --help` prints, so there is no second, longer manual. Remove any sentence that does not change the agent's behavior, and prefer one precise sentence to a paragraph.
14. **Security-relevant behavior stays explicit.** Rules about saved logins, passkeys, folder trust, `eval` locks and permissions keep their full meaning even when shortened: what the agent cannot do, what happens if it tries, and what it should do instead (usually: ask the user).

## Procedure

1. Read `src/agent_guide.md` and the code paths you are documenting.
2. Make the change following the rules above. Keep the existing section tags.
3. Check the result against this list:
   - The file is English only.
   - Every rule has a trigger and, where useful, a reason.
   - No all-caps emphasis or "CRITICAL/MUST".
   - Every command and flag exists in the code.
   - Security rules still say what is blocked and what to do instead.
4. Build (`cargo build`) so the embedded copy updates, then run `cozzle-cli guide` or start a cozzle terminal agent and confirm that the prompt loads.
5. If the change affects behavior that users read about, update the wiki through the `cozzle-wiki` skill.
