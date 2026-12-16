# Agent CLI rules

Coding agents must be able to use every setting and feature of cozzle through the `cozzle` command.

## A new setting, action or menu entry

1. Give it a command in the same pull request. The command calls the function the UI calls and checks the same things.
2. Add its rows. A test fails when one is missing.

| What | Table |
|---|---|
| Setting | `RULES` in `src/settings_cli.rs` |
| Registered action | `ACTIONS` in `src/cli_actions.rs` |
| Context menu entry | `MENUS` in `src/cli_actions.rs` |
| Command and its class | `COMMANDS` in `src/cli_access.rs` |
| Options of the command | `OPTIONS` in `src/cli_usage.rs` |

3. Document it in `src/agent_guide.md` and in the Cozzle CLI wiki page (EN and KO).

Leave something out only when it makes no sense without a person, such as hovering with the pointer. Write that reason in the table.

## What asks the user

- Run ordinary settings and actions that only move the view at once, and record them in Notifications.
- Whatever writes the user's files, runs a program (the repository's hooks count) or changes what another tool trusts asks. Otherwise an agent could use cozzle to get around its own permission prompts.
- Commands in `ALLOWED_COMMANDS` (`src/agent_skill.rs`) only read. A test checks it.
- Use `ask_first`, with the old and new value or the exact effect, for what weakens a safeguard, loses work, runs new code or is visible to others. Examples: push, merge, discard, delete, install an extension, clear site data, turn off an approval.
- Making a safeguard stricter never asks.
- Check the subject again after the user allows it. Refuse when it changed meanwhile.
- No command answers, hides or changes a request card.
- Never print a saved password or two-factor secret. Take a new one only on standard input.
