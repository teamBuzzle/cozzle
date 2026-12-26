---
type: Guide
title: "Terminal"
description: "How to use terminal tabs: keys, find in the terminal, and terminal settings."
tags: [terminal]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T12:00:00Z" }
sources:
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: term-find
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/term_find.rs
    title: "src/term_find.rs"
  - id: shortcuts
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/shortcuts.rs
    title: "src/shortcuts.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: workspace
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/workspace.rs
    title: "src/workspace.rs"
  - id: host
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/pty_host.rs
    title: "src/pty_host.rs"
  - id: term-link
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/term_link.rs
    title: "src/term_link.rs"
  - id: term-image
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/term_image.rs
    title: "src/term_image.rs"
  - id: image-path
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/image_path.rs
    title: "src/image_path.rs"
  - id: term-scroll
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/term_scroll.rs
    title: "src/term_scroll.rs"
  - id: ghostty
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ghostty.rs
    title: "src/ghostty.rs"
  - id: key-route
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/key_route.rs
    title: "src/key_route.rs"
  - id: terminal-ime
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/terminal_ime.rs
    title: "src/terminal_ime.rs"
---

English | [한국어](Terminal-ko.md)

# Terminal

Terminal tabs are drawn by the Ghostty engine.[^readme] The shell starts in the tab's working folder, and when you `cd`, the tab's working folder follows. The status bar shows it on the right.

## Open and close

