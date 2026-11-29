---
type: Reference
title: "Settings"
description: "Every cozzle setting with its default value, the settings file and the other files cozzle uses."
tags: [settings]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: lsp
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/lsp/servers.rs
    title: "src/lsp/servers.rs"
---

English | [한국어](Settings-ko.md)

# Settings

This reference lists every cozzle setting, its default value, and the settings file.

Open Settings with the gear button at the top of the right panel, or press `⌘,` (`Ctrl+Shift+,` outside macOS). Settings has seven tabs: **Agent** (에이전트), **Terminal** (터미널), **Language servers** (언어 서버), **Browser** (브라우저), **Shortcuts** (단축키), **Extensions** (확장) and **Permissions** (권한). Changes are saved at once.[^app] Shortcuts, extensions and language server settings apply to all projects.

## This project and all projects

Settings live in two places. The value in effect is the default, overridden by **All projects**, overridden by **This project**.[^settings]

| In Settings | File | Applies to |
|---|---|---|
| **This project** (이 프로젝트) | `<project folder>/.cozzle/settings.json` | Only the project (workspace) open now. Only the keys in the file override |
| **All projects** (모든 프로젝트) | `~/.config/cozzle/settings.json` | Every project, for each setting that has no project value |

- Every setting shows the value in effect, whichever file you save to.
- Choose where changes go with the **Save changes** (변경 사항 저장) pop-up button at the top of Settings: **This project** (the menu item shows the folder name) or **All projects**. When a project is open, it starts on **This project**. With no project open, the button is hidden and only **All projects** applies.
- Choosing a target does not create a file. cozzle creates `.cozzle/settings.json` the first time a change gives the project a value, and shows **.cozzle/settings.json 만듦** (created) with **Show** (보기), which opens the file in an editor tab. cozzle does not add the file to `.gitignore`, so your team can share it.
- A setting with a project value shows a blue dot and **This project** (이 프로젝트). Hover over the row to show **Use all-projects value** (모든 프로젝트 값으로), which removes the project value. While saving to **All projects**, the link is always shown, and a change to that setting shows **이 프로젝트 값이 우선** (this project's value wins) because the project value still applies.
- A setting that a project file cannot hold shows a lock and **All projects** (모든 프로젝트). It always saves to `~/.config/cozzle/settings.json`.
- Open terminals and browser tabs use the values of their own project. When a file changes outside cozzle, cozzle reads it again within a few seconds.
- Both files accept `//` and `/* */` comments and trailing commas.

A project file comes with the repository, so someone else can write it. cozzle limits what it accepts:

| Kind | Settings |
|---|---|
| Any value | Terminal font, size, weight, line height, color theme, cursor shape, cursor blink, copy on select, bell, new tab folder, scrollback; browser search engine, new tab viewport size, zoom; usage gauge |
| Safer value only | Skip permission prompts can only be turned off. Confirm multi-line paste and confirm close while running can only be turned on. Changing them the other way while saving to **This project** saves to all projects, removes the project value, and shows **모든 프로젝트에 저장함** (saved to all projects) |
| All projects only | Language, shell and shell arguments, new tab start page, new-window links, prevent sleep while working, system notifications, check for updates automatically, shortcuts, extensions |

- Keys that are not accepted are ignored, and a notification tells you. A file that cannot be read is ignored as a whole, and Settings does not overwrite it.
- cozzle neither reads nor writes the `.cozzle` folder or the settings file if it is a symbolic link.

Agents only read values, with `cozzle settings`. See [cozzle CLI](Cozzle-CLI.md#read-settings).

## Agent

| Setting | Default | Description |
|---|---|---|
| Language (언어 / Language) | Use System Setting (시스템 설정 따르기) | The language of the cozzle window and menu bar: Use System Setting, 한국어, English, 日本語, 简体中文, Español, Português (Brasil), Deutsch or Français. Use System Setting picks the first of these in the macOS language order (System Settings > General > Language & Region), or English if none match. The change applies at once, without a restart. The title always contains "Language", so you can find the row in any language. All projects only |
| Usage gauge (사용량 표시) | Remaining (남은 양) | What the usage batteries in the status bar show: **Remaining** fills by the part left, **Used** (사용한 양) fills by the part used. The tooltip says which one is shown. See [AI agents](AI-Agents.md#usage-and-context-display) |
| Skip permission prompts (권한 확인 없이 실행) | On | Runs Claude Code and Codex started in cozzle terminals without permission prompts. Applies to sessions started afterwards. See [AI agents](AI-Agents.md#skip-permission-prompts) |
| Prevent sleep while working (작업 중 잠자기 막기) | On | Keeps the screen on and the computer awake while Claude Code or Codex runs. macOS and Linux only. See [AI agents](AI-Agents.md#prevent-sleep-while-working) |
| System notifications (시스템 알림) | On | Also shows notifications in the operating system's notification center. Check it with the **Test notification** (알림 테스트) button below. See [Notifications](Side-Panels.md#notifications) |
| Check for updates automatically (업데이트 자동 확인) | On | Checks GitHub Releases for a new version 10 seconds after launch and every 6 hours. **Check for Updates…** (업데이트 확인…) in the menu works even when this is off. See [Security and privacy](Security-and-Privacy.md#outbound-network-requests)[^update] |

## Terminal

Font, appearance and behavior apply to open terminals at once. Shell and scrollback apply to new tabs.[^settings]

| Group | Setting | Default | Values |
|---|---|---|---|
| Font (글꼴) | Font (글꼴) | Default (기본) | Installed monospace fonts |
| Font | Size (글자 크기) | 13 | 9–24, steps of 1 with `−` and `+` |
| Font | Weight (굵기) | Normal (보통) | Normal, light, medium, bold |
| Font | Line height (줄 간격) | 1.0 | 1.0–2.0, steps of 0.1 |
| Appearance (모양) | Color theme (색 테마) | Dark (어둡게) | Dark, light (밝게), black (검정) |
| Appearance | Cursor shape (커서 모양) | Program setting (프로그램 설정) | Program setting, block, bar, underline |
| Appearance | Cursor blink (커서 깜빡임) | On | |
| Behavior (동작) | Copy on select (선택하면 복사) | Off | |
| Behavior | Confirm multi-line paste (여러 줄 붙여넣기 확인) | On | Asks before a paste whose lines could run one by one |
| Behavior | Confirm close while running (실행 중이면 닫기 확인) | On | A tab with a running program closes only on the second try |
| Behavior | Bell (벨) | Off (끔) | Off, sound (소리), screen flash (화면 깜빡임) |
| Shell (셸) | Shell (셸) | Login shell (로그인 셸) | Login shell, or a shell from `/etc/shells`. Choosing one adds a **Shell arguments** (셸 인자) field |
| Shell | New tab folder (새 탭 폴더) | Workspace root (워크스페이스 루트) | Workspace root, current tab folder, home |
| Shell | Scrollback (스크롤백) | Default (10 MB) | Default (10 MB), 1,000 lines, 10,000 lines, 100,000 lines |

## Language servers

A language server is a program that gives the file editor code completion, go to definition and error marks for one language. The **Language servers** (언어 서버) tab lists one server per language.[^lsp]

| State | What you see |
|---|---|
| Installed | A green dot and the server's path. **Running** (실행 중) while it serves an open file |
| Not installed | **Install** (설치). The line below names the install tool, such as `npm`, `brew`, `rustup`, `go` or `pipx` |
| Install tool missing | **Needed install tool** (필요한 설치 도구) with the tool's name, a disabled **Install**, and **How to install** (설치 방법), which opens the tool's install page |
| Installing | **Installing…** (설치 중…) |
| Install failed | A red dot, **Could not install** (설치하지 못했습니다) and **Retry** (다시 시도) |

To install a server:

1. Click **Install** (설치) next to the language.
2. A new terminal tab named `<language> 서버 설치` opens in the current workspace and runs the install command. Watch the output there.
3. When the command ends, the tab shows the server's path, or **Retry** (다시 시도) if cozzle still cannot find the server.

- Install commands come only from the table built into cozzle. Files in a workspace cannot change them.
- The command runs from your home folder, so project files such as `.npmrc` do not affect it.
- Language servers start only in folders you trust. The tab lists **Trusted folders** (신뢰한 폴더) with **Cancel** (취소), and **Use servers inside the workspace** (워크스페이스 안 서버 쓰기), which is off by default.
- To use a server at another path, set `"servers": {"rust": "/absolute/path"}` in `~/.config/cozzle/language.json`.

## Browser

| Setting | Default | Description |
|---|---|---|
| Search engine (검색 엔진) | Google | Google, Bing, DuckDuckGo, Naver (네이버). Text in the address bar that is not an address is searched here |
| New tab start page (새 탭 시작 페이지) | Blank page (빈 페이지) | A blank page, or **Use current address** (지금 보는 주소로). Only `http` and `https` addresses are accepted |
| New tab viewport size (새 탭 화면 크기) | Fit | Fit, mobile, tablet, PC, TV |
| Zoom (확대 비율) | 100% | 75%, 90%, 100%, 110%, 125%, 150%, 175% |
| Open new-window links in the default browser (새 창 링크를 기본 브라우저로 열기) | Off | When off, new-window links open in the same tab |
| Site data (사이트 데이터) | | **Clear cookies and site data** (쿠키·사이트 데이터 지우기) → **Clear all** (모두 지우기). This signs you out of every site |

How sign-ins are kept is described in [Browser](Browser.md#staying-signed-in).

## Shortcuts

Lists every shortcut with the keys of your operating system. You cannot change keys here. See [Keyboard shortcuts](Keyboard-Shortcuts.md).

## Extensions

Install, turn on, turn off and delete browser extensions (folder, `.zip`, `.crx`) and user scripts (`.user.js`). To delete one, click **Delete** (삭제) and confirm with **Really delete** (정말 삭제). Extensions run only on macOS 15.4 or later. See [Browser](Browser.md#extensions-and-user-scripts).[^extensions]

## Settings file

User settings are in `~/.config/cozzle/settings.json` (`%USERPROFILE%\.config\cozzle\settings.json` on Windows). A project file, `.cozzle/settings.json`, has the same shape and holds only the keys it overrides.

```json
{
  "terminalFontSize": 13.0,
  "terminalTheme": "dark",
  "terminalShell": null,
  "bypassPermissions": true,
  "keepAwake": true,
  "systemNotifications": true,
  "language": "system",
  "usageDisplay": "remaining",
  "browser": {
    "searchEngine": "google",
    "startPage": null,
    "device": "fit",
    "zoom": 1.0,
    "externalLinks": false
  }
}
```

This is an excerpt. The file also holds every terminal setting: `terminalFont`, `terminalFontWeight`, `terminalLineHeight`, `terminalCursor`, `terminalCursorBlink`, `terminalCopyOnSelect`, `terminalPasteWarning`, `terminalConfirmClose`, `terminalBell`, `terminalShellArgs`, `terminalStartDir` and `terminalScrollback`.

- If the file is missing or broken, cozzle uses the defaults.
- Unknown values become the default, and values out of range become the nearest limit.
- If saving fails, the Settings panel shows "설정을 저장하지 못했습니다" (could not save settings) and the reason.

## Other files cozzle uses

| Path | Contents |
|---|---|
| `<workspace root>/.cozzle/settings.json` | This project's settings. See [above](#this-project-and-all-projects) |
| `~/.config/cozzle/session.json` | Workspaces, tabs, split view and sidebars to restore. See [Session restore](Getting-Started.md#session-restore) |
| `~/.config/cozzle/browser-session-cookies.plist` | Browser session cookies (macOS, mode 600) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json` | Installed extensions and user scripts, and the list of turned-off items |
| `~/.config/cozzle/language.json` | Trusted folders for language servers, the workspace server switch and server paths |
| `~/.cache/cozzle/avatars-v2/` | Commit author avatar cache |
| `~/.cache/cozzle/bin-<id>/` | The `cozzle` command link for cozzle terminals |

[^app]: [src/app.rs](../../src/app.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^update]: [src/update.rs](../../src/update.rs)
[^lsp]: [src/lsp/servers.rs](../../src/lsp/servers.rs)
