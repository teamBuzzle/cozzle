---
type: Guide
title: "오른쪽 패널"
description: "오른쪽 패널의 파일, 소스 제어, 검색, 에이전트, 알림 구역을 설명합니다."
tags: [files, git, search, agent, notifications]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: workspace
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/workspace.rs
    title: "src/workspace.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: sessions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/sessions.rs
    title: "src/sessions.rs"
  - id: ai-edits
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ai_edits.rs
    title: "src/ai_edits.rs"
  - id: notify
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/notify.rs
    title: "src/notify.rs"
  - id: file-ops
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/file_ops.rs
    title: "src/file_ops.rs"
---

[English](Side-Panels.md) | 한국어

# 오른쪽 패널

오른쪽 패널은 지금 워크스페이스를 기준으로 동작합니다. 위쪽 줄의 아이콘 탭으로 구역을 고르고, 아이콘에 마우스를 올리면 이름이 툴팁으로 뜹니다.[^app] `⌥⌘B`로 패널을 접고 폅니다.

| 구역 | 단축키 | 내용 |
|---|---|---|
| 파일 | `⇧⌘E` | 폴더 트리와 Git 상태 |
| 소스 제어 | `⇧⌘G` | 커밋·올리기, 바뀐 파일 |
| 검색 | `⇧⌘F` | 워크스페이스 안 글자 찾기 |
| 에이전트 | `⇧⌘S` | Claude Code·Codex 구성과 세션 기록 |
| 알림(종 버튼) | `⇧⌘N` | 알림 모음 |
| 설정(톱니 버튼) | `⌘,` | [설정](Settings-ko.md) |

## 파일

- 폴더를 누르면 펼치고 접습니다. 파일을 누르면 [편집 탭](File-Editor-ko.md)으로 엽니다.
- 점으로 시작하는 숨김 파일과 Git이 무시하는 파일·폴더(`.gitignore` 등)는 흐리게 보입니다. 무시된 폴더 안의 항목도 흐립니다.[^workspace]
- 바뀐 파일은 코드 편집기에서 흔히 쓰는 대로 이름에 색을 칠하고 오른쪽 끝에 상태 글자를 붙입니다. 글자에 마우스를 올리면 뜻이 보입니다.
- 바뀐 파일을 품은 폴더에는 가장 눈여겨볼 변경의 글자가 그 색으로 붙습니다. 충돌(C)이 먼저, 그다음 수정(M)·삭제(D), 그다음 새 파일(U·A)입니다. 글자에 마우스를 올리면 "안에 바뀐 파일이 있음"이 보입니다.

| 글자 | 색 | 뜻 |
|---|---|---|
| `M` | 노랑 | 수정함 |
| `A` | 초록 | 커밋할 목록에 더함 |
| `U` | 초록 | 추적하지 않는 새 파일 |
| `R` | 초록 | 이름 바꿈 |
| `D` | 빨강 | 삭제함 |
| `C` | 빨강 | 병합 충돌 |
| `I` | 흐리게 | Git이 무시함. 무시가 시작된 줄에만 `I`가 붙고 그 안의 항목은 흐리게만 보입니다. |

- Git 상태는 폴더를 펼칠 때와, 파일 목록이 보이는 동안 3초마다 다시 읽습니다. Git 저장소가 아니면 색이 없습니다.
- 한 번에 펼쳐 보이는 줄은 2,000줄까지입니다. 큰 `node_modules`를 펼쳐도 화면이 멈추지 않게 하려는 제한입니다.
### 우클릭 메뉴

파일이나 폴더를 우클릭하면 터미널 없이 바로 다룰 수 있습니다.[^app] 파일에서 고른 **새 파일…**, **새 폴더…**, **여기서 터미널 열기**, **붙여넣기**는 그 파일이 든 폴더에 적용됩니다.

