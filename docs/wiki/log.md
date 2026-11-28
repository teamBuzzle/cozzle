# Bundle history

## 2026-11-28

* **Update**: Documented the **AI Editing** (AI 편집 중) list below the file tree in Right panel: files Claude Code or Codex edited in the last 5 seconds, read from session records.
* **Update**: Wrote the product name in lowercase (`cozzle`, app bundle `cozzle.app`) on every page. Page file names such as `Cozzle-CLI.md` and the Korean page name `Cozzle 명령` stay, so wiki links keep working.
* **Update**: Documented **Use Ghostty settings** (Ghostty 설정 따르기) on the Terminal pages: which Ghostty files and keys are read, the **Ghostty** row tag, cozzle values winning over Ghostty, **Reload** and missing fonts.
* **Update**: Documented the Language setting (언어 / Language) on the Settings pages: Use System Setting or one of eight languages, applied without a restart, all projects only.
* **Update**: Described the new Settings scope controls: the **Save changes** (변경 사항 저장) target button, effective values in every row, the **This project** badge with **Use all-projects value**, lock labels, and `.cozzle/settings.json` being created only on the first project value.
* **Update**: Rewrote the Configuration tab in Right panel and AI Agents: a Claude Code | Codex switch, collapsed groups (rules, skills, subagents, commands, MCP, hooks), scope tags, plugin items, and the **덮어씀** tag for overridden items. `cozzle agent config` output is unchanged.
* **Update**: Documented terminal tab names that follow the running program (Claude Code, Codex, Vim, `npm run dev`, OSC title) on the Terminal page.
* **Update**: cozzle now gets Claude usage from the Claude Code status line (`cozzle-cli statusline`) and no longer reads the sign-in token or the Keychain. Rewrote the usage section in Security and Privacy and the usage table in AI Agents, updated the missing-limits entry in FAQ, added the update check (`api.github.com` releases, **Check for Updates…**, `updateCheck`) to Security and Privacy and Settings, and documented that saved browser login secrets live in the macOS Keychain as `Cozzle Browser Login` items.
* **Update**: Documented the **Language servers** (언어 서버) settings tab on the Settings page: server states, the **Install** button that runs the built-in install command in a new terminal tab, and `~/.config/cozzle/language.json`.
* **Update**: Renamed the settings scopes to **This project** and **All projects** on the Settings, Security and Privacy, and cozzle CLI pages, and described the new labels in Settings.
* **Update**: Documented passkeys in the browser tab (signed release builds only, blocked for agents).
* **Move**: Moved the bundle source to `docs/wiki/` in the main repository. Links between pages now use the `.md` file form, and `.claude/skills/cozzle-wiki/scripts/publish.py` copies the bundle to the GitHub wiki without frontmatter and with Korean page names.
* **Update**: Documented user and workspace settings (`.cozzle/settings.json`, `cozzle settings`, `COZZLE_WORKSPACE`) and screen motion with the operating system's reduce motion setting.
* **Restructure**: Split the wiki into English pages (default) and Korean pages with the suffix `-ko`, and added a language line to every page.
* **Update**: Documented features merged to `main`: icon tabs in the right panel, the Agent section (Configuration and Sessions tabs, `cozzle agent config`, `cozzle panel agent`), the subagent list and view (`cozzle agents`), split view and tab reuse (`--split`, `--name`, `--new`, `tab split`, `tab unsplit`), resizable and collapsible sidebars, Git ignore and status colors in the file list, operating system notifications and the test button, the extended terminal settings and find in the terminal, browser extensions and user scripts, staying signed in, browser settings and dialogs, the macOS menu bar, and the license terms.
* **Format**: Converted every page to an OKF v0.3 concept with `type`, `description`, `sources` and `generated`, and cited sources with footnotes.
