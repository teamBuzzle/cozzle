---
type: Reference
title: "Settings"
description: "Every Cozzle setting with its default value, the settings file and the other files Cozzle uses."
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
---

English | [한국어](Settings-ko.md)

# Settings

This reference lists every Cozzle setting, its default value, and the settings file.

Open Settings with the gear button at the top of the right panel, or press `⌘,` (`Ctrl+Shift+,` outside macOS). Settings has five tabs: **Agent** (에이전트), **Terminal** (터미널), **Browser** (브라우저), **Shortcuts** (단축키) and **Extensions** (확장). Changes are saved at once.[^app] Shortcuts, extensions and language settings apply to all projects.

## This project and all projects

Settings live in two places. The value in effect is the default, overridden by **All projects**, overridden by **This project**.[^settings]

| In Settings | File | Applies to |
|---|---|---|
| **This project** (이 프로젝트) | `<project folder>/.cozzle/settings.json` | Only the project (workspace) open now. Only the keys in the file override |
| **All projects** (모든 프로젝트) | `~/.config/cozzle/settings.json` | Every project, for each setting that has no project value |

- Choose where to save with the **This project | All projects** switch at the top of Settings. The two lines below it say what the choice means and which file it writes.
- When a project is open, Settings opens on **This project**. Cozzle creates `.cozzle/settings.json` the first time you change a setting there, and does not add it to `.gitignore`, so your team can share it. With no project open, only **All projects** applies.
- A setting with a project value shows a blue dot and **This project's value** (이 프로젝트 값). Click **Use all-projects value** (모든 프로젝트 값으로) to remove it. Under **All projects**, the same setting shows **Different in this project** (이 프로젝트에서는 다른 값).
- A setting that a project file cannot hold shows **Applies to all projects** (모든 프로젝트에 적용). Changing it under **This project** still writes `~/.config/cozzle/settings.json`.
- Open terminals and browser tabs use the values of their own project. When a file changes outside Cozzle, Cozzle reads it again within a few seconds.
- Both files accept `//` and `/* */` comments and trailing commas.

A project file comes with the repository, so someone else can write it. Cozzle limits what it accepts:

| Kind | Settings |
|---|---|
| Any value | Terminal font, size, weight, line height, color theme, cursor shape, cursor blink, copy on select, bell, new tab folder, scrollback; browser search engine, new tab viewport size, zoom |
| Safer value only | Skip permission prompts can only be turned off. Confirm multi-line paste and confirm close while running can only be turned on. Changing them the other way under **This project** saves to all projects |
| All projects only | Shell and shell arguments, new tab start page, new-window links, prevent sleep while working, system notifications, check for updates automatically, shortcuts, extensions |

- Keys that are not accepted are ignored, and a notification tells you. A file that cannot be read is ignored as a whole, and Settings does not overwrite it.
- Cozzle neither reads nor writes the `.cozzle` folder or the settings file if it is a symbolic link.

Agents only read values, with `cozzle settings`. See [Cozzle CLI](Cozzle-CLI.md#read-settings).

## Agent

| Setting | Default | Description |
|---|---|---|
| Skip permission prompts (권한 확인 없이 실행) | On | Runs Claude Code and Codex started in Cozzle terminals without permission prompts. Applies to sessions started afterwards. See [AI agents](AI-Agents.md#skip-permission-prompts) |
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

- If the file is missing or broken, Cozzle uses the defaults.
- Unknown values become the default, and values out of range become the nearest limit.
- If saving fails, the Settings panel shows "설정을 저장하지 못했습니다" (could not save settings) and the reason.

## Other files Cozzle uses

| Path | Contents |
|---|---|
| `<workspace root>/.cozzle/settings.json` | This project's settings. See [above](#this-project-and-all-projects) |
| `~/.config/cozzle/session.json` | Workspaces, tabs, split view and sidebars to restore. See [Session restore](Getting-Started.md#session-restore) |
| `~/.config/cozzle/browser-session-cookies.plist` | Browser session cookies (macOS, mode 600) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json` | Installed extensions and user scripts, and the list of turned-off items |
| `~/.cache/cozzle/avatars/` | Commit author avatar cache |
| `~/.cache/cozzle/bin-<id>/` | The `cozzle` command link for Cozzle terminals |

[^app]: [src/app.rs](../../src/app.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^update]: [src/update.rs](../../src/update.rs)
