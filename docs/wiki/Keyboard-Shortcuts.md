---
type: Reference
title: "Keyboard shortcuts"
description: "Every cozzle keyboard shortcut for macOS, Windows and Linux, and the macOS menu bar."
tags: [shortcuts]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: shortcuts
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/shortcuts.rs
    title: "src/shortcuts.rs"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
---

English | [한국어](Keyboard-Shortcuts-ko.md)

# Keyboard shortcuts

This page lists every cozzle shortcut for each operating system. The keys of every button and action live in one table in the repository (`src/shortcuts.rs`). The Settings panel, the command palette, the shortcut hints on buttons and the macOS menu bar all read that table.[^shortcuts]

- **Shortcut hints**: hold only `⌘` (`Ctrl` outside macOS) or `⌥` (`Alt`) for **0.3 seconds** to show the shortcuts on buttons and tabs. They go when you release the key or use it: press another key, click, drag, scroll or switch windows. To see them again, release the key and hold it again.
- **Command palette**: `⇧⌘P`. Find and run any action in the table below by name.
- **List**: [Settings](Settings.md) → Shortcuts, or the menu bar Help → **Keyboard Shortcuts**.

## Keys outside macOS

Outside macOS, `⌘` becomes `Ctrl`. The shell uses `Ctrl` with letter and symbol keys (`Ctrl+W` deletes a word, `Ctrl+L` clears the screen and so on), so cozzle splits the combinations like this to avoid clashes:

| macOS | Windows and Linux |
|---|---|
| `⌘X` | `Ctrl+Shift+X` |
| `⇧⌘X` | `Ctrl+Alt+Shift+X` |
| `⌥⌘X` | `Ctrl+Alt+X` |

Number keys (`⌘1` → `Ctrl+1`) and `⌘↩` (`Ctrl+Enter`) only swap `⌘` for `Ctrl`.

## Full table

