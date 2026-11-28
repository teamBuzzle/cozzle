# Bundle history

## 2026-11-28

* **Update**: Renamed the settings scopes to **This project** and **All projects** on the Settings, Security and Privacy, and Cozzle CLI pages, and described the new labels in Settings.
* **Update**: Documented passkeys in the browser tab (signed release builds only, blocked for agents).
* **Move**: Moved the bundle source to `docs/wiki/` in the main repository. Links between pages now use the `.md` file form, and `.claude/skills/cozzle-wiki/scripts/publish.py` copies the bundle to the GitHub wiki without frontmatter and with Korean page names.
* **Update**: Documented user and workspace settings (`.cozzle/settings.json`, `cozzle settings`, `COZZLE_WORKSPACE`) and screen motion with the operating system's reduce motion setting.
* **Restructure**: Split the wiki into English pages (default) and Korean pages with the suffix `-ko`, and added a language line to every page.
* **Update**: Documented features merged to `main`: icon tabs in the right panel, the Agent section (Configuration and Sessions tabs, `cozzle agent config`, `cozzle panel agent`), the subagent list and view (`cozzle agents`), split view and tab reuse (`--split`, `--name`, `--new`, `tab split`, `tab unsplit`), resizable and collapsible sidebars, Git ignore and status colors in the file list, operating system notifications and the test button, the extended terminal settings and find in the terminal, browser extensions and user scripts, staying signed in, browser settings and dialogs, the macOS menu bar, and the license terms.
* **Format**: Converted every page to an OKF v0.3 concept with `type`, `description`, `sources` and `generated`, and cited sources with footnotes.