- `⌘T` opens a new terminal. It starts in the folder set by **New tab folder** in [Settings](Settings.md#terminal) (the workspace root by default).
- In the Files panel, right-click a folder → **Open terminal here**.
- When the shell ends (`exit`), the tab closes. If it exits abnormally, [Notifications](Side-Panels.md#notifications) record the exit code.
- A tab with a running program closes only on the second try. A shell waiting at its prompt does not count, even while prompt helpers run in the background. To turn this off, go to Settings → Terminal → **Confirm close while running**. `cozzle tab close` shows no confirmation, but an agent cannot close a tab it did not open while a program runs in it.
- Closing a tab hangs up its shell and the program in front, as terminals usually do. On macOS, a foreground program that is still running after 5 seconds is ended. Programs you detached (`nohup`, `setsid`, `tmux`) keep running. After an update from 0.29.0 or earlier, this starts once the old [terminal host](#terminals-survive-restarts) has ended. It ends when you close every terminal, or when you quit with **End All and Quit**.

Terminals keep running when you are not looking at them. Agents read background terminals with `cozzle tab read`.

To open a terminal on a saved server without typing the password, see [SSH logins](Settings.md#ssh-logins).

## Tab name

A terminal tab is named after the program running in it, in the tab strip, in the left sidebar and in `cozzle tab list`.[^workspace] For example, starting Claude Code names the tab **Claude Code**. When the program exits and the shell is back, the tab is named **Terminal** again.

The name is chosen in this order:

1. The name you gave the tab (double-click the tab, or `cozzle tab rename`).
2. A known program: `claude` → **Claude Code**, `codex` → **Codex**, `vim` → **Vim**, `nvim` → **Neovim**, `ssh web1` → **ssh web1**, and package runners in short form, such as **npm run dev**, **pnpm dev**, **cargo run** or **python manage.py runserver**. Programs started through `node` or `python` are named after their script.
3. The title the program set (OSC 0 or 2), unless it is a folder path.
4. The program's file name, such as **htop**.
5. **Terminal** while the shell is at its prompt.

## Drop files onto a terminal

1. Drag one or more files or folders from your file manager over a terminal. The terminal that will take them is highlighted, even if another pane has the focus.
2. Drop them. Their quoted paths appear at the prompt, separated by spaces, and that terminal gets the focus. cozzle never presses Enter for you.

| Where you drop | What happens |
|---|---|
| A shell | The paths are typed as arguments, quoted for the shell in front: zsh, bash, sh, fish, Nushell, PowerShell or Command Prompt. |
| Claude Code, Codex | The agent attaches an image from its path. Other files stay as paths in the prompt. |
| A remote or container terminal | The paths on your computer are typed as they are. The file isn't copied, so the program there can't open it unless the same path exists. |

In zsh and bash, a control character or line break in a file name is written as an escape such as `\012`, so a name can't press a key. If the shell has no safe way to write a name, cozzle types nothing and tells you to rename the file. That happens with control characters in other shells, and with two or more `%` in Command Prompt. When something else is in front, such as `ssh`, `tmux`, `vim`, a container or a shell not listed here, cozzle can't tell which shell reads the text. It then puts plain single quotes around the path and also refuses names with quotes or any of `` ` $ % ! ; & | < > ^ ``. Pasting copied files works the same way.

## Context menu

Right-click in a terminal to open its menu. It opens even while a program that uses the mouse, such as Claude Code or Vim, is running.[^term-link]

- If nothing is selected, the right-click first selects the word under the pointer, so **Copy** copies it. A word is a run of characters without spaces, quotes or brackets, so a path like `src/app.rs` is one word.
- **Shift-right-click** sends the click to a program that uses the mouse, as a plain right-click. When no such program is running, it opens the menu.

| Item | Key | What it does |
|---|---|---|
| Copy | `⌘C` | Copies the selection. Dimmed when nothing is selected. |
| Paste | `⌘V` | Same as `⌘V`: text is pasted (multi-line text asks first), an image sends `Ctrl+V` so Claude Code or Codex can read it (nothing is sent to a plain shell), files paste as [quoted paths](#drop-files-onto-a-terminal). |
| Select All | `⌘A` | Selects the screen. |
| Clear | `⌘K` | Sends form feed, which clears the screen in most shells. |
| Find… | `⌘F` | Opens the [find bar](#find-in-the-terminal). |
| Split Right / Split Down | | Opens a new terminal in the same folder beside or below this one. |
| New Terminal Tab Here | | Opens a new terminal tab in the same folder. |
| Copy Working Directory Path, Show in Finder | | |
| Rename Tab | `F2` | |
| Close Tab | `⌘W` | |

Right-click a web address to put **Open in cozzle Browser**, **Open in Default Browser** and **Copy Link Address** at the top of the menu.

Click a web address, including a link a program marks with OSC 8, to get those three items as a small menu. `⌘`-click (`Ctrl`-click on Linux and Windows) opens it in the default browser at once. Both work while a program that uses the mouse, such as Claude Code or Vim, is running, and the click on the address does not reach that program.[^term-link]

### See an image by its path

Claude Code and other programs print only the path of a picture. To see the picture:

1. Rest the pointer on the path. After about a third of a second a small preview appears beside it, with the file's real name and folder. It goes away when the pointer leaves.
2. `⌘`-click the path (`Ctrl`-click on Linux and Windows) to open the image in its viewer tab ([File editor](File-Editor.md)). On Linux and Windows, a program that uses the mouse gets `Ctrl`-click itself; click with the `Super` or `Windows` key there.

A plain click and selecting text work as before, also in programs that use the mouse.[^term-image]

The path can be absolute, relative to the folder of the program in that terminal, or start with `~/` or `file://`. It can have spaces, quotes or `:12` after it, and can go on in the next line.[^image-path]

There is no preview, and no message, when:

| Case | Why |
|---|---|
| The file is missing, broken, not an image, or over the limits of the image viewer | There is nothing to show. |
| The path is on a network share, an automounted folder or a device, or the file is only in a cloud drive | cozzle does not go to the network for a path that some program printed. |
| The terminal runs `ssh`, a container command such as `docker`, `sudo`, or a remote workspace, and for the lines they left | The path may name a file there. A file of the same name on your computer is another file. |
| The terminal runs `tmux` or a similar program | cozzle cannot see which folder or computer its panes show. |

cozzle cannot see every remote command: not one that an agent runs inside its own session, one that ended at once, or one inside a script that has ended. The preview always shows a file of your computer, so check its folder.

On Windows cozzle does not know the folder of a running program, so only absolute, `~/` and `file://` paths work there.

A path in the output alone reads nothing. When the pointer rests on one, cozzle checks whether the file exists, trying at most 24 ways to read the text, and then reads that one file. It looks at the file's date while the preview is open and shows a changed picture.

On macOS and Linux, cozzle terminals set `BROWSER` to a cozzle helper, so a program that opens a link through `$BROWSER` (Claude Code does, for example) shows the same menu instead of opening the default browser directly. The same address opened again within 1.5 seconds shows the menu only once.

## Scrolling

A trackpad scrolls by how far your fingers move, one line per character cell height. A mouse wheel scrolls three lines per notch. A program that uses the mouse gets one wheel step per line, so Claude Code and Vim scroll at the same speed as the shell.[^term-scroll]

To scroll faster or slower, change **Scroll speed** in Settings › Terminal, or set `terminalScrollMultiplier` in a settings file, for example `"terminalScrollMultiplier": 1.5`. The default is `1`, and the range is `0.1` to `10`. A project's `.cozzle/settings.json` can set it too.

## Find in the terminal

Press `⌘F` (`Ctrl+Shift+F` outside macOS) to show the find bar at the top right of the terminal. It searches the scrollback too, not only the screen.[^term-find]

1. Type the text. Matches are highlighted, with a count such as `3/12`.
2. Press Enter or `⌘G` for the next match, and `⇧Enter` or `⇧⌘G` for the previous one. If a match is off screen, the terminal scrolls to it.
3. Press `⌥⌘C` to turn case-sensitive matching on or off.
4. Press Esc to close the bar. Focus returns to the terminal.

When the bar opens, cozzle collects the scrollback one screen at a time. With a long scrollback, you may briefly see "Searching…".

## Line editing keys (macOS)

On macOS, cozzle turns common line editing keys into control characters that the shell understands.[^shortcuts]

| Key | Action | Sends |
|---|---|---|
| `⌘←` | Start of line | `Ctrl+A` |
| `⌘→` | End of line | `Ctrl+E` |
| `⌘⌫` | Delete everything before the cursor | `Ctrl+U` |
| `⌥←` | Back one word | `Esc b` |
| `⌥→` | Forward one word | `Esc f` |
| `⌥⌫` | Delete the previous word | `Ctrl+W` |

On Windows and Linux, `Ctrl+←` and `Ctrl+→` move by word. Other `Ctrl` combinations (`Ctrl+W`, `Ctrl+L` and so on) go straight to the shell. That is why cozzle shortcuts outside macOS use `Ctrl+Shift` combinations.

### Option mappings in vim do nothing

On macOS, vim mappings on `Option` or `Ctrl+Option` plus a letter, such as `<M-x>`, do nothing, and `Option+x` types `≈`. vim chooses how it reads keys by `TERM`, which is `xterm-256color` in cozzle.

1. Add this line to `~/.vimrc` (vim 9.1 or later): `set keyprotocol=xterm:kitty`
2. Start vim again. The mappings work.

If you can't change vim, put `export TERM=xterm-ghostty` in your shell startup file and open a new terminal. The cost: over `ssh`, servers that do not know this type repeat the prompt at each size change.

## Terminal keys

| Action | macOS | Windows and Linux |
|---|---|---|
| Copy | `⌘C` | `Ctrl+Shift+C` |
| Paste | `⌘V` | `Ctrl+Shift+V` |
| Select all | `⌘A` | `Ctrl+Shift+A` |
| Clear screen | `⌘K` | `Ctrl+Shift+K` |
| Find | `⌘F` | `Ctrl+Shift+F` |
| Larger or smaller text | `⌘=`·`⌘-` | `Ctrl+=`·`Ctrl+-` |
| Page up or down | `Shift+PageUp`·`Shift+PageDown` | Same |
| Top or bottom | `Shift+Home`·`Shift+End` | Same |
| One line up or down | `Shift+↑`·`Shift+↓` | Same |

Input methods: `⌥1`…`⌥0` switch workspaces even while a Korean or other composing input method is on (but not in the middle of composing). When `⌫` removes the last letter being composed, it does not also delete the character before it. On macOS, a terminal you move to with a shortcut takes the keyboard from a web page you clicked before, so your first key goes to the terminal.[^key-route][^terminal-ime]

`⌘0` goes to the 10th tab, so it does not reset the text size. A size changed with the keys applies only to that terminal. Set the saved default size in Settings.

Clicking a web address (http, https) opens a menu: Open in cozzle browser, Open in default browser, Copy address. ⌘-click opens it in the default browser right away. Dragging to select text over an address does not open the menu, and while a program uses the mouse (vim, tmux) a plain click goes to the program.

Context menu: Copy (when text is selected), Paste, Select all, Clear screen, Copy working folder path, Show in Finder.

## Terminal settings

Change these in [Settings](Settings.md#terminal) → Terminal. Font, appearance and behavior apply to open terminals at once. Shell and scrollback apply to new tabs.[^settings]

| Group | Items |
|---|---|
| Font | Font (installed monospace fonts), size, weight, line height |
| Appearance | Color theme (dark, light, black), cursor shape, cursor blink |
| Behavior | Copy on select, confirm multi-line paste, confirm close while running, bell |
| Shell | Shell and shell arguments, new tab folder, scrollback |

## Use your Ghostty settings

If you already set up Ghostty on your Mac, cozzle terminals can use its font and colors. Go to Settings → Terminal → **Use Ghostty settings**. It is on by default when a Ghostty config file exists, and it is an all-projects setting.[^ghostty]

cozzle reads, in Ghostty's order, `config.ghostty` and `config` in `$XDG_CONFIG_HOME/ghostty/` (default `~/.config/ghostty/`) and then in `~/Library/Application Support/com.mitchellh.ghostty/`, plus files added with `config-file`. cozzle only reads these files. It never runs anything from them and ignores keys it does not use, such as `command` and `keybind`. Files outside your home folder and the Ghostty app are not read.

| Ghostty key | cozzle row |
|---|---|
| `font-family` (first installed one; the rest are fallbacks), `font-size` | Font, size |
| `adjust-cell-height` | Line height |
| `theme` (also `light:A,dark:B`), `background`, `foreground`, `palette`, `cursor-color`, `selection-background`, `selection-foreground` | Color theme |
| `cursor-style`, `cursor-style-blink` | Cursor shape, cursor blink |
| `copy-on-select` | Copy on select |
| `window-padding-x` (or `-y`), `window-padding-balance` | No row; used as the terminal padding |

- A value you set in cozzle, your own or a project override, wins over Ghostty. Rows filled from Ghostty show a terminal icon and **Ghostty**.
- Themes are found in `~/.config/ghostty/themes/` and in the installed Ghostty app. `light:` and `dark:` follow the macOS appearance.
- The row under the switch shows the file that was read. cozzle reads it again when the file changes, or when you click **Reload**.
- If the Ghostty font is not installed, cozzle uses the next installed Ghostty font or the default font, and shows the missing font name.
- `font-thicken` and `background-opacity` are not used.

## Pictures

A program can show a picture in the terminal with the Kitty graphics protocol. It scrolls with the text and stays when you split the pane.

- Only pixels that the program sends in its output are drawn. A command that names a file or shared memory on your computer is refused, so output from a remote host or a container cannot read or delete your files.
- Each terminal keeps up to 128 MB of picture data, counted as 4 bytes for each pixel. A larger picture does not show: its place stays empty.
- After an app restart, a picture in the shell comes back when it is in the last 2 MB of output that the terminal host keeps. A picture that a full-screen program places with characters, as Claude Code does, comes back too: the terminal host keeps up to 8 MB of these for each terminal and drops the oldest first. Other pictures of a full-screen program have to be drawn again.

## Terminals survive restarts

cozzle runs terminal shells in a terminal host, a small background process (`cozzle-cli pty-host`). When cozzle restarts for an update or after a crash, the shells and the programs in them keep running, and cozzle reattaches each tab to its terminal. The screen comes back from the output the host kept, and full-screen programs redraw.[^host]

- The host keeps the last 2 MB of each terminal's output in memory only. It never writes terminal output to disk.
- On macOS the window close button hides cozzle instead of quitting it, as `⌘H` does. Terminals, agents, web pages and unsaved text stay as they are, and notifications still come. Click the Dock icon, switch to cozzle with `⌘-Tab` or click a notification to bring the window back.
- If something is still running when you quit cozzle (`⌘Q` or the menu on macOS, also the window close button on Windows and Linux), it lists those tabs and asks: **End All and Quit**, **Keep Running in Background** or **Cancel**. It asks when an agent is working or waiting for your answer, or when a tab without an agent runs a program (a dev server, a build). Agents sitting at their prompt and idle shells do not count. A [worktree](Workspaces-and-Tabs.md#worktree-per-agent) that Git is merging or closing is listed too: quitting then loses nothing, but the steps that are left do not run. With nothing to lose it quits right away. Quitting from the Dock or logging out does not ask; unsaved text [comes back](Getting-Started.md#session-restore) at the next start. **Confirm close while running** off also skips the question.
- **End All and Quit** closes all terminals and the host ends. If another cozzle is still running, only the terminals of the one you quit close. If both restored the same session, the one that opened a terminal last has it, and the other shows a line that says so. When the host was started by 0.30.0 or earlier and another cozzle is running, the terminals stay open in the host instead. **Keep Running in Background** leaves the shells running in the host, as for an update, and the next cozzle reattaches. Tabs whose shells end while cozzle quits stay in the saved session. If the question cannot appear within 2 seconds (the window is stuck) and there is no unsaved text, cozzle quits.
- The host also ends when its last terminal closes.
- The host listens on a socket in a folder only you can open (`$XDG_RUNTIME_DIR/cozzle` or `~/Library/Caches/cozzle/pty`, mode 0700) and accepts only connections that present the token in that folder (mode 0600). It uses no network. On macOS and Linux both sides also check that the other end of the socket runs as you. If the folder is not private, or its path is too long for a socket, cozzle runs terminals inside the app instead. If a cleaning app deletes that folder, the host makes it again, so cozzle still finds your terminals after a restart.
- On Windows (10 version 1803 or later) the socket is an AF_UNIX socket in `%LOCALAPPDATA%\cozzle\pty`, which Windows lets only you and administrators open. cozzle refuses the folder if it is a link, and the token check is the same; the other end of the socket is not checked there. The host holds each shell's console (ConPTY), and closing a terminal closes it, which ends the programs still running in it. The tab name comes from the newest program the shell started, without its arguments.
- If a terminal ended while cozzle was closed, cozzle opens a new shell in that tab with the last lines of the old screen and the restore steps from [Getting started → Updating cozzle](Getting-Started.md#updating-cozzle).
- To run terminals inside the app instead, set `"persistentTerminals": false` in `~/.config/cozzle/settings.json`.

## What cozzle adds to its terminals

Only cozzle terminals get:

- The `cozzle` command and the environment variables `COZZLE_ADDR`, `COZZLE_TOKEN`, `COZZLE_PID` (the app process), `COZZLE_TAB`, `COZZLE_CLI` and `COZZLE_WORKSPACE` (the workspace root), plus `COZZLE_TERM` (the terminal's number in the terminal host) in persistent terminals. See [cozzle CLI](Cozzle-CLI.md).
- When the shell is zsh, bash or sh, the `claude` and `codex` shell functions. They add the guide and permission options when an agent starts. See [AI agents](AI-Agents.md).

- After your shell startup files run, cozzle's command folder (`COZZLE_BIN`) goes back to the front of `PATH`, even when your startup files put other folders first. Your startup files are not changed.
- `TERM=xterm-256color`, a terminal type that servers know, so a shell you reach with `ssh` redraws its prompt cleanly when the terminal changes size. A terminal that was already open keeps its old `TERM` until you open it again.
  - Curly and colored underlines do not show, and Codex shows no pictures inside a real tmux. For `Option` mappings in vim, see [Option mappings in vim do nothing](#option-mappings-in-vim-do-nothing).
  - A `TERM` you set in your shell startup files stays. `export TERM=xterm-ghostty` brings these back, and over `ssh` also the repeated prompts on servers that do not know it.
- Outside a real tmux, `CLAUDE_CODE_FORCE_TERMINAL_IMAGES` and `CLAUDE_CODE_IMAGE_THUMBNAILS`, so that Claude Code shows pictures. See [AI agents](AI-Agents.md#pictures-in-claude-code).
- Outside a real tmux, in persistent terminals, `TMUX`, `TMUX_PANE` and `CLAUDE_CODE_TMUX_TRUECOLOR`, and a `tmux` command that opens agent team teammates as tabs. See [AI agents](AI-Agents.md#teammates-in-cozzle-tabs). Because they are set after your startup files, a startup file that starts tmux when `TMUX` is empty still does.

When the shell starts, cozzle types these lines and function definitions and clears the screen with `clear`. Each definition line starts with a space so that it stays out of the shell history.

[^readme]: [README.md](../../README.md)
[^term-find]: [src/term_find.rs](../../src/term_find.rs)
[^shortcuts]: [src/shortcuts.rs](../../src/shortcuts.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^workspace]: [src/workspace.rs](../../src/workspace.rs)
[^ghostty]: [src/ghostty.rs](../../src/ghostty.rs)
[^key-route]: [src/key_route.rs](../../src/key_route.rs)
[^terminal-ime]: [src/terminal_ime.rs](../../src/terminal_ime.rs)
[^host]: [src/pty_host.rs](../../src/pty_host.rs)
[^term-link]: [src/term_link.rs](../../src/term_link.rs)
[^term-image]: [src/term_image.rs](../../src/term_image.rs)
[^image-path]: [src/image_path.rs](../../src/image_path.rs)
[^term-scroll]: [src/term_scroll.rs](../../src/term_scroll.rs)
