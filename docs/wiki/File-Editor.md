---
type: Guide
title: "File editor"
description: "How to open, edit and save files in editor tabs."
tags: [editor]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
---

English | [한국어](File-Editor-ko.md)

# File editor

Use an editor tab to open, edit and save one file. Code locations that an agent shows you also open in this tab.

Cozzle picks the syntax highlighting language from the file extension.[^app] Highlighting covers Rust, TypeScript and TSX, JavaScript (`.js`, `.jsx`, `.mjs`, `.cjs`), JSON, HTML, CSS, Markdown, Python, Go, TOML, YAML and Bash (`.sh`, `.zsh` and similar).

## Open a file

- Click a file in the [Files panel](Side-Panels.md#files) on the right.
- Run `cozzle open` in a terminal, or let an agent run it.

```sh
cozzle open src/app.rs            # relative to this shell's working folder
cozzle open src/app.rs --line 120 # cursor on line 120
```

- If the file is already open, Cozzle switches to that tab instead of opening a new one.
- The tab opens in the workspace that contains the file. If no workspace contains it, it opens in the current workspace.
- Files over 2 MB and files that are not UTF-8 text (images, binaries) do not open. A notification gives the reason.[^readme]

## Save

- Press `⌘S` (`Ctrl+Shift+S` outside macOS) to save.
- A tab with unsaved changes has `●` before its name.
- If you close a tab with unsaved changes, Cozzle stops the first attempt and shows a notification. **Close it again** to discard the changes.
- Saving refreshes the change list in Source Control.

## Good to know

- Editor tabs cannot be duplicated.
- When a file changes on disk, the open tab does not reload it. Save your changes in the tab before you ask an agent to edit the same file. The guide that Cozzle gives agents says the same.[^agent-guide]
- After a restart, editor tabs reopen their files. Tabs whose file was deleted are not restored.

[^app]: [src/app.rs](../../src/app.rs)
[^readme]: [README.md](../../README.md)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