| Action | macOS | Windows and Linux |
|---|---|---|
| Command palette | `⇧⌘P` | `Ctrl+Alt+Shift+P` |
| Go to file | `⌘P` | `Ctrl+Shift+P` |
| New tab (terminal) | `⌘T` | `Ctrl+Shift+T` |
| New browser tab | `⇧⌘B` | `Ctrl+Alt+Shift+B` |
| New Git graph tab | `⇧⌘H` | `Ctrl+Alt+Shift+H` |
| Close tab | `⌘W` | `Ctrl+Shift+W` |
| Duplicate tab | Command palette | Command palette |
| Rename tab | `F2` | `F2` |
| Next tab | `⇧⌘]` (or `⌃Tab`) | `Ctrl+Alt+Shift+]` (or `Ctrl+Tab`) |
| Previous tab | `⇧⌘[` (or `⌃⇧Tab`) | `Ctrl+Alt+Shift+[` (or `Ctrl+Shift+Tab`) |
| Tab 1–10 | `⌘1` … `⌘9`, `⌘0` | `Ctrl+1` … `Ctrl+9`, `Ctrl+0` |
| Split or join view | `⌘\` | `Ctrl+Shift+\` |
| Split right with a new terminal | `⌘D` | `Ctrl+Shift+D` |
| Split down with a new terminal | `⇧⌘D` | `Ctrl+Alt+Shift+D` |
| Previous or next pane | `⌥⌘←`, `⌥⌘→` | `Ctrl+Alt+Left`, `Ctrl+Alt+Right` |
| New workspace | `⌘N` | `Ctrl+Shift+N` |
| Close workspace | `⇧⌘W` | `Ctrl+Alt+Shift+W` |
| Collapse or expand workspace | `⌥⌘[` | `Ctrl+Alt+[` |
| Workspace 1–10 | `⌥1` … `⌥9`, `⌥0` | `Alt+1` … `Alt+9`, `Alt+0` |
| Hide or show left sidebar | `⌘B` | `Ctrl+Shift+B` |
| Hide or show right panel | `⌥⌘B` | `Ctrl+Alt+B` |
| Files | `⇧⌘E` | `Ctrl+Alt+Shift+E` |
| Changes | `⇧⌘G` | `Ctrl+Alt+Shift+G` |
| Search | `⇧⌘F` | `Ctrl+Alt+Shift+F` |
| Next or previous search result (not in a terminal) | `F4`, `⇧F4` | `F4`, `Shift+F4` |
| Agent | `⇧⌘S` | `Ctrl+Alt+Shift+S` |
| Notifications | `⇧⌘N` | `Ctrl+Alt+Shift+N` |
| Clear all notifications | `⌥⌘K` | `Ctrl+Alt+K` |
| Settings | `⌘,` | `Ctrl+Shift+,` |
| Commit | `⌘↩` | `Ctrl+Enter` |
| Push | `⌥⌘P` | `Ctrl+Alt+P` |
| Browser address bar | `⌘L` | `Ctrl+Shift+L` |
| Browser reload | `⌘R` | `Ctrl+Shift+R` |
| Browser back | `⌘[` | `Ctrl+Shift+[` |
| Browser forward | `⌘]` | `Ctrl+Shift+]` |
| Change browser viewport size | `⇧⌘M` | `Ctrl+Alt+Shift+M` |
| Save file | `⌘S` | `Ctrl+Shift+S` |
| Find in terminal | `⌘F` | `Ctrl+Shift+F` |

## macOS app and window keys

These are in the table on macOS only. On other systems, the window manager handles them.

| Action | Key |
|---|---|
| Quit cozzle | `⌘Q` |
| Hide cozzle | `⌘H`, window close button |
| Hide others | `⌥⌘H` |
| Minimize window | `⌘M` |
| Full screen | `⌃⌘F` |

## In the terminal find bar

These work only while the find bar has focus. See [Terminal](Terminal.md#find-in-the-terminal).

| Action | macOS | Windows and Linux |
|---|---|---|
| Next match | `⌘G` or Enter | `Ctrl+Shift+G` or Enter |
| Previous match | `⇧⌘G` or `⇧Enter` | `Ctrl+Alt+Shift+G` or `Shift+Enter` |
| Case-sensitive | `⌥⌘C` | `Ctrl+Alt+C` |
| Close | Esc | Esc |

## Terminal-only keys

See [Terminal](Terminal.md#line-editing-keys-macos): line editing (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`), copy and paste, clear screen (`⌘K`), text size (`⌘=`, `⌘-`) and scrolling (`Shift+PageUp` and so on).

## In the file editor

These work while an editor tab has focus. In an editor, `F2` renames the symbol instead of the tab. See [File editor](File-Editor.md).

| Action | macOS | Windows and Linux |
|---|---|---|
| Go to definition | `F12` or `⌘`-click | `F12` |
| Go to implementation | `⌘F12` | `Ctrl+F12` |
| Find references | `⇧F12` | `Shift+F12` |
| Rename symbol | `F2` | `F2` |
| Format document | `⇧⌥F` | `Shift+Alt+F` |
| Go to symbol in workspace | `⌥⌘O` | `Ctrl+Alt+O` |
| Find in the file | `⌘F` | `Ctrl+F` |
| Next match, while find is open | `⌘G` or Enter | `Ctrl+Shift+G` or Enter |
| Previous match, while find is open | `⇧⌘G` or `⇧Enter` | `Ctrl+Alt+Shift+G` or `Shift+Enter` |
| Find and replace | `⌥⌘F` | `Ctrl+H` |
| Add next match | `⌘D` | `Ctrl+D` |
| Add cursor above or below | `⌥⌘↑`, `⌥⌘↓` | `Ctrl+Alt+↑`, `Ctrl+Alt+↓` |
| Expand or shrink selection | `⌃⇧→`, `⌃⇧←` | `Ctrl+Alt+Shift+→`, `Ctrl+Alt+Shift+←` |
| Toggle soft wrap | `⌥Z` | `Alt+Z` |
| Go to symbol in file | `⇧⌘O` | `Ctrl+Shift+O` |
| Go back, go forward | `⌃-`, `⌃⇧-` | `Alt+←`, `Alt+→` |
| Open completions | `⌃Space` | `Ctrl+Space` |
| Next or previous problem | `F8`, `⇧F8` | `F8`, `Shift+F8` |
| Toggle breakpoint | `F9` | `F9` |
| Start or continue debugging | `F5` | `F5` |
| Stop, restart debugging | `⇧F5`, `⇧⌘F5` | `Shift+F5`, `Ctrl+Shift+F5` |
| Pause | `F6` | `F6` |
| Step over, into, out | `F10`, `F11`, `⇧F11` | `F10`, `F11`, `Shift+F11` |
| Quick fixes at the cursor | `⌘.` | `Ctrl+.` |
| Ask Agent | `⇧⌘I` | `Ctrl+Shift+I` |

## In the browser

The shortcuts in the table work even when the page has keyboard focus. Copy, paste, cut, select all and undo inside the page (`⌘C`, `⌘V`, `⌘X`, `⌘A`, `⌘Z`) go to the page.

## macOS menu bar

The menu bar at the top of the screen has the cozzle menus. Each item shows its shortcut from the table above.[^menubar] The menu names follow the cozzle language.

| Menu | Items |
|---|---|
| cozzle | About cozzle, Settings…, Services, Hide cozzle, Hide Others, Show All, Quit cozzle |
| File | New terminal tab, New browser tab, New Git graph tab, Open workspace…, Close workspace, Save, Close tab |
| Edit | Undo, Redo, Cut, Copy, Paste, Select all, Find |
| View | Command palette, hide or show sidebar, panel and workspace, Split or join view, right panel sections, larger or smaller terminal text |
| Go | Next and previous tab, Go to tab (1–9), Duplicate tab, Rename tab, browser back, forward, reload, address bar and viewport size |
| Window | Minimize, Zoom, Bring All to Front |
| Help | cozzle Wiki, Report an Issue…, Keyboard Shortcuts |

**About cozzle** opens an info panel with the name, version, repository link and MIT license. Other operating systems do not have an info panel yet.

[^shortcuts]: [src/shortcuts.rs](../../src/shortcuts.rs)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