| 항목 | 하는 일 |
|---|---|
| **새 파일…**, **새 폴더…** | 나무에 이름 칸이 생깁니다. `Enter`로 만들고 `Escape`로 그만둡니다. 새 파일은 편집 탭으로 열립니다. |
| **열기** | 파일만. 계속 남는 편집 탭으로 엽니다. |
| **옆 칸에 열기** | 파일만, 워크스페이스를 [나눠 보는](Workspaces-and-Tabs-ko.md#화면-나누기) 동안에만 보입니다. 다른 칸에 엽니다. |
| **기본 앱으로 열기** | 파일만. |
| **여기서 터미널 열기** | 그 폴더에서 터미널 탭을 엽니다. |
| **잘라내기**, **복사**, **붙여넣기** | 다른 폴더로 옮기거나 복사합니다. **붙여넣기**는 잘라내거나 복사한 뒤에만 보이고, 잘라낸 항목은 한 번만 붙습니다. |
| **복제** | 같은 자리에 하나 더 복사합니다. |
| **경로 복사**, **상대 경로 복사**, **Finder에서 보기** | Linux와 Windows에서는 마지막 항목이 시스템 파일 관리자를 엽니다. |
| **이름 바꾸기…** | 이름이 입력 칸으로 바뀝니다. `Enter`로 바꾸고 `Escape`로 그만둡니다. |
| **삭제** | 한 번 묻고 휴지통으로 옮깁니다. Linux에서는 `gio trash`를 씁니다. |

- 붙여 넣거나 복제할 때 이름이 겹치면 확장자 앞에 ` copy`, ` copy 2`…가 붙습니다. 예: `main copy.rs`.[^file-ops]
- 이름은 비울 수 없고 `.`·`..`일 수 없으며 `/`·`\`를 쓸 수 없습니다.
- 워크스페이스 폴더 안의 항목만 바꿉니다. 밖을 가리키는 바로가기 폴더 안도 막습니다.
- 이름을 바꾸거나 옮기면 그 파일의 편집 탭이 새 경로를 따라갑니다. 지우면 편집 탭이 닫힙니다. 저장하지 않은 탭은 남고, 저장하면 파일이 다시 생깁니다.
- 실패하면 [알림](#알림)에 남습니다.

### AI 편집 중

나무 아래 **AI 편집 중** 묶음은 이 워크스페이스의 터미널 탭에서 도는 Claude Code나 Codex가 지난 5초 안에 고친 파일을 보여 줍니다.[^ai-edits]

- 가장 최근에 고친 파일이 맨 위에 옵니다. 마지막으로 고친 뒤 5초가 지나면 줄이 사라집니다. 같은 파일을 다시 고치면 맨 위로 올라가고 5초를 새로 셉니다.
- 줄마다 파일 이름, 워크스페이스 안의 폴더, 고친 에이전트(**Claude** 또는 **Codex**)를 그 에이전트 색으로 보입니다.
- 줄을 누르면 미리보기 탭으로 엽니다. 지워진 파일은 취소선으로 보입니다.
- 머리 줄을 누르면 접힙니다. 목록이 비면 묶음이 보이지 않습니다.
- 목록 위 선을 끌면 높이가 바뀝니다. 선을 두 번 누르면 줄 수에 맞춘 높이로 돌아갑니다. 높이는 다시 켜도 남습니다.
- 워크스페이스 폴더 안의 파일만 보입니다.

에이전트의 세션 기록을 읽으므로 사용자가 직접 고친 파일은 대개 나오지 않습니다.
- Claude Code: `Edit`, `MultiEdit`, `Write`, `NotebookEdit` 도구. 서브에이전트가 쓴 것도 포함합니다.
- Codex: `apply_patch`로 바꾼 파일. 한 폴더에서 Codex 세션을 여럿 띄워도 탭마다 제 프로세스가 연 세션 기록을 따라갑니다.
- 셸 명령(Claude Code `Bash`, Codex `exec_command`): 명령이 도는 동안 워크스페이스에서 수정 시각이 바뀐 파일. 그사이 직접 저장한 파일도 나올 수 있습니다. `.git`, `node_modules`, `target`, `.next`, `dist`, `build`는 건너뜁니다.

## 소스 제어

1. 커밋 메시지 칸에 메시지를 적습니다.
2. **커밋**(`⌘↩`)을 누르거나 칸에서 Enter를 누릅니다. cozzle은 **모든 변경을 올린 뒤**(`git add --all`) 커밋합니다. 커밋 훅은 그대로 돕니다.
3. **올리기**(`⌥⌘P`)를 누르면 `git push`를 실행합니다.

결과는 버튼 아래 한 줄과 [알림](#알림)에 남습니다. **변경 사항** 목록은 `git status` 결과입니다. 파일마다 추가·삭제·이름 변경·새 파일·수정 중 하나가 붙고, 우클릭하면 기본 앱으로 열기와 경로 복사가 나옵니다.

파일을 골라 커밋하는 기능은 없습니다. 일부만 커밋하려면 터미널에서 `git add`로 고른 뒤 `git commit`을 쓰세요.

## 검색

검색 칸에 적고 Enter를 누릅니다. cozzle은 `git grep`으로 찾습니다.

- 대소문자를 가리지 않고, 적은 글자 그대로 찾습니다(정규식 아님).
- Git이 추적하는 파일과 무시되지 않은 새 파일을 봅니다. 바이너리 파일은 건너뜁니다.
- 결과는 500줄까지 보입니다.
- 결과 줄 우클릭: **기본 앱으로 열기**, **파일:줄 복사**, **줄 내용 복사**, **경로 복사**.

에이전트는 같은 검색을 `cozzle search <검색어>`로 씁니다.

## 에이전트

에이전트 구역에는 **구성**과 **세션** 하위 탭이 있습니다.

### 구성

이 워크스페이스에서 Claude Code나 Codex가 무엇을 읽는지 보입니다.[^agent-config]

1. 위에서 **Claude Code**나 **Codex**를 고릅니다.
2. 묶음을 눌러 펼칩니다. 처음엔 모두 접혀 있고, 빈 묶음은 보이지 않습니다.
3. 항목을 누르면 편집 탭으로 엽니다. 마크다운은 보기 모드로 열리고 머리말은 표로 보입니다.

| 묶음 | 담는 것 |
|---|---|
| 규칙 | `CLAUDE.md`·`AGENTS.md`와 `rules/` 안 파일 |
| 스킬 | 스킬 |
| 서브에이전트 | Claude Code 서브에이전트 |
| 명령 | 슬래시 명령, Codex 프롬프트, 워크플로 |
| MCP | MCP 서버 |
| 훅 | 훅 사건마다 한 줄, matcher를 설명으로 |

- 줄마다 이름, 범위 태그(**프로젝트**, **사용자**, **플러그인**, **상위 폴더**), 설명이 있으면 한 줄이 붙습니다.
- 켜 둔 Claude Code 플러그인이 가져온 항목은 `<플러그인>:<이름>`으로 보입니다.
- 스킬·서브에이전트·명령·MCP 서버가 두 범위에 같은 이름으로 있으면 실제로 쓰이는 하나만 보이고 **덮어씀** 태그가 붙습니다. 태그를 누르면 가려진 것을 펼칩니다. Claude Code 스킬은 사용자 것이, 나머지는 프로젝트 것이 이깁니다.
- 우클릭하면 열기, 경로 복사, Finder에서 보기가 나옵니다.
- 설정의 `env` 값, 훅 명령, MCP 서버의 `env`·`headers` 같은 비밀값은 보이지 않습니다.
- 구역을 열 때와 보고 있는 동안 3초마다 다시 읽습니다.

에이전트는 설정 요약과 플러그인까지 담긴 전체 목록을 `cozzle agent config`로 읽습니다. 이 탭이 바뀌어도 그 출력은 그대로입니다.

### 세션

열린 워크스페이스 폴더에서 돌았던 Claude Code·Codex 세션을 최근 순으로 50개까지 보입니다.[^sessions] 줄마다 제목, 도구, 워크스페이스, 브랜치, 메시지 수가 나옵니다.

지난 세션을 이어 하려면 줄을 우클릭하고 **이 세션 이어서 열기**를 누릅니다. 그 세션 폴더에서 새 터미널 탭이 열리고 `claude --resume <번호>` 또는 `codex resume <번호>`가 실행됩니다. 같은 메뉴에 **제목 복사**, **세션 번호 복사**도 있습니다.

cozzle이 읽는 곳:
- Claude Code: `~/.claude/projects/<폴더 경로>/<세션>.jsonl`
- Codex: `~/.codex/sessions/` 아래 `rollout-*.jsonl`

## 알림

cozzle 안 알림을 모으고, 운영체제 알림으로도 띄웁니다.[^notify]

알림이 생기는 때:
- 터미널 프로그램이 알림을 보낼 때(터미널 알림 이스케이프 시퀀스)
- 터미널이 비정상 종료될 때
- 커밋·올리기 결과, 파일 열기·저장 실패
- 에이전트가 `cozzle notify "제목" "내용"`을 부를 때

운영체제 알림:
- 모든 알림이 운영체제 알림으로도 뜹니다. 그 탭을 보고 있어도 뜹니다.
- [설정](Settings-ko.md) → 에이전트 → **시스템 알림**으로 끕니다. 기본값은 켜짐입니다. 같은 자리의 **알림 테스트** 버튼으로 운영체제 알림이 뜨는지 확인합니다.
- macOS 앱 꾸러미로 돌면 알림 센터를 쓰고, 알림을 누르면 그 탭으로 갑니다. 처음 켤 때 알림 권한을 묻습니다.
- 꾸러미가 아닌 실행 파일이거나 알림 센터가 거절하면(서명 없는 빌드 등) macOS는 `osascript`로 띄웁니다. Linux는 `notify-send`, Windows는 PowerShell 토스트를 씁니다.

알림 구역을 보고 있지 않을 때 온 알림은 종 버튼에 읽지 않은 수로 표시됩니다. 최근 100건만 남습니다. **모두 지우기**(`⌥⌘K`)로 비우고, 알림 우클릭으로 **내용 복사**, **이 알림 지우기**를 씁니다.

[^app]: [src/app.rs](../../src/app.rs)
[^workspace]: [src/workspace.rs](../../src/workspace.rs)
[^ai-edits]: [src/ai_edits.rs](../../src/ai_edits.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^sessions]: [src/sessions.rs](../../src/sessions.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^file-ops]: [src/file_ops.rs](../../src/file_ops.rs)
