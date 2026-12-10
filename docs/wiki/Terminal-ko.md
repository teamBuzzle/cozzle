---
type: Guide
title: "터미널"
description: "터미널 탭의 키, 터미널 안 찾기, 터미널 설정을 다룹니다."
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
  - id: term-scroll
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/term_scroll.rs
    title: "src/term_scroll.rs"
  - id: ghostty
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ghostty.rs
    title: "src/ghostty.rs"
  - id: key-route
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/key_route.rs
    title: "src/key_route.rs"
---

[English](Terminal.md) | 한국어

# 터미널

터미널 탭은 Ghostty 엔진으로 그립니다.[^readme] 셸은 탭의 작업 폴더에서 시작하고, `cd`로 옮기면 탭의 작업 폴더도 따라 바뀝니다. 작업 폴더는 하단 상태 줄 오른쪽에 보입니다.

## 열기와 닫기

- `⌘T`: 새 터미널. 시작 폴더는 [설정](Settings-ko.md#터미널)의 **새 탭 폴더**를 따릅니다(기본 워크스페이스 루트).
- 파일 패널에서 폴더 우클릭 → **여기서 터미널 열기**
- 셸이 끝나면(`exit`) 탭이 닫힙니다. 비정상 종료면 [알림](Side-Panels-ko.md#알림)에 종료 코드가 남습니다.
- 프로그램이 돌고 있는 탭은 한 번 더 닫아야 닫힙니다. 프롬프트에서 기다리는 셸은 프롬프트 도우미가 뒤에서 돌아도 여기에 들지 않습니다. 설정 → 터미널 → **실행 중이면 닫기 확인**으로 끕니다. 에이전트가 `cozzle tab close`로 닫을 때는 묻지 않습니다.

보지 않는 터미널도 뒤에서 계속 돕니다. 에이전트는 `cozzle tab read`로 백그라운드 터미널 화면도 읽습니다.

## 탭 이름

터미널 탭 이름은 그 안에서 도는 프로그램을 따릅니다. 탭 줄, 왼쪽 사이드바, `cozzle tab list`에 모두 같은 이름이 보입니다.[^workspace] 예를 들어 Claude Code를 켜면 탭 이름이 **Claude Code**가 되고, 프로그램이 끝나 셸로 돌아오면 다시 **터미널**이 됩니다.

이름은 아래 순서로 정합니다.

1. 직접 붙인 이름(탭을 두 번 누르거나 `cozzle tab rename`)
2. 알려진 프로그램: `claude` → **Claude Code**, `codex` → **Codex**, `vim` → **Vim**, `nvim` → **Neovim**, `ssh web1` → **ssh web1**. 패키지 실행기는 **npm run dev**, **pnpm dev**, **cargo run**, **python manage.py runserver**처럼 짧게 씁니다. `node`나 `python`으로 도는 프로그램은 스크립트 이름을 씁니다.
3. 프로그램이 정한 제목(OSC 0·2). 폴더 경로면 쓰지 않습니다.
4. 프로그램 파일 이름(예: **htop**)
5. 셸 프롬프트에서는 **터미널**

## 우클릭 메뉴

터미널에서 우클릭하면 메뉴가 열립니다. Claude Code나 Vim처럼 마우스를 쓰는 프로그램이 돌고 있어도 열립니다.[^term-link]

- 고른 글이 없으면 먼저 포인터 아래 낱말을 고릅니다. 그래서 **복사**를 누르면 그 낱말이 복사됩니다. 낱말은 빈칸·따옴표·괄호가 없는 글자 묶음이라 `src/app.rs` 같은 경로도 한 낱말입니다.
- **⇧우클릭**은 마우스를 쓰는 프로그램에 보통 우클릭으로 넘깁니다. 그런 프로그램이 없으면 메뉴가 열립니다.

| 항목 | 키 | 하는 일 |
|---|---|---|
| 복사 | `⌘C` | 고른 글을 복사합니다. 고른 글이 없으면 흐리게 보입니다. |
| 붙여넣기 | `⌘V` | `⌘V`와 같습니다. 글은 그대로 붙이고(여러 줄이면 먼저 묻습니다), 이미지는 `Ctrl+V`를 보내 Claude Code·Codex가 직접 읽게 하고(셸에는 보내지 않습니다), 파일은 따옴표로 감싼 경로를 붙입니다. |
| 모두 선택 | `⌘A` | 화면을 모두 고릅니다. |
| 화면 지우기 | `⌘K` | 폼 피드를 보냅니다. 대부분의 셸에서 화면이 지워집니다. |
| 찾기… | `⌘F` | [찾기 줄](#터미널에서-찾기)을 엽니다. |
| 오른쪽에 나눠 보기 / 아래에 나눠 보기 | | 같은 폴더에서 새 터미널을 열어 옆이나 아래 칸에 둡니다. |
| 여기서 새 터미널 탭 | | 같은 폴더에서 새 터미널 탭을 엽니다. |
| 작업 폴더 경로 복사, Finder에서 보기 | | |
| 탭 이름 바꾸기 | `F2` | |
| 탭 닫기 | `⌘W` | |

웹 주소 위에서 우클릭하면 메뉴 맨 위에 **cozzle 브라우저에서 열기**, **기본 브라우저에서 열기**, **주소 복사**가 붙습니다.

웹 주소(프로그램이 OSC 8로 붙인 링크 포함)를 누르면 이 세 항목이 작은 메뉴로 뜹니다. `⌘`클릭은 바로 기본 브라우저로 엽니다. Claude Code·Vim처럼 마우스를 쓰는 프로그램이 도는 중에도 같고, 주소를 누른 것은 그 프로그램에 가지 않습니다.[^term-link]

macOS·Linux의 cozzle 터미널은 `BROWSER`를 cozzle 도우미로 둡니다. 그래서 `$BROWSER`로 링크를 여는 프로그램(Claude Code 등)도 기본 브라우저를 바로 열지 않고 같은 메뉴를 띄웁니다. 같은 주소를 1.5초 안에 다시 열면 메뉴는 한 번만 뜹니다.

## 스크롤

트랙패드는 손가락을 움직인 만큼, 글자 칸 높이마다 한 줄씩 스크롤합니다. 마우스 바퀴는 한 칸에 세 줄입니다. 마우스를 쓰는 프로그램에는 한 줄마다 바퀴 한 칸을 보내서 Claude Code와 Vim도 셸과 같은 빠르기로 스크롤합니다.[^term-scroll]

더 빠르거나 느리게 하려면 설정 › 터미널의 **스크롤 속도**를 바꾸거나 설정 파일에 `terminalScrollMultiplier`를 적습니다. 예: `"terminalScrollMultiplier": 1.5`. 기본값은 `1`, 범위는 `0.1`~`10`입니다. 프로젝트의 `.cozzle/settings.json`에도 적을 수 있습니다.

## 터미널에서 찾기

`⌘F`(macOS 밖 `Ctrl+Shift+F`)를 누르면 터미널 위 오른쪽에 찾기 줄이 뜹니다. 화면 밖 스크롤백까지 찾습니다.[^term-find]

1. 찾을 글자를 적습니다. 찾은 곳이 칠해지고 `3/12`처럼 개수가 나옵니다.
2. Enter나 `⌘G`로 다음, `⇧Enter`나 `⇧⌘G`로 이전 결과로 갑니다. 화면 밖이면 그 줄이 보이게 스크롤합니다.
3. `⌥⌘C`로 대소문자 구분을 켜고 끕니다.
4. Esc로 닫으면 포커스가 터미널로 돌아갑니다.

찾기를 열 때 스크롤백을 한 화면씩 넘기며 모으므로, 스크롤백이 길면 잠깐 "찾는 중…"이 보입니다.

## 줄 편집 키 (macOS)

macOS에서 흔히 쓰는 키를 셸이 아는 제어 문자로 바꿔 보냅니다.[^shortcuts]

| 키 | 동작 | 보내는 것 |
|---|---|---|
| `⌘←` | 줄 맨 앞으로 | `Ctrl+A` |
| `⌘→` | 줄 맨 끝으로 | `Ctrl+E` |
| `⌘⌫` | 커서 앞 줄 전체 지우기 | `Ctrl+U` |
| `⌥←` | 낱말 하나 앞으로 | `Esc b` |
| `⌥→` | 낱말 하나 뒤로 | `Esc f` |
| `⌥⌫` | 앞 낱말 지우기 | `Ctrl+W` |

Windows·Linux에서는 `Ctrl+←`·`Ctrl+→`가 낱말 이동입니다. 그 밖의 `Ctrl` 조합(`Ctrl+W`, `Ctrl+L` 등)은 셸로 그대로 갑니다. 그래서 macOS 밖의 cozzle 단축키는 `Ctrl+Shift` 조합을 씁니다.

## 터미널 키

| 동작 | macOS | Windows·Linux |
|---|---|---|
| 복사 | `⌘C` | `Ctrl+Shift+C` |
| 붙여넣기 | `⌘V` | `Ctrl+Shift+V` |
| 모두 선택 | `⌘A` | `Ctrl+Shift+A` |
| 화면 지우기 | `⌘K` | `Ctrl+Shift+K` |
| 찾기 | `⌘F` | `Ctrl+Shift+F` |
| 글자 키우기·줄이기 | `⌘=`·`⌘-` | `Ctrl+=`·`Ctrl+-` |
| 한 쪽 위·아래로 | `Shift+PageUp`·`Shift+PageDown` | 같음 |
| 맨 위·맨 아래로 | `Shift+Home`·`Shift+End` | 같음 |
| 한 줄 위·아래로 | `Shift+↑`·`Shift+↓` | 같음 |

입력기: 한글처럼 글자를 조합하는 입력기를 켜 두어도 `⌥1`…`⌥0`으로 워크스페이스를 고릅니다(조합하는 중에는 입력기 몫). 조합 중인 마지막 자모를 `⌫`로 지울 때 그 앞 글자까지 지우지 않습니다.[^key-route]

`⌘0`은 10번째 탭으로 가는 키라서 글자 크기 되돌리기에 쓰지 않습니다. 키로 바꾼 글자 크기는 그 자리에서만 바뀝니다. 저장되는 기본 크기는 설정에서 정합니다.

웹 주소(http·https)를 누르면 cozzle 브라우저에서 열기, 기본 브라우저에서 열기, 주소 복사 메뉴가 뜹니다. ⌘클릭하면 바로 기본 브라우저로 엽니다. 주소 위를 끌어 선택할 때는 메뉴가 뜨지 않고, 프로그램이 마우스를 쓰는 동안(vim·tmux)에는 누름이 프로그램으로 갑니다.

우클릭 메뉴: 복사(선택이 있을 때), 붙여넣기, 모두 선택, 화면 지우기, 작업 폴더 경로 복사, Finder에서 보기.

## 터미널 설정

[설정](Settings-ko.md#터미널) → 터미널에서 바꿉니다. 글꼴·모양·동작은 열린 터미널에 바로 들어가고, 셸과 스크롤백은 새 탭부터 적용됩니다.[^settings]

| 묶음 | 항목 |
|---|---|
| 글꼴 | 글꼴(설치된 고정폭 글꼴), 글자 크기, 굵기, 줄 간격 |
| 모양 | 색 테마(어둡게·밝게·검정), 커서 모양, 커서 깜빡임 |
| 동작 | 선택하면 복사, 여러 줄 붙여넣기 확인, 실행 중이면 닫기 확인, 벨 |
| 셸 | 셸과 셸 인자, 새 탭 폴더, 스크롤백 |

## Ghostty 설정 따르기

Mac에서 Ghostty를 이미 꾸며 두었다면 cozzle 터미널도 그 글꼴과 색을 그대로 쓸 수 있습니다. 설정 → 터미널 → **Ghostty 설정 따르기**를 켭니다. Ghostty 설정 파일이 있으면 처음부터 켜져 있고, 내 설정에만 두는 설정입니다.[^ghostty]

cozzle은 Ghostty와 같은 순서로 `$XDG_CONFIG_HOME/ghostty/`(기본 `~/.config/ghostty/`), 그다음 `~/Library/Application Support/com.mitchellh.ghostty/`의 `config.ghostty`·`config`를 읽고, `config-file`로 붙인 파일도 읽습니다. 읽기만 합니다. 파일 안의 어떤 것도 실행하지 않고, `command`·`keybind`처럼 쓰지 않는 키는 버립니다. 홈 폴더와 Ghostty 앱 밖의 파일은 읽지 않습니다.

| Ghostty 키 | cozzle 줄 |
|---|---|
| `font-family`(설치된 첫 글꼴, 나머지는 대체 글꼴), `font-size` | 글꼴, 글자 크기 |
| `adjust-cell-height` | 줄 간격 |
| `theme`(`light:A,dark:B` 포함), `background`, `foreground`, `palette`, `cursor-color`, `selection-background`, `selection-foreground` | 색 테마 |
| `cursor-style`, `cursor-style-blink` | 커서 모양, 커서 깜빡임 |
| `copy-on-select` | 선택하면 복사 |
| `window-padding-x`(없으면 `-y`), `window-padding-balance` | 줄 없음. 터미널 여백으로 씀 |

- cozzle에서 정한 값(내 설정이든 프로젝트 값이든)이 Ghostty 값보다 앞섭니다. Ghostty 값으로 채운 줄에는 파란 점과 **Ghostty**가 붙습니다.
- 테마는 `~/.config/ghostty/themes/`와 설치된 Ghostty 앱에서 찾습니다. `light:`·`dark:`는 macOS 화면 모드를 따릅니다.
- 스위치 밑 줄에 읽은 파일이 보입니다. 파일이 바뀌면 다시 읽고, **다시 읽기**를 눌러도 됩니다.
- Ghostty 글꼴이 설치되어 있지 않으면 설치된 다음 Ghostty 글꼴이나 기본 글꼴을 쓰고, 없는 글꼴 이름을 보입니다.
- `font-thicken`과 `background-opacity`는 쓰지 않습니다.

## 다시 켜도 살아 있는 터미널

cozzle은 터미널의 셸을 뒤에서 도는 작은 프로세스인 터미널 호스트(`cozzle-cli pty-host`)에서 돌립니다. 업데이트나 충돌로 cozzle을 다시 켜도 셸과 그 안의 프로그램은 계속 돌고, cozzle이 탭마다 제 터미널에 다시 붙습니다. 화면은 호스트가 쌓아 둔 출력으로 되살아나고 전체 화면 프로그램은 다시 그립니다.[^host]

- 호스트는 터미널마다 마지막 출력 2MB를 메모리에만 둡니다. 터미널 출력을 디스크에 쓰지 않습니다.
- 에이전트가 일하거나 답을 기다리는 중이거나, 에이전트 없는 탭에서 프로그램(개발 서버·빌드)이 돌 때 cozzle을 끄면(`⌘Q`, 메뉴, 창 닫기 단추) 그 탭 이름과 함께 **모두 끝내고 종료**, **백그라운드에서 계속**, **취소**를 묻습니다. 프롬프트에 앉은 에이전트와 쉬는 셸은 세지 않습니다. 잃을 것이 없으면 바로 끕니다. Dock에서 끄기·로그아웃은 묻지 않습니다. **실행 중이면 닫기 확인**을 끄면 묻지 않습니다.
- **모두 끝내고 종료**는 터미널을 모두 닫고 호스트도 끝납니다. **백그라운드에서 계속**은 업데이트 때처럼 셸을 호스트에 살려 두고, 다음에 켠 cozzle이 다시 붙습니다. 끄는 동안 셸이 끝난 탭도 저장 세션에 남습니다. 묻는 창이 2초 안에 뜨지 못하면(창이 멈춤) 저장하지 않은 글이 없을 때 그냥 끕니다.
- 마지막 터미널이 닫혀도 호스트는 끝납니다.
- 호스트는 나만 열 수 있는 폴더(`$XDG_RUNTIME_DIR/cozzle` 또는 `~/Library/Caches/cozzle/pty`, 권한 0700)의 소켓에서만 듣고, 그 폴더의 토큰(권한 0600)을 내는 연결만 받습니다. 네트워크는 쓰지 않습니다. macOS와 Linux에서는 양쪽 모두 소켓 건너편이 같은 사용자인지도 확인합니다. 폴더가 나만의 폴더가 아니거나 소켓에 쓰기에 경로가 너무 길면 터미널을 앱 안에서 돌립니다.
- Windows(10 버전 1803 이상)에서는 `%LOCALAPPDATA%\cozzle\pty`의 AF_UNIX 소켓을 씁니다. 이 폴더는 Windows가 나와 관리자만 열게 합니다. 폴더가 링크면 쓰지 않고, 토큰 확인은 같지만 소켓 건너편 사용자는 확인하지 않습니다. 호스트가 셸마다 콘솔(ConPTY)을 쥐고, 터미널을 닫으면 그 콘솔을 닫아 그 안에서 돌던 프로그램도 끝납니다. 탭 이름은 셸이 마지막으로 띄운 프로그램에서 오고, 인자는 보지 못합니다.
- cozzle이 꺼진 동안 끝난 터미널은 그 탭에 새 셸을 띄우고, 옛 화면의 마지막 줄과 [시작하기 → cozzle 업데이트](Getting-Started-ko.md#cozzle-업데이트)의 복원을 이어 합니다.
- 터미널을 앱 안에서 돌리려면 `~/.config/cozzle/settings.json`에 `"persistentTerminals": false`를 넣습니다.

## cozzle이 터미널에 넣는 것

cozzle 터미널 안에서만 아래가 준비됩니다.

- `cozzle` 명령과 환경 변수 `COZZLE_ADDR`, `COZZLE_TOKEN`, `COZZLE_PID`(앱 프로세스), `COZZLE_TAB`, `COZZLE_CLI`, `COZZLE_WORKSPACE`(워크스페이스 루트). 이어지는 터미널에는 `COZZLE_TERM`(터미널 호스트 안의 번호)도 들어갑니다. [cozzle 명령](Cozzle-CLI-ko.md)
- 셸이 zsh·bash·sh면 `claude`, `codex` 셸 함수. 에이전트를 켤 때 안내와 권한 옵션을 붙입니다. [AI 에이전트](AI-Agents-ko.md)

- 셸 시작 파일(rc)을 읽은 뒤 cozzle 명령 폴더(`COZZLE_BIN`)를 다시 `PATH` 맨 앞에 둡니다. 시작 파일이 다른 폴더를 앞에 붙여도 그렇습니다. 시작 파일은 고치지 않습니다.
- 이어지는 터미널이 진짜 tmux 밖이면 `TMUX`, `TMUX_PANE`, `CLAUDE_CODE_TMUX_TRUECOLOR`와, 에이전트 팀 팀원을 탭으로 여는 `tmux` 명령. [AI 에이전트](AI-Agents-ko.md#cozzle-탭의-팀원)를 보세요. 시작 파일 뒤에 넣으므로 `TMUX`가 비었을 때 tmux를 켜는 시작 파일도 그대로 돕니다.

셸이 시작할 때 cozzle이 이 줄과 함수 정의를 입력하고 `clear`로 화면을 지웁니다. 정의 줄은 앞에 공백을 붙여 셸 기록에 남지 않게 합니다.

[^readme]: [README.md](../../README.md)
[^term-find]: [src/term_find.rs](../../src/term_find.rs)
[^shortcuts]: [src/shortcuts.rs](../../src/shortcuts.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^workspace]: [src/workspace.rs](../../src/workspace.rs)
[^ghostty]: [src/ghostty.rs](../../src/ghostty.rs)
[^key-route]: [src/key_route.rs](../../src/key_route.rs)
[^host]: [src/pty_host.rs](../../src/pty_host.rs)
[^term-link]: [src/term_link.rs](../../src/term_link.rs)
[^term-scroll]: [src/term_scroll.rs](../../src/term_scroll.rs)
