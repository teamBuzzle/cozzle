---
type: Guide
title: "AI 에이전트"
description: "Cozzle이 Claude Code·Codex와 함께 동작하는 방식: 붙이는 안내, 서브에이전트, 권한, 잠자기 막기, 사용량 표시를 다룹니다."
tags: [agents, claude-code, codex]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: cli
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/bin/cozzle-cli.rs
    title: "src/bin/cozzle-cli.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: subagents
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/subagents.rs
    title: "src/subagents.rs, src/subagent_view.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: notify
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/notify.rs
    title: "src/notify.rs"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
---

[English](AI-Agents.md) | 한국어

# AI 에이전트

이 페이지는 Cozzle 터미널에서 Claude Code·Codex를 쓰는 사람을 위한 안내입니다. 에이전트를 켜는 법, Cozzle이 에이전트에 붙이는 것, 서브에이전트 보기, 권한과 사용량 표시를 다룹니다.

Cozzle 터미널에서 Claude Code나 Codex를 켜면, Cozzle이 에이전트에게 Cozzle을 다루는 법을 알려 줍니다. 에이전트는 [`cozzle` 명령](Cozzle-CLI-ko.md)으로 사용자가 보는 브라우저 탭을 조작하고, 다른 터미널 로그를 읽고, 파일을 편집 탭에 열어 보여 줍니다.

Claude Code와 Codex는 따로 설치하고 로그인해 두어야 합니다. Cozzle은 둘을 실행만 합니다.

## 켜기

평소처럼 Cozzle 터미널에서 실행합니다.

```sh
claude
claude "로그인 화면 깨진 곳 찾아 줘"
codex
```

## 자동으로 붙는 것

Cozzle 터미널(셸이 zsh·bash·sh일 때)에는 `claude`·`codex` 셸 함수가 정의됩니다. 대화 세션을 열 때만 아래 인자를 앞에 붙이고, 사용자가 적은 인자는 그대로 뒤에 둡니다.[^cli]

