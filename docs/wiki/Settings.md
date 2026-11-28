---
type: Reference
title: "Settings"
description: "Every Cozzle setting with its default value, the settings file and the other files Cozzle uses."
tags: [settings]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T08:30:00Z" }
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
---

English | [한국어](Settings-ko.md)

# Settings

This reference lists every Cozzle setting, its default value, and the settings file.

Open Settings with the gear button at the top of the right panel, or press `⌘,` (`Ctrl+Shift+,` outside macOS). Settings has five tabs: **Agent** (에이전트), **Terminal** (터미널), **Browser** (브라우저), **Shortcuts** (단축키) and **Extensions** (확장). Changes are saved at once.[^app] Shortcuts and extensions can be changed only in the user settings.

## User and workspace settings

Settings live in two places. The value in effect is the default, overridden by the user settings, overridden by the workspace settings.[^settings]

| Scope | File | Applies to |
|---|---|---|
| User | `~/.config/cozzle/settings.json` | Every workspace |
| Workspace | `<workspace root>/.cozzle/settings.json` | That workspace only. Only the keys in the file override |

- Choose the scope with the **User | Workspace** (사용자 | 워크스페이스) switch at the top of Settings. The save location appears below it.
- If the workspace file exists, Settings opens in the workspace scope. Otherwise it opens in the user scope.
- To create the workspace file, click **Create settings for this workspace** (이 워크스페이스 전용 설정 만들기) in the workspace scope. Cozzle creates the `.cozzle/` folder on the first write and does not add it to `.gitignore`, so your team can share it.
- A setting that the workspace overrides shows **Overridden in this workspace** (이 워크스페이스에서 덮어씀). Click **Revert to user value** (사용자 값으로 되돌리기) to remove the override.
- Open terminals and browser tabs use the values of their own workspace. When a file changes outside Cozzle, Cozzle reads it again within a few seconds.
- Both files accept `//` and `/* */` comments and trailing commas.

A workspace file comes with the repository, so someone else can write it. Cozzle limits what it accepts:

| Kind | Settings |
|---|---|
| Any value | Terminal font, size, weight, line height, color theme, cursor shape, cursor blink, copy on select, bell, new tab folder, scrollback; browser search engine, new tab viewport size, zoom |
| Safer value only | Skip permission prompts can only be turned off. Confirm multi-line paste and confirm close while running can only be turned on. Changing them the other way in the workspace scope saves to the user settings |
| User settings only | Shell and shell arguments, new tab start page, ⌘-clicked links, new-window links, prevent sleep while working, system notifications, shortcuts, extensions |

- Keys that are not accepted are ignored, and a notification tells you. A file that cannot be read is ignored as a whole, and Settings does not overwrite it.
- Cozzle neither reads nor writes the `.cozzle` folder or the settings file if it is a symbolic link.

Agents only read values, with `cozzle settings`. See [Cozzle CLI](Cozzle-CLI.md#read-settings).

## Agent

| Setting | Default | Description |
|---|---|---|
| Skip permission prompts (권한 확인 없이 실행) | On | Runs Claude Code and Codex started in Cozzle terminals without permission prompts. Applies to sessions started afterwards. See [AI agents](AI-Agents.md#skip-permission-prompts) |
| Prevent sleep while working (작업 중 잠자기 막기) | On | Keeps the screen on and the computer awake while Claude Code or Codex runs. macOS and Linux only. See [AI agents](AI-Agents.md#prevent-sleep-while-working) |
| System notifications (시스템 알림) | On | Also shows notifications in the operating system's notification center. Check it with the **Test notification** (알림 테스트) button below. See [Notifications](Side-Panels.md#notifications) |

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
| Behavior | ⌘-clicked links (⌘클릭한 링크) | Default browser (기본 브라우저) | Default browser, Cozzle browser tab |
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

User settings are in `~/.config/cozzle/settings.json` (`%USERPROFILE%\.config\cozzle\settings.json` on Windows). A workspace file, `.cozzle/settings.json`, has the same shape and holds only the keys it overrides.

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

This is an excerpt. The file also holds every terminal setting: `terminalFont`, `terminalFontWeight`, `terminalLineHeight`, `terminalCursor`, `terminalCursorBlink`, `terminalCopyOnSelect`, `terminalPasteWarning`, `terminalConfirmClose`, `terminalBell`, `terminalLinks`, `terminalShellArgs`, `terminalStartDir` and `terminalScrollback`.

- If the file is missing or broken, Cozzle uses the defaults.
- Unknown values become the default, and values out of range become the nearest limit.
- If saving fails, the Settings panel shows "설정을 저장하지 못했습니다" (could not save settings) and the reason.

## Other files Cozzle uses

| Path | Contents |
|---|---|
| `<workspace root>/.cozzle/settings.json` | Workspace settings. See [above](#user-and-workspace-settings) |
| `~/.config/cozzle/session.json` | Workspaces, tabs, split view and sidebars to restore. See [Session restore](Getting-Started.md#session-restore) |
| `~/.config/cozzle/browser-session-cookies.plist` | Browser session cookies (macOS, mode 600) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json` | Installed extensions and user scripts, and the list of turned-off items |
| `~/.cache/cozzle/avatars/` | Commit author avatar cache |
| `~/.cache/cozzle/bin-<id>/` | The `cozzle` command link for Cozzle terminals |

[^app]: [src/app.rs](../../src/app.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
