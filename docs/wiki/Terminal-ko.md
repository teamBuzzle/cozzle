---
type: Guide
title: "터미널"
description: "터미널 탭의 키, 터미널 안 찾기, 터미널 설정을 다뤄요."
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

[English](Terminal.md) | 한국어

# 터미널

터미널 탭은 Ghostty 엔진으로 그려요.[^readme] 셸은 탭의 작업 폴더에서 시작해요. `cd`로 옮기면 탭의 작업 폴더도 따라 바뀌어요. 작업 폴더는 하단 상태 줄 오른쪽에 보여요.

## 열기와 닫기

- `⌘T`: 새 터미널. 시작 폴더는 [설정](Settings-ko.md#터미널)의 **새 탭 폴더**를 따라요(기본 워크스페이스 루트).
- 파일 패널에서 폴더 우클릭 → **여기서 터미널 열기**
- 셸이 끝나면(`exit`) 탭이 닫혀요. 비정상 종료면 [알림](Side-Panels-ko.md#알림)에 종료 코드가 남아요.
- 프로그램이 돌고 있는 탭은 한 번 더 닫아야 닫혀요. 프롬프트에서 기다리는 셸은 프롬프트 도우미가 뒤에서 돌아도 여기에 들지 않아요. 설정 → 터미널 → **실행 중이면 닫기 확인**으로 꺼요. `cozzle tab close`는 확인 창을 띄우지 않아요. 다만 에이전트는 자기가 열지 않은 탭에서 프로그램이 돌고 있으면 닫을 수 없어요.
- 탭을 닫으면 셸과 앞에서 도는 프로그램에 종료 신호(SIGHUP)를 보내요. macOS에서는 5초 뒤에도 앞에서 돌고 있는 프로그램을 강제로 끝내요. 따로 떼어 낸 프로그램(`nohup`, `setsid`, `tmux`)은 계속 돌아요. 0.29.0 이하에서 업데이트했으면 옛 [터미널 호스트](#다시-켜도-살아-있는-터미널)가 끝난 뒤부터 이렇게 동작해요. 호스트는 터미널을 모두 닫거나, cozzle을 끌 때 **모두 끝내고 종료**를 고르면 끝나요.

보지 않는 터미널도 뒤에서 계속 돌아가요. 에이전트는 `cozzle tab read`로 백그라운드 터미널 화면도 읽어요.

저장한 서버의 터미널을 비밀번호 입력 없이 여는 방법은 [SSH 로그인](Settings-ko.md#ssh-로그인)에 있어요.

## 탭 이름

터미널 탭 이름은 그 안에서 도는 프로그램을 따라요. 탭 줄, 왼쪽 사이드바, `cozzle tab list`에 모두 같은 이름이 보여요.[^workspace] 예를 들어 Claude Code를 켜면 탭 이름이 **Claude Code**가 돼요. 프로그램이 끝나 셸로 돌아오면 다시 **터미널**이 돼요.

이름은 아래 순서로 정해요.

1. 직접 붙인 이름(탭을 두 번 누르거나 `cozzle tab rename`)
2. 알려진 프로그램: `claude` → **Claude Code**, `codex` → **Codex**, `vim` → **Vim**, `nvim` → **Neovim**, `ssh web1` → **ssh web1**. 패키지 실행기는 **npm run dev**, **pnpm dev**, **cargo run**, **python manage.py runserver**처럼 짧게 써요. `node`나 `python`으로 도는 프로그램은 스크립트 이름을 써요.
3. 프로그램이 정한 제목(OSC 0·2). 폴더 경로면 쓰지 않아요.
4. 프로그램 파일 이름(예: **htop**)
5. 셸 프롬프트에서는 **터미널**

## 터미널에 파일 끌어다 놓기

1. 파일 관리자에서 파일이나 폴더를 하나 이상 터미널 위로 끌어오세요. 다른 칸에 포커스가 있어도 파일을 받을 터미널이 강조돼요.
2. 놓으세요. 따옴표로 감싼 경로가 공백으로 나뉘어 프롬프트에 들어가요. 그 터미널로 포커스가 옮겨 가요. Enter는 누르지 않아요.

| 놓는 곳 | 결과 |
|---|---|
| 셸 | 경로를 인자로 입력해요. 앞에 있는 셸(zsh·bash·sh·fish·Nushell, PowerShell, 명령 프롬프트)에 맞춰 따옴표를 붙여요. |
| Claude Code, Codex | 에이전트가 경로에서 이미지를 첨부해요. 다른 파일은 프롬프트에 경로로 남아요. |
| 원격·컨테이너 터미널 | 내 컴퓨터의 경로를 그대로 입력해요. 파일은 복사하지 않아요. 그쪽에 같은 경로가 없으면 프로그램이 열지 못해요. |

zsh와 bash에서는 파일 이름에 든 제어 문자나 줄바꿈을 `\012` 같은 이스케이프로 써요. 그래서 파일 이름이 키를 누른 것처럼 동작하지 않아요. 복사한 파일을 붙여넣을 때도 똑같아요.

셸에 안전하게 쓸 방법이 없는 이름이면 아무것도 입력하지 않아요. 대신 파일 이름을 바꾸라고 알려요. 다른 셸에서 이름에 제어 문자가 있거나, 명령 프롬프트에서 `%`가 두 개 이상 있을 때 그래요.

`ssh`, `tmux`, `vim`, 컨테이너, 위에 없는 셸처럼 다른 것이 앞에 있으면 어떤 셸이 글을 읽는지 알 수 없어요. 그때는 경로를 작은따옴표로만 감싸요. 따옴표나 `` ` $ % ! ; & | < > ^ ``가 든 이름도 거부해요.

## 우클릭 메뉴

터미널에서 우클릭하면 메뉴가 열려요. Claude Code나 Vim처럼 마우스를 쓰는 프로그램이 돌고 있어도 열려요.[^term-link]

- 고른 글이 없으면 먼저 포인터 아래 낱말을 골라요. 그래서 **복사**를 누르면 그 낱말이 복사돼요. 낱말은 빈칸·따옴표·괄호가 없는 글자 묶음이라 `src/app.rs` 같은 경로도 한 낱말이에요.
- **⇧우클릭**은 마우스를 쓰는 프로그램에 보통 우클릭으로 넘겨요. 그런 프로그램이 없으면 메뉴가 열려요.

| 항목 | 키 | 하는 일 |
|---|---|---|
| 복사 | `⌘C` | 고른 글을 복사해요. 고른 글이 없으면 흐리게 보여요. |
| 붙여넣기 | `⌘V` | `⌘V`와 같아요. 글은 그대로 붙이고(여러 줄이면 먼저 물어요), 이미지는 `Ctrl+V`를 보내 Claude Code·Codex가 직접 읽게 하고(셸에는 보내지 않아요), 파일은 [따옴표로 감싼 경로](#터미널에-파일-끌어다-놓기)를 붙여요. |
| 모두 선택 | `⌘A` | 화면을 모두 골라요. |
| 화면 지우기 | `⌘K` | 폼 피드를 보내요. 대부분의 셸에서 화면이 지워져요. |
| 찾기… | `⌘F` | [찾기 줄](#터미널에서-찾기)을 열어요. |
| 오른쪽에 나눠 보기 / 아래에 나눠 보기 | | 같은 폴더에서 새 터미널을 열어 옆이나 아래 칸에 둬요. |
| 여기서 새 터미널 탭 | | 같은 폴더에서 새 터미널 탭을 열어요. |
| 작업 폴더 경로 복사, Finder에서 보기 | | |
| 탭 이름 바꾸기 | `F2` | |
| 탭 닫기 | `⌘W` | |

웹 주소 위에서 우클릭하면 메뉴 맨 위에 **cozzle 브라우저에서 열기**, **기본 브라우저에서 열기**, **주소 복사**가 붙어요.

웹 주소(프로그램이 OSC 8로 붙인 링크 포함)를 누르면 이 세 항목이 작은 메뉴로 떠요. `⌘`클릭(Linux·Windows는 `Ctrl`클릭)은 바로 기본 브라우저로 열어요. Claude Code·Vim처럼 마우스를 쓰는 프로그램이 도는 중에도 같아요. 주소를 누른 것은 그 프로그램에 가지 않아요.[^term-link]

### 경로로 이미지 미리 보기

Claude Code 같은 프로그램은 그림의 경로만 출력해요. 그림을 보려면 이렇게 하세요.

1. 경로에 포인터를 잠시 두세요. 약 0.3초 뒤 옆에 작은 미리보기가 나와요. 파일의 실제 이름과 폴더도 보여요. 포인터가 벗어나면 사라져요.
2. 경로를 `⌘`클릭(Linux·Windows는 `Ctrl`클릭)하면 이미지 뷰어 탭으로 열려요([파일 편집기](File-Editor-ko.md)). Linux·Windows에서 마우스를 쓰는 프로그램이 도는 중에는 `Ctrl`클릭이 그 프로그램에 가요. 이때는 `Super`나 `Windows` 키를 누른 채 클릭하세요.

그냥 누르기와 글 선택은 전과 같아요. 마우스를 쓰는 프로그램에서도 같아요.[^term-image]

절대 경로, 그 터미널에서 도는 프로그램의 폴더 기준 상대 경로, `~/`나 `file://`로 시작하는 경로를 알아봐요. 공백·따옴표가 있거나 뒤에 `:12`가 붙거나 다음 줄로 이어져도 돼요.[^image-path]

다음 경우에는 미리보기도 알림도 나오지 않아요.

| 경우 | 이유 |
|---|---|
| 파일이 없거나 깨졌거나 이미지가 아니거나, 이미지 뷰어의 한도를 넘을 때 | 보여줄 그림이 없어요. |
| 경로가 네트워크 공유·자동 마운트 폴더·장치에 있거나, 파일이 클라우드 드라이브에만 있을 때 | 프로그램이 출력한 경로 때문에 네트워크에 접속하지 않아요. |
| 터미널이 `ssh`나 `docker` 같은 컨테이너 명령, `sudo`, 원격 워크스페이스를 돌릴 때와 그 프로그램이 남긴 줄 | 그 경로는 그쪽 파일일 수 있어요. 내 컴퓨터에 있는 같은 이름의 파일은 다른 파일이에요. |
| 터미널이 `tmux` 같은 프로그램을 돌릴 때 | 그 안의 칸이 어느 폴더와 컴퓨터를 보여주는지 cozzle이 알 수 없어요. |

cozzle이 모든 원격 명령을 알 수는 없어요. 에이전트가 자기 세션 안에서 실행한 명령, 바로 끝난 명령, 이미 끝난 스크립트 안의 명령이 그래요. 미리보기는 늘 내 컴퓨터의 파일을 보여주니 폴더를 확인하세요.

Windows에서는 절대 경로와 `~/`, `file://` 경로만 돼요. 실행 중인 프로그램의 폴더를 알 수 없기 때문이에요.

출력에 경로가 있는 것만으로는 아무것도 읽지 않아요. 포인터를 두면 글을 읽는 방법을 최대 24가지까지 시도해 파일이 있는지 확인해요. 그다음 찾은 파일 하나만 읽어요. 미리보기가 떠 있는 동안에는 파일 날짜를 확인해요. 그림이 바뀌면 바뀐 그림이 보여요.

macOS·Linux의 cozzle 터미널은 `BROWSER`를 cozzle 도우미로 둬요. 그래서 `$BROWSER`로 링크를 여는 프로그램(Claude Code 등)도 기본 브라우저를 바로 여는 대신 같은 메뉴를 띄워요. 같은 주소를 1.5초 안에 다시 열면 메뉴는 한 번만 떠요.

## 스크롤

트랙패드는 손가락을 움직인 만큼, 글자 칸 높이마다 한 줄씩 스크롤해요. 마우스 바퀴는 한 칸에 세 줄이에요. 마우스를 쓰는 프로그램에는 한 줄마다 바퀴 한 칸을 보내서 Claude Code와 Vim도 셸과 같은 빠르기로 스크롤해요.[^term-scroll]

더 빠르거나 느리게 하려면 설정 › 터미널의 **스크롤 속도**를 바꾸거나 설정 파일에 `terminalScrollMultiplier`를 적어요. 예: `"terminalScrollMultiplier": 1.5`. 기본값은 `1`, 범위는 `0.1`~`10`이에요. 프로젝트의 `.cozzle/settings.json`에도 적을 수 있어요.

## 터미널에서 찾기

`⌘F`(macOS 밖 `Ctrl+Shift+F`)를 누르면 터미널 위 오른쪽에 찾기 줄이 떠요. 화면 밖 스크롤백까지 찾아요.[^term-find]

1. 찾을 글자를 적어요. 찾은 곳이 칠해져요. `3/12`처럼 개수도 나와요.
2. Enter나 `⌘G`로 다음, `⇧Enter`나 `⇧⌘G`로 이전 결과로 가요. 화면 밖이면 그 줄이 보이게 스크롤해요.
3. `⌥⌘C`로 대소문자 구분을 켜거나 꺼요.
4. Esc로 닫으면 포커스가 터미널로 돌아가요.

찾기를 열 때 스크롤백을 한 화면씩 넘겨 모아요. 스크롤백이 길면 잠깐 "찾는 중…"이 보여요.

## 줄 편집 키 (macOS)

macOS에서 흔히 쓰는 키를 셸이 아는 제어 문자로 바꿔 보내요.[^shortcuts]

| 키 | 동작 | 보내는 것 |
|---|---|---|
| `⌘←` | 줄 맨 앞으로 | `Ctrl+A` |
| `⌘→` | 줄 맨 끝으로 | `Ctrl+E` |
| `⌘⌫` | 커서 앞 줄 전체 지우기 | `Ctrl+U` |
| `⌥←` | 낱말 하나 앞으로 | `Esc b` |
| `⌥→` | 낱말 하나 뒤로 | `Esc f` |
| `⌥⌫` | 앞 낱말 지우기 | `Ctrl+W` |

Windows·Linux에서는 `Ctrl+←`·`Ctrl+→`가 낱말 이동이에요. 그 밖의 `Ctrl` 조합(`Ctrl+W`, `Ctrl+L` 등)은 셸로 그대로 가요. 그래서 macOS 밖의 cozzle 단축키는 `Ctrl+Shift` 조합을 써요.

### vim의 Option 매핑이 동작하지 않을 때

macOS의 vim에서 `<M-x>`처럼 `Option`이나 `Ctrl+Option`에 글자를 더한 매핑이 동작하지 않아요. `Option+x`를 누르면 `≈`가 입력돼요. vim은 키를 읽는 방식을 `TERM`으로 골라요. cozzle의 `TERM`은 `xterm-256color`예요.

1. `~/.vimrc`에 이 줄을 넣어요(vim 9.1 이상): `set keyprotocol=xterm:kitty`
2. vim을 다시 켜요. 매핑이 동작해요.

vim 설정을 바꿀 수 없으면 셸 시작 파일에 `export TERM=xterm-ghostty`를 넣은 뒤 터미널을 새로 여세요. 대신 이 종류를 모르는 서버에서는 `ssh` 프롬프트가 크기를 바꿀 때마다 겹쳐 보여요.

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

입력기: 한글처럼 글자를 조합하는 입력기를 켜 두어도 `⌥1`…`⌥0`으로 워크스페이스를 골라요(조합하는 중에는 입력기 몫). 조합 중인 마지막 자모를 `⌫`로 지울 때 그 앞 글자까지 지우지 않아요. macOS에서는 웹 페이지를 누른 뒤 단축키로 터미널로 옮겨도 첫 키부터 터미널로 들어가요.[^key-route][^terminal-ime]

`⌘0`은 10번째 탭으로 가는 키예요. 그래서 글자 크기 되돌리기에는 쓰지 않아요. 키로 바꾼 글자 크기는 그 자리에서만 바뀌어요. 저장되는 기본 크기는 설정에서 정해요.

웹 주소(http·https)를 누르면 cozzle 브라우저에서 열기, 기본 브라우저에서 열기, 주소 복사 메뉴가 떠요. ⌘클릭하면 바로 기본 브라우저로 열어요. 주소 위를 끌어 선택할 때는 메뉴가 뜨지 않아요. 프로그램이 마우스를 쓰는 동안(vim·tmux)에는 누름이 프로그램으로 가요.

우클릭 메뉴: 복사(선택이 있을 때), 붙여넣기, 모두 선택, 화면 지우기, 작업 폴더 경로 복사, Finder에서 보기.

## 터미널 설정

[설정](Settings-ko.md#터미널) → 터미널에서 바꿔요. 글꼴·모양·동작은 열린 터미널에 바로 들어가요. 셸과 스크롤백은 새 탭부터 적용돼요.[^settings]

| 묶음 | 항목 |
|---|---|
| 글꼴 | 글꼴(설치된 고정폭 글꼴), 글자 크기, 굵기, 줄 간격 |
| 모양 | 색 테마(어둡게·밝게·검정), 커서 모양, 커서 깜빡임 |
| 동작 | 선택하면 복사, 여러 줄 붙여넣기 확인, 실행 중이면 닫기 확인, 벨 |
| 셸 | 셸과 셸 인자, 새 탭 폴더, 스크롤백 |

## Ghostty 설정 따르기

Mac에서 Ghostty를 이미 꾸며 두었다면 cozzle 터미널도 그 글꼴과 색을 그대로 쓸 수 있어요. 설정 → 터미널 → **Ghostty 설정 따르기**를 켜요. Ghostty 설정 파일이 있으면 처음부터 켜져 있어요. 이 설정은 내 설정에만 둘 수 있어요.[^ghostty]

cozzle은 Ghostty와 같은 순서로 `config.ghostty`·`config`를 읽어요. `config-file`로 붙인 파일도 읽어요.

1. `$XDG_CONFIG_HOME/ghostty/`(기본 `~/.config/ghostty/`)
2. `~/Library/Application Support/com.mitchellh.ghostty/`

읽기만 해요. 파일 안의 어떤 것도 실행하지 않아요. `command`·`keybind`처럼 쓰지 않는 키는 버려요. 홈 폴더와 Ghostty 앱 밖의 파일은 읽지 않아요.

| Ghostty 키 | cozzle 줄 |
|---|---|
| `font-family`(설치된 첫 글꼴, 나머지는 대체 글꼴), `font-size` | 글꼴, 글자 크기 |
| `adjust-cell-height` | 줄 간격 |
| `theme`(`light:A,dark:B` 포함), `background`, `foreground`, `palette`, `cursor-color`, `selection-background`, `selection-foreground` | 색 테마 |
| `cursor-style`, `cursor-style-blink` | 커서 모양, 커서 깜빡임 |
| `copy-on-select` | 선택하면 복사 |
| `window-padding-x`(없으면 `-y`), `window-padding-balance` | 줄 없음. 터미널 여백으로 씀 |

- cozzle에서 정한 값(내 설정이든 프로젝트 값이든)이 Ghostty 값보다 앞서요. Ghostty 값으로 채운 줄에는 터미널 아이콘과 **Ghostty**가 붙어요.
- 테마는 `~/.config/ghostty/themes/`와 설치된 Ghostty 앱에서 찾아요. `light:`·`dark:`는 macOS 화면 모드를 따라요.
- 스위치 밑 줄에 읽은 파일이 보여요. 파일이 바뀌면 다시 읽어요. **다시 읽기**를 눌러도 돼요.
- Ghostty 글꼴이 설치되어 있지 않으면 설치된 다음 Ghostty 글꼴이나 기본 글꼴을 써요. 없는 글꼴의 이름도 보여요.
- `font-thicken`과 `background-opacity`는 쓰지 않아요.

## 그림

프로그램은 Kitty 그래픽 프로토콜로 터미널에 그림을 보일 수 있어요. 그림은 글과 함께 스크롤돼요. 칸을 나눠도 남아요.

- 프로그램이 출력에 직접 담아 보낸 픽셀만 그려요. 내 컴퓨터의 파일이나 공유 메모리를 가리키는 명령은 거절해요. 그래서 원격 호스트나 컨테이너의 출력이 내 파일을 읽거나 지울 수 없어요.
- 터미널마다 그림 데이터를 128MB까지 보관해요. 픽셀 하나를 4바이트로 세요. 이보다 큰 그림은 나오지 않아요. 자리만 비어 있어요.
- 앱을 다시 켜면, 터미널 호스트가 보관한 마지막 출력 2MB 안에 있는 셸의 그림이 돌아와요. Claude Code처럼 글자로 자리를 잡아 그리는 그림도 돌아와요. 터미널 호스트는 이런 그림을 터미널마다 8MB까지 보관해요. 넘으면 오래된 것부터 버려요. 화면 전체를 쓰는 프로그램의 다른 그림은 다시 그려야 해요.

## 다시 켜도 살아 있는 터미널

cozzle은 터미널의 셸을 터미널 호스트(`cozzle-cli pty-host`)에서 돌려요. 터미널 호스트는 뒤에서 도는 작은 프로세스예요. 업데이트나 충돌로 cozzle을 다시 켜도 셸과 그 안의 프로그램은 계속 돌아요. cozzle은 탭마다 제 터미널에 다시 붙어요. 화면은 호스트가 쌓아 둔 출력으로 되살아나요. 전체 화면 프로그램은 다시 그려요.[^host]

- 호스트는 터미널마다 마지막 출력 2MB를 메모리에만 둬요. 터미널 출력을 디스크에 쓰지 않아요.
- macOS에서 창 닫기 버튼을 누르면 cozzle이 꺼지지 않아요. `⌘H`처럼 숨어요. 터미널, 에이전트, 웹 페이지, 저장하지 않은 글이 그대로 있어요. 알림도 계속 와요. Dock 아이콘이나 알림을 누르거나 `⌘-Tab`으로 옮기면 창이 돌아와요.
- 도는 것이 있을 때 cozzle을 끄면(macOS는 `⌘Q`나 메뉴, Windows·Linux는 창 닫기 버튼으로도) 그 탭 이름을 보여 준 뒤 **모두 끝내고 종료**, **백그라운드에서 계속**, **취소**를 물어요.
  - 묻는 때: 에이전트가 일하거나 답을 기다릴 때, 에이전트 없는 탭에서 프로그램(개발 서버·빌드)이 돌 때예요. Git이 병합하거나 닫는 중인 [worktree](Workspaces-and-Tabs-ko.md#에이전트마다-worktree)도 함께 보여요. 이때 꺼도 잃는 것은 없어요. 다만 남은 단계는 하지 않아요.
  - 묻지 않는 때: 잃을 것이 없으면 바로 꺼요. 프롬프트에 앉은 에이전트와 쉬는 셸은 세지 않아요. Dock에서 끄기·로그아웃도 묻지 않아요. 저장하지 않은 글은 다음에 켤 때 [돌아와요](Getting-Started-ko.md#세션-복원). **실행 중이면 닫기 확인**을 꺼도 묻지 않아요.
- **모두 끝내고 종료**는 터미널을 모두 닫아요. 호스트도 끝나요.
  - 다른 cozzle이 아직 켜져 있으면, 끄는 cozzle의 터미널만 닫아요. 둘이 같은 세션을 복원했으면 터미널은 나중에 연 쪽의 것이에요. 다른 쪽에는 그렇다는 줄이 보여요.
  - 0.30.0 이하가 띄운 호스트는 예외예요. 다른 cozzle이 켜져 있으면 터미널을 닫지 않아요. 호스트에 남겨 둬요.
- **백그라운드에서 계속**은 업데이트 때처럼 셸을 호스트에 살려 둬요. 다음에 켠 cozzle이 다시 붙어요.
- 끄는 동안 셸이 끝난 탭도 저장 세션에 남아요. 묻는 창이 2초 안에 뜨지 못하면(창이 멈춤) 저장하지 않은 글이 없을 때 그냥 꺼요.
- 마지막 터미널이 닫혀도 호스트는 끝나요.
- 호스트는 나만 열 수 있는 폴더(`$XDG_RUNTIME_DIR/cozzle` 또는 `~/Library/Caches/cozzle/pty`, 권한 0700)의 소켓에서만 들어요. 그 폴더의 토큰(권한 0600)을 내는 연결만 받아요. 네트워크는 쓰지 않아요.
  - macOS와 Linux에서는 양쪽 모두 소켓 건너편이 같은 사용자인지도 확인해요.
  - 폴더가 나만의 폴더가 아니거나 소켓에 쓰기에 경로가 너무 길면 터미널을 앱 안에서 돌려요.
  - 정리 앱이 이 폴더를 지우면 호스트가 다시 만들어요. 그래서 다시 켠 cozzle도 터미널을 그대로 찾아요.
- Windows(10 버전 1803 이상)에서는 `%LOCALAPPDATA%\cozzle\pty`의 AF_UNIX 소켓을 써요.
  - 이 폴더는 Windows가 나와 관리자만 열게 해요. 폴더가 링크면 쓰지 않아요.
  - 토큰 확인은 같아요. 다만 소켓 건너편 사용자는 확인하지 않아요.
  - 호스트가 셸마다 콘솔(ConPTY)을 쥐어요. 터미널을 닫으면 그 콘솔을 닫아요. 그 안에서 돌던 프로그램도 끝나요.
  - 탭 이름은 셸이 마지막으로 띄운 프로그램에서 와요. 인자는 보지 못해요.
- cozzle이 꺼진 동안 끝난 터미널은 그 탭에 새 셸을 띄워요. 옛 화면의 마지막 줄과 [시작하기 → cozzle 업데이트](Getting-Started-ko.md#cozzle-업데이트)의 복원도 이어 해요.
- 터미널을 앱 안에서 돌리려면 `~/.config/cozzle/settings.json`에 `"persistentTerminals": false`를 넣어요.

## cozzle이 터미널에 넣는 것

cozzle 터미널 안에서만 아래가 준비돼요.

- `cozzle` 명령과 환경 변수 `COZZLE_ADDR`, `COZZLE_TOKEN`, `COZZLE_PID`(앱 프로세스), `COZZLE_TAB`, `COZZLE_CLI`, `COZZLE_WORKSPACE`(워크스페이스 루트). 이어지는 터미널에는 `COZZLE_TERM`(터미널 호스트 안의 번호)도 들어가요. [cozzle 명령](Cozzle-CLI-ko.md)
- 셸이 zsh·bash·sh면 `claude`, `codex` 셸 함수. 에이전트를 켤 때 안내와 권한 옵션을 붙여요. [AI 에이전트](AI-Agents-ko.md)

- 셸 시작 파일(rc)을 읽은 뒤 cozzle 명령 폴더(`COZZLE_BIN`)를 다시 `PATH` 맨 앞에 둬요. 시작 파일이 다른 폴더를 앞에 붙여도 그래요. 시작 파일은 고치지 않아요.
- 서버가 아는 터미널 종류인 `TERM=xterm-256color`. 그래서 `ssh`로 들어간 셸도 터미널 크기가 바뀔 때 프롬프트를 깨끗하게 다시 그려요. 이미 열려 있던 터미널은 다시 열 때까지 옛 `TERM`을 써요.
  - 물결 밑줄과 색 밑줄은 보이지 않아요. 진짜 tmux 안의 Codex는 그림을 보이지 않아요. vim의 `Option` 매핑은 [vim의 Option 매핑이 동작하지 않을 때](#vim의-option-매핑이-동작하지-않을-때)를 보세요.
  - 셸 시작 파일에서 직접 정한 `TERM`은 그대로 둬요. `export TERM=xterm-ghostty`를 넣으면 위 기능이 돌아와요. 대신 이 종류를 모르는 서버에서는 `ssh` 프롬프트가 다시 겹쳐 보여요.
- 진짜 tmux 밖이면 Claude Code가 그림을 보이게 하는 `CLAUDE_CODE_FORCE_TERMINAL_IMAGES`와 `CLAUDE_CODE_IMAGE_THUMBNAILS`. [AI 에이전트](AI-Agents-ko.md#claude-code의-그림)를 보세요.
- 이어지는 터미널이 진짜 tmux 밖이면 `TMUX`, `TMUX_PANE`, `CLAUDE_CODE_TMUX_TRUECOLOR`와, 에이전트 팀 팀원을 탭으로 여는 `tmux` 명령. [AI 에이전트](AI-Agents-ko.md#cozzle-탭의-팀원)를 보세요. 시작 파일 뒤에 넣어요. 그래서 `TMUX`가 비었을 때 tmux를 켜는 시작 파일도 그대로 돌아가요.

셸이 시작할 때 cozzle이 이 줄과 함수 정의를 입력한 뒤 `clear`로 화면을 지워요. 정의 줄은 앞에 공백을 붙여요. 그래서 셸 기록에 남지 않아요.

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
