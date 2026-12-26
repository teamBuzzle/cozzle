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
  - id: debug
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/debug_view.rs
    title: "src/debug_view.rs"
  - id: lsp
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/lsp/mod.rs
    title: "src/lsp/mod.rs"
  - id: blame
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/blame.rs
    title: "src/blame.rs"
  - id: media
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/media.rs
    title: "src/media.rs"
---

English | [한국어](File-Editor-ko.md)

# File editor

Use an editor tab to open, edit and save one file. Code locations that an agent shows you also open in this tab.

cozzle picks the syntax highlighting language from the file extension.[^app] Highlighting covers 35 languages: TypeScript and TSX, JavaScript and JSX, Python, Go, Rust, Java, Kotlin, Swift, C, C++, C#, Ruby, PHP, shell scripts (`.sh`, `.zsh`, `.bashrc` and similar), HTML, CSS (Less uses CSS colors), SCSS, JSON, YAML, TOML, Markdown, SQL, Dockerfile (`Dockerfile`, `Containerfile`, `*.dockerfile`), Lua, Dart, Scala, Elixir, Zig, Vue, Svelte, Makefile, CMake, GraphQL, Protocol Buffers and diff/patch files. Other files open as plain text.

## Open a file

- Click a file in the [Files panel](Side-Panels.md#files) on the right.
- Press `⌘P` (`Ctrl+Shift+P` outside macOS) and type part of the name: **Go to File** lists the workspace's files, best match first. Letters only need to come in order (`apvi` finds `app_view.rs`). Files that `.gitignore` leaves out are not listed.
- Run `cozzle open` in a terminal, or let an agent run it.

```sh
cozzle open src/app.rs            # relative to this shell's working folder
cozzle open src/app.rs --line 120 # cursor on line 120
```

- If the file is already open, cozzle switches to that tab instead of opening a new one.
- The tab opens in the workspace that contains the file. If no workspace contains it, it opens in the current workspace.
- Files up to 20 MB open for editing. Files from 20 MB to 50 MB open read-only, with a bar above the text that says so; language servers do not start for them. Bigger files and files that are not UTF-8 text do not open, except [images](#view-an-image) and [videos](#play-a-video). A notification gives the reason.[^readme]
- Files over 1 MB open with soft wrap off, so they show at once; turn it on with `⌥Z` (`Alt+Z`) if you need it.

## View an image

Open an image the same way as any file. It shows in a viewer, scaled to fit the pane.

| Format | macOS | Linux | Windows |
|---|---|---|---|
| PNG, JPEG, GIF, WebP, SVG, BMP, ICO, TIFF | Yes | Yes | Yes |
| HEIC, AVIF | Yes, with the system's decoder | When the system's image library has a decoder for it | No |

Animated GIF, WebP and PNG files play.

| Action | Mouse | Key |
|---|---|---|
| Zoom | `⌘` (`Ctrl`) + scroll, pinch, or the − and + buttons | `+`, `-` |
| Fit to the pane | **Fit** | `0` |
| Actual size | **Actual Size** | `1` |
| Move around | Drag or scroll | Arrow keys |

The bar under the image shows the file name, format, dimensions, size and date changed. Click it to fold the details below it: title, description, author, copyright, keywords, date taken, location, camera, lens, exposure, color depth and color profile. Only details the file has are listed. Read or change them from a terminal with [`cozzle media`](Cozzle-CLI.md#image-and-video-details).

- An SVG opens as a picture. Choose **Edit** at the top right, or press `⇧⌘V` (`Ctrl+Shift+V`), to change its text. cozzle doesn't run scripts in an SVG or load files it points to. An SVG that takes too much memory or time isn't previewed; use **Edit** for it.
- When another program changes the file, the picture updates.
- cozzle draws an image over 8192 pixels on a side from a reduced copy, and doesn't show one that needs more than 512 MB of memory. A longer animation plays as many of its first frames as fit in that.
- An empty, damaged or unsupported file says so, with **Open in Default App**. Images in a [remote folder](Workspaces-and-Tabs.md) don't open yet.

## Play a video

Open an MP4, M4V, MOV or WebM file the same way as any file. It opens paused, with a play button, a seek bar, volume and full screen. `Space` plays and pauses, `←` and `→` jump 5 seconds, `↑` and `↓` change the volume, and `F` switches full screen. Sound stops when you switch to another tab.

| System | What plays |
|---|---|
| macOS | What the system's web view plays, such as H.264 and HEVC in MP4 and MOV |
| Windows | What the system's web view plays, such as H.264 in MP4, and WebM |
| Linux | What the installed GStreamer plugins play |

The bar under the video adds the duration. The details add codec, frame rate and bit rate. A video whose codec the system can't play says so, with **Open in Default App**.

## Move around

| Action | Key |
|---|---|
| Go to File | `⌘P` (`Ctrl+Shift+P`) |
| Go to Symbol in File: functions, types and other definitions of this file, nested ones indented | `⇧⌘O` (`Ctrl+Shift+O`) |
| Go to line | Command palette, type `:` and the line number |
| Go Back, Go Forward | `⌃-`, `⌃⇧-` (`Alt+←`, `Alt+→`) |

- **Go to Symbol in File** reads the file's syntax, so it works without a language server.
- Go Back returns to where you were before a jump from the palette (a file, a symbol, a reference or a definition in another file). Go Forward undoes it.
- To see two files side by side, split the tab area (`⌘\`); see [Workspaces and tabs](Workspaces-and-Tabs.md).
- Files opened from Go to File, search results or references open as a preview tab, which the next preview replaces until you edit it.

## Save

- Press `⌘S` (`Ctrl+Shift+S` outside macOS) to save.
- A tab with unsaved changes has `●` before its name, and its tooltip says **Unsaved**.
- If you close a tab with unsaved changes, cozzle asks: **Save**, **Don't Save** or **Cancel**. A file on a server closes only after the server has written it. Until then you see **Saving to the server…**, and if it fails, the tab stays open with your text.
- Saving refreshes the change list in the Changes panel.
- In a trusted folder, when the project has a formatter config, saving formats the file first (**Format on save** in [Settings](Settings.md#general), on by default), as one undo step that keeps the cursor and scroll. Without a config the file is saved as written, so projects that do not format their code get no noisy diffs:
  - The formatter whose config is nearest, between the file's folder and the workspace folder: Prettier (`.prettierrc*`, `prettier.config.*`, or `prettier` in `package.json`), Biome (`biome.json`), Ruff (`ruff format` with a Ruff config) or rustfmt (`rustfmt.toml`).
  - Go files always go through `gofmt`, the convention for Go.
  - **Format Document** (`⇧⌥F`) still formats with the language server on request.
- Formatters are found on your `PATH`, or first in the project's `node_modules/.bin` with **Use servers inside the workspace** on; cozzle never runs a command a project file names. If formatting fails or takes over 5 seconds, a notification says why and the file is saved as is.

## Editing

Keys outside macOS are in parentheses. All of these are also in the command palette while an editor tab is in front.

| Action | Key |
|---|---|
| Find in the file | `⌘F` (`Ctrl+F`), or **Edit → Find** in the macOS menu bar |
| Find and replace | `⌥⌘F` (`Ctrl+H`) |
| Add the next match of the selection or word | `⌘D` (`Ctrl+D`) |
| Add a cursor above or below | `⌥⌘↑`, `⌥⌘↓` (`Ctrl+Alt+↑`, `Ctrl+Alt+↓`) |
| Column selection | `⌥`-drag (`Alt`-drag) |
| Expand or shrink the selection by syntax (word, expression, statement, block…) | `⌃⇧→`, `⌃⇧←` (`Ctrl+Alt+Shift+→`, `Ctrl+Alt+Shift+←`) |
| Move the line up or down | `⌥↑`, `⌥↓` |
| Duplicate the line up or down | `⇧⌥↑`, `⇧⌥↓` |
| Toggle line comment | `⌘/` (`Ctrl+/`) |
| Toggle soft wrap | `⌥Z` (`Alt+Z`) |
| Toggle whitespace marks | Command palette |

- Find opens above the text, filled with the selected text. Enter or `⌘G` (`Ctrl+Shift+G`) goes to the next match, and `⇧Enter` or `⇧⌘G` (`Ctrl+Alt+Shift+G`) to the previous one. Esc closes it and returns to the text.
- Brackets and quotes close as you type them, except inside strings and comments. Return between a pair of brackets puts the cursor on its own indented line, and a new line keeps the indentation of the line above.
- The bracket next to the cursor and its partner get a thin frame.
- Click the arrow in the gutter next to a block to fold or unfold it.
- Indent guides show each indentation level.
- Soft wrap starts on; the toggle applies to that tab until it closes.

## Vim keys

Turn them on with **Settings → General → Editor → Vim keys**. They are off by default. The status bar shows the mode (**NORMAL**, **INSERT**, **VISUAL**, **VISUAL LINE**) and the keys typed so far.

- Moves: `h` `j` `k` `l`, `w` `b` `e`, `W` `B` `E`, `0` `^` `$`, `gg` `G`, `f` `t` `F` `T` with `;` and `,`, `%`, `{` `}`.
- Operators `d`, `c`, `y`, `>`, `<` take a move or a text object: `iw` `aw`, `i"` `a"`, `i(` `a(`, `i{` `a{`, `i[` `a[`. Double them (`dd`, `cc`, `yy`, `>>`) for whole lines.
- `x` `X`, `p` `P`, `u` and `Ctrl+R`, `o` `O`, `a` `A` `i` `I`, `r`, `J`, `~`, `D` `C` `Y` `s` `S`.
- `v` and `V` start visual and visual line mode; an operator then works on the selection.
- A number before a command repeats it (`3dw`, `2dd`). `.` repeats the last change, including the text typed with it.
- Registers: yanks and deletes go to the unnamed register, `"0` keeps the last yank, and `"+` is the system clipboard (`"+yy`, `"+p`).
- `:w` saves, `:q` closes the tab, `:wq` and `:x` do both, and `:{number}` goes to that line.
- Keys with `⌘`, `Ctrl` or `Alt` (except `Ctrl+R`) still run cozzle's shortcuts, so the command palette and the other shortcuts work in every mode.
- In normal mode `Esc` stays in the editor and does not close a panel.

## Language features

With a language server for the file's language, the editor shows completions, a card with the type and documentation when you hover over a name, and error and warning underlines. `⌃Space` opens completions. See [Settings → Language servers](Settings.md#language-servers) for installing servers.[^lsp]

The editor is for reading, reviewing and quick edits. These commands cover the everyday refactoring and navigation; larger refactors go faster through the agent in a terminal tab. Each command is in the editor's right-click menu and in the command palette (`⇧⌘P`) while an editor tab is in front. Keys outside macOS are in parentheses.

| Command | Key | What it does |
|---|---|---|
| **Go to Definition** | `F12`, or `⌘`-click | Moves to the definition. A definition in another file opens that file in a tab |
| **Go to Implementation** | `⌘F12` (`Ctrl+F12`) | Lists the implementations in the palette |
| **Find References** | `⇧F12` | Lists every use in the palette, with the file, line and the line's code |
| **Rename Symbol** | `F2` | Asks for the new name, then previews every change in the palette (first row **Apply: … changes in … files**) |
| **Quick Fix** | `⌘.` (`Ctrl+.`) | The server's fixes and refactorings at the cursor |
| **Format Document** | `⇧⌥F` (`Shift+Alt+F`) | Formats the file with the server, as one undo step |
| **Go to Symbol in Workspace** | `⌥⌘O` (`Ctrl+Alt+O`) | Searches the server's symbols as you type |

- In the palette, type to filter the rows, move with `↑` `↓`, and press Return or click a row to open the file at that line.
- Rename changes open tabs as one undo step each, without saving them. Files that are not open are rewritten on disk, only inside the workspace. Files that cannot be changed are listed in a notification.
- In an editor, `F2` renames the symbol. Rename a tab from its menu or the command palette.
- Without a ready server, the commands say **No language server for this file**.
- When the server reports an error or takes too long, the palette says **The language server couldn't answer**. Your text stays, so you can ask again.
- Right after a start, the server may still load the project. Go to Symbol in Workspace then shows **Searching…** and asks again for up to about 10 seconds.

When a server needs you, a bar appears above the editor:

| Bar | Buttons |
|---|---|
| Trust this folder to turn on language features? | **Trust**, **Not Now**. Servers can run project code, so they start only in folders you trust |
| `<language>` language server isn't installed | **Install** (opens a terminal tab with the install command), or **Settings** when the install tool is missing; **Not Now** |
| `<language>` language server stopped, with the reason below | **Retry**, **Settings**, **Not Now** |

- Nothing shows while a server starts or runs. Without a server, completions still offer keywords and words from open files.
- A server that stops is started again after 2, 4, 8… seconds, up to three times; **Retry** starts it at once.
- For TypeScript and JavaScript, cozzle starts `typescript-language-server` and, when that cannot start (TypeScript 7 has no `tsserver` for it), the `tsc --lsp --stdio` server of TypeScript 7.
- Linters run beside the language server, each only when the project has its config between the file's folder and the workspace folder:
  - ESLint (`vscode-eslint-language-server`): `eslint.config.*`, `.eslintrc*`, or `eslintConfig` in `package.json`.
  - Biome (`biome lsp-proxy`): `biome.json` or `biome.jsonc`.
  - Ruff (`ruff server`): `ruff.toml`, `.ruff.toml`, or a `[tool.ruff]` table in `pyproject.toml`.
- A linter's problems show with the language server's, with the linter as the source, and its fixes are in **Quick Fix**. Linters follow the same trust, install and restart rules as language servers.
- With **Use servers inside the workspace** on, the project's own copy (`node_modules/.bin`) is used first.

## Problems

- Problems are underlined by severity: errors red, warnings yellow, information blue (wavy), hints with a thin gray line. An icon in the gutter marks each line with a problem: a circled x for errors, a triangle for warnings, an i for information and hints.
- The first line of the most severe problem shows dimmed after the end of its line. Turn it off with **Settings → General → Editor → Show problems at the end of the line**. On that line the commit note gives way to the problem.
- The bottom right of the editor counts errors (✕) and warnings (⚠). Click it, or press `F8`, for the next problem; `⇧F8` goes back. Both wrap around.
- **Show Problems** in the command palette lists the problems of every open file in this workspace, errors first. Pick one to go there. The **Problems** section of the right panel keeps the same list open, grouped by file ([Side Panels](Side-Panels.md#problems)).

## Hover card

Rest the pointer on a name or an underline for about a third of a second. One card opens below the word (above it when there is no room below), never over the word:

- Problems under the pointer come first: a severity icon, the message with its line breaks and code in a code style, the severity with the source and code (such as `Error · rustc E0308`), and **Quick Fix** (when the server offers fixes) and **Copy**.
- Then the symbol: the signature in the code font with syntax colors, then its documentation, separated by thin lines. Long cards scroll.
- Answers that say nothing more than the name show no card.
- Typing `(` or `,` in a call shows the signature being filled in, with its documentation; `)` closes it.
- The card stays open while the pointer is on it, so you can select and scroll its text. It closes when the pointer leaves the editor and the card, or with `Esc`.
- `⌘.` (`Ctrl+.` outside macOS) opens the fixes at the cursor; choosing one changes this file in one undo step. Fixes that would edit other files are not listed; use **Rename Symbol** or the agent for those.

## Fix with Agent and Ask Agent

Two buttons hand code to Claude Code or Codex. Nothing is sent until you click.

- **Fix with Agent** in a problem's hover card sends the problem (severity, message, source and code, line) and the 12 lines on each side.
- **Ask Agent** (`⇧⌘I`, `Ctrl+Shift+I` outside macOS) opens a question field at the bottom of the editor for the selected lines, or the cursor line. Press Return or **Send**.

Where it goes:

- If Claude Code or Codex runs in a terminal tab of this workspace, the request is typed into that session (the tab you are on first, then the most recent). The agent edits the file itself; its edits show up in the editor and in the AI Editing list. **Show Tab** switches to the session. With several sessions, the card lets you pick one.
- Otherwise a one-off run of the agent chosen in **Settings → General → Editor → Agent when none is running** (Claude Code by default, or Codex, or **Ask Each Time**) answers in the card. The run can read files but cannot run commands or change files. A proposed change shows as a diff of the lines sent; **Apply** puts it in the editor as one undo step, **Discard** closes the card. If those lines changed meanwhile, Apply refuses and asks you to ask again.
- When the run fails, the card says why in a few words: not installed, not signed in, usage limit, took too long (3 minutes by default; set `editorAgentTimeout` in seconds, 30–1800, in `~/.config/cozzle/settings.json`), or could not answer with the agent's last message.

## When something goes wrong

| What happened | What you see |
|---|---|
| The file changed on disk while the tab has unsaved changes | A bar: **This file changed on disk**, with **Reload from Disk** (drops your changes) and **Keep My Changes** (saving later overwrites the disk) |
| Saving failed | A bar: **Couldn't save the file** and the reason, with **Retry** and **Details** (the system's own message) |
| A file cannot be read | A notification **Couldn't open the file** with the reason |

Reasons are short: the file or its folder no longer exists, no permission for this file, the disk is full, the disk is read-only, a folder and not a file. Other errors show the system message in parentheses. Tabs without unsaved changes reload by themselves when the file changes on disk.

## Changes since the last commit

In a Git repository, a thin bar at the left edge of the gutter marks lines that differ from the last commit: green for added lines, yellow for changed lines, and a short red mark where lines were deleted. Unsaved edits count. The bars update shortly after you stop typing.

- **Revert Change** in the command palette puts the change at the cursor back to the committed lines, as one undo step. It changes the editor only; save to write it.
- New files that Git does not track show no bars.

## Commit info for the cursor line

In a Git repository, the line with the cursor shows a dim note after its end: the author, how long ago, and the commit summary, such as `Jane Doe, 3 days ago • fix: keep scroll`.[^blame]

- Hover over the note for the short hash, the author, the date in the author's time zone and the full commit message.
- Lines you added or changed and have not committed show **Not committed yet**. Unsaved edits count: lines below an edit keep their commit.
- The note updates shortly after you stop typing and after a commit, checkout or reset in the repository.
- Files outside a repository and files Git does not track show nothing.
- Turn it off with **Settings → General → Editor → Show commit info for the cursor line**.

## Debugger

Debug Python with debugpy and C, C++, Rust and Swift with lldb-dap, in the **Debug** panel (the bug icon on the right).

1. Put the cursor on a line and press `F9` (or **Toggle Breakpoint** in the right-click menu or command palette). A red dot marks the line; a grey dot means the debugger could not place it there.
2. Press `F5`. With no launch file, an open Python file runs as is. Otherwise cozzle reads `.cozzle/launch.json`:

   ```json
   {"configurations": [
     {"name": "app", "type": "lldb", "program": "${workspaceFolder}/target/debug/app", "args": ["--port", "8080"]},
     {"name": "script", "type": "python", "program": "${workspaceFolder}/main.py", "cwd": "${workspaceFolder}", "env": {"DEBUG": "1"}},
     {"name": "server", "type": "python", "request": "attach", "connect": {"port": 5678}}
   ]}
   ```

   `type` is `python` or `lldb`. A launch takes `program`, `args`, `cwd`, `env` and `stopOnEntry`; an attach takes `pid`, or `connect` with a port on this computer. Other fields are ignored. With several configurations, pick one in the panel first.
3. The first time a configuration runs, the panel shows the exact program, arguments, folder and environment and asks **Run this program?**. Your answer is remembered for that configuration in that folder; if the file changes what runs, it asks again.
4. When the program stops, the file opens at the paused line, which is highlighted. The panel shows the call stack (click a frame to see its variables), the variables (click to expand), watch expressions, breakpoints and the debug console. Type an expression in the console to evaluate it in the selected frame.
5. Pick a breakpoint in the list to give it a condition (press `Enter`); it stops only when the condition is true.

| Key | Action |
|---|---|
| `F5` | Start, or continue when paused |
| `⇧F5` | Stop |
| `⇧⌘F5` | Restart |
| `F6` | Pause |
| `F10` | Step over |
| `F11` / `⇧F11` | Step into / out |
| `F9` | Toggle breakpoint |

- Function keys go to the program in a focused terminal, so press them in the editor or the panel.
- cozzle finds debugpy (`python3 -m pip install debugpy`) and lldb-dap (the command line tools on macOS, LLVM elsewhere) on your PATH and shows how to install a missing one. To use another build, put its command in `~/.config/cozzle/debug.json`: `{"adapters": {"python": ["/abs/python3", "-I", "-m", "debugpy.adapter"], "lldb": ["/abs/lldb-dap"]}}`. Adapter commands come only from that file, never from the repository.
- Debugging works in local folders, not in SSH workspaces.
- Agents can read the session with `cozzle debug status`, `stack` and `vars`. `cozzle debug eval <expression>` asks you first, and what it runs shows in the debug console.[^debug]

## Good to know

- Editor tabs cannot be duplicated.
- Save your changes in the tab before you ask an agent to edit the same file. The guide that cozzle gives agents says the same.[^agent-guide]
- After a restart, editor tabs reopen their files. Tabs whose file was deleted are not restored.

[^app]: [src/app.rs](../../src/app.rs)
[^debug]: [src/dap/](../../src/dap/mod.rs), [src/debug_view.rs](../../src/debug_view.rs)
[^readme]: [README.md](../../README.md)
[^lsp]: [src/lsp/mod.rs](../../src/lsp/mod.rs)
[^blame]: [src/blame.rs](../../src/blame.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