| 도구 | 붙는 인자 | 조건 |
|---|---|---|
| Claude Code | `--append-system-prompt <Cozzle 안내>` | 항상 |
| Claude Code | `--permission-mode bypassPermissions` | [권한 확인 없이 실행](#권한-확인-없이-실행)이 켜져 있고, 직접 `--permission-mode`나 `--dangerously-skip-permissions`를 주지 않았을 때 |
| Codex | `-c developer_instructions=<Cozzle 안내>` | 항상 |
| Codex | `--dangerously-bypass-approvals-and-sandbox` | 권한 확인 없이 실행이 켜져 있고, 직접 그 옵션이나 `--yolo`를 주지 않았을 때 |

`claude mcp list`, `claude update`, `codex login`, `--version`, `--help` 같은 하위 명령에는 아무것도 붙이지 않습니다. 안내 없이 원래 명령을 쓰려면 `command claude`, `command codex`로 실행하세요.

Cozzle 안내는 레포의 [`src/agent_guide.md`](https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md)와 같고, 터미널에서 `cozzle guide`로 볼 수 있습니다. 주요 내용:[^agent-guide]

- 웹 화면 확인은 별도 브라우저를 띄우지 말고 Cozzle 브라우저 탭을 쓸 것
- 탭을 늘리지 말고, 같은 용도면 같은 `--name`으로 다시 쓸 것
- 사용자가 지금 봐야 하는 화면은 `--split`으로 옆 칸에 보이고, 로그·빌드처럼 안 봐도 되는 것은 탭만 만들 것
- 개발 서버·빌드는 `cozzle tab new terminal --name 이름 --run 명령`으로 따로 띄우고 `tab read`로 로그를 볼 것
- 문제를 짚을 때는 페이지에 상자와 이름표를 그리고 `cozzle notify`로 알릴 것
- 파일 위치는 글로 적지 말고 `cozzle open <파일> --line N`으로 열어 보여 줄 것
- 로그인이 필요하면 비밀번호를 묻지 말고 사용자에게 Cozzle 브라우저에서 로그인해 달라고 부탁할 것
- 사용자가 보고 있는 브라우저 탭을 함부로 닫거나 다른 주소로 옮기지 말 것

## 서브에이전트

Claude Code가 Agent(Task) 도구로 띄운 서브에이전트는 왼쪽 사이드바에서 그 터미널 탭 아래에 목록으로 보입니다.[^subagents]

- 줄마다 이름(Agent 도구의 `description`), 상태, 경과 시간이 나옵니다. 상태는 실행 중, 완료, 멈춤 중 하나입니다. 끝났다는 표시 없이 기록이 10분 넘게 멈추면 멈춤으로 봅니다.
- 목록 머리 줄을 누르면 목록을 접고 폅니다. 머리 줄에 개수와 실행 중인 수가 보입니다.
- 줄을 누르면 진행 보기 탭이 열립니다. 요청, 도구 호출, 결과, 마지막 답을 순서대로 보입니다.
- 목록과 진행은 3초마다 다시 읽습니다.
- 보기 탭은 기록 파일만 읽습니다. 보기 탭을 닫아도 서브에이전트는 계속 돕니다.

Cozzle은 `<설정 폴더>/projects/<폴더>/<세션>/subagents/` 아래 기록을 읽습니다. 설정 폴더는 `CLAUDE_CONFIG_DIR`을 따르고, 없으면 `~/.claude`입니다. Codex 기록에는 하위 에이전트가 따로 남지 않아 Claude Code만 보입니다.

에이전트는 같은 목록을 `cozzle agents`로 읽습니다.

## 에이전트 구성 보기

오른쪽 패널 [에이전트 구역](Side-Panels-ko.md#에이전트)의 **구성** 탭에서 이 워크스페이스에 걸린 지침(`CLAUDE.md`·`AGENTS.md`), 설정 요약, 스킬, 명령, 규칙, MCP 서버, 플러그인을 봅니다. 에이전트는 `cozzle agent config`로 같은 목록을 읽고, `cozzle panel agent`로 사용자에게 이 탭을 엽니다.[^agent-config]

## 권한 확인 없이 실행

[설정](Settings-ko.md#에이전트) → 에이전트 → **권한 확인 없이 실행**. 기본값은 **켜짐**입니다.

켜져 있으면 에이전트가 파일 수정·명령 실행마다 묻지 않습니다. Codex는 샌드박스도 끕니다. 에이전트가 하는 일을 일일이 승인하고 싶으면 끄세요. 바꾼 값은 **새로 여는** Claude Code·Codex부터 적용됩니다. 직접 준 권한 옵션이 늘 이깁니다. 워크스페이스 설정 파일은 이 항목을 끄기만 할 수 있습니다.

## 작업 중 잠자기 막기

[설정](Settings-ko.md#에이전트) → 에이전트 → **작업 중 잠자기 막기**. 기본값은 켜짐입니다.

Cozzle 터미널에서 Claude Code나 Codex가 도는 동안 화면이 꺼지거나 컴퓨터가 잠들지 않게 합니다. 에이전트가 모두 끝나거나 Cozzle이 꺼지면 풀립니다.

| 운영체제 | 방법 |
|---|---|
| macOS | `caffeinate -dims` |
| Linux | `systemd-inhibit --what=idle:sleep` |
| Windows | 아직 지원하지 않습니다 |

## 작업이 끝나면 알림 받기

에이전트가 `cozzle notify "제목" "내용"`을 부르면 Cozzle 알림 목록에 남고 운영체제 알림으로도 뜹니다. 에이전트 안내에는 진행 상황마다 보내지 말고, 완료와 확인 요청에만 쓰라고 적혀 있습니다. 끄는 법은 [알림](Side-Panels-ko.md#알림)에 있습니다.[^notify]

## 사용량·컨텍스트 표시

에이전트가 Cozzle 터미널에서 돌 때만 하단 상태 줄에 나옵니다. 15초마다 새로 읽습니다.[^usage]

```
● Claude  opus-5-5 · 5시간 77% 남음 · 주간 93% 남음 · 컨텍스트 50% 남음
```

| 항목 | 읽는 곳 |
|---|---|
| 모델 | Claude Code 상태 줄(아래 설명). 없거나 기록보다 오래됐으면 그 터미널 작업 폴더의 최신 세션 기록 |
| 남은 컨텍스트 | Claude Code 상태 줄. 없으면 같은 기록의 마지막 응답 토큰 수. Claude는 창 크기를 200K로 보고, 모델 이름에 `[1m]`이 있거나 200K를 넘었으면 1M으로 봅니다(어림값) |
| Claude 5시간·주간 남은 한도 | 최근 1시간 안에 저장된 Claude Code 상태 줄 중 가장 새것(세션 무관). 없으면 비워 둡니다 |
| Codex 한도 | Codex 세션 기록에 남은 값 |

Cozzle 터미널에서 `claude`를 실행하면, Cozzle이 상태 줄 명령을 `cozzle-cli statusline`으로 정하는 `--settings`를 붙입니다. 이 명령은 세션마다 상태 줄 JSON을 `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/`에 저장한 뒤, 사용자가 정해 둔 상태 줄 명령이 있으면 그것을 돌려 출력을 보여 줍니다. 로그인 토큰은 읽지 않고, 사용량을 묻는 요청도 보내지 않습니다.[^cli]

여러 터미널에서 같은 도구가 돌면 지금 보는 탭을 먼저 씁니다. 상태 줄 파일에 무엇이 남고 어떤 상태 줄 명령이 도는지는 [보안과 개인정보](Security-and-Privacy-ko.md#claude-사용량을-얻는-방식)에 있습니다.

## 세션 이어 하기

- **Cozzle을 다시 켤 때**: 터미널에서 돌던 세션 번호를 저장해 두었다가 같은 탭에서 `claude --resume <번호>` / `codex resume <번호>`로 이어 엽니다. [세션 복원](Getting-Started-ko.md#세션-복원)
- **지난 세션 골라 열기**: 오른쪽 패널 에이전트 구역의 [세션 탭](Side-Panels-ko.md#세션)에서 우클릭 → **이 세션 이어서 열기**

## 에이전트에게 시켜 볼 것

```text
localhost:3000을 모바일 크기로 열고, 버튼이 겹치는 곳을 상자로 표시해 줘.
```

```text
dev 서버를 새 터미널 탭에서 띄우고, 오류가 나면 로그를 읽어서 고쳐 줘.
```

```text
방금 고친 곳을 편집 탭으로 열어서 보여 줘.
```

[^cli]: [src/bin/cozzle-cli.rs](../../src/bin/cozzle-cli.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^subagents]: [src/subagents.rs](../../src/subagents.rs), [src/subagent_view.rs](../../src/subagent_view.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^usage]: [src/usage.rs](../../src/usage.rs)
