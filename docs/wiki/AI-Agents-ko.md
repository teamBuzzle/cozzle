---
type: Guide
title: "AI 에이전트"
description: "cozzle이 Claude Code·Codex와 함께 동작하는 방식: 붙이는 안내, 서브에이전트, 권한, 잠자기 막기, 사용량 표시를 다룹니다."
tags: [agents, claude-code, codex]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T12:00:00Z" }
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
  - id: agent-state
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_state.rs
    title: "src/agent_state.rs, src/workspace.rs, src/app.rs"
  - id: agent-cli
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_cli.rs
    title: "src/agent_cli.rs"
  - id: relay
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/relay.rs
    title: "src/relay.rs, src/relay_view.rs"
---

[English](AI-Agents.md) | 한국어

# AI 에이전트

이 페이지는 cozzle 터미널에서 Claude Code·Codex를 쓰는 사람을 위한 안내입니다. 에이전트를 켜는 법, cozzle이 에이전트에 붙이는 것, 서브에이전트 보기, 권한과 사용량 표시를 다룹니다.

cozzle 터미널에서 Claude Code나 Codex를 켜면, cozzle이 에이전트에게 cozzle을 다루는 법을 알려 줍니다. 에이전트는 [`cozzle` 명령](Cozzle-CLI-ko.md)으로 사용자가 보는 브라우저 탭을 조작하고, 다른 터미널 로그를 읽고, 파일을 편집 탭에 열어 보여 줍니다.

Claude Code와 Codex는 따로 설치하고 로그인해 두어야 합니다. cozzle은 둘을 실행만 합니다.

## 켜기

평소처럼 cozzle 터미널에서 실행합니다.

```sh
claude
claude "로그인 화면 깨진 곳 찾아 줘"
codex
```

## 자동으로 붙는 것

cozzle 터미널(셸이 zsh·bash·sh일 때)에는 `claude`·`codex` 셸 함수가 정의됩니다. 대화 세션을 열 때만 아래 인자를 앞에 붙이고, 사용자가 적은 인자는 그대로 뒤에 둡니다.[^cli]

| 도구 | 붙는 인자 | 조건 |
|---|---|---|
| Claude Code | `--append-system-prompt-file <짧은 cozzle 안내>`와 `--plugin-dir <cozzle 플러그인>` | 항상. 플러그인 폴더를 못 쓰면 대신 긴 안내 전체 |
| Claude Code | `--permission-mode bypassPermissions` | [권한 확인 없이 실행](#권한-확인-없이-실행)이 켜져 있고, 터미널에서 직접 입력했고(입력·출력이 모두 터미널), 권한 방식을 직접 정하지 않았을 때(`--permission-mode`, `--allow-dangerously-skip-permissions`, `--dangerously-skip-permissions`, `--cloud`, `--teleport`) |
| Codex | `-c developer_instructions=<짧은 cozzle 안내>` | 항상 |
| Codex | `--dangerously-bypass-approvals-and-sandbox` | 권한 확인 없이 실행이 켜져 있고, 터미널에서 직접 입력했고, 그 옵션이나 `--yolo`, `--full-auto`, `-s`/`--sandbox`, `-a`/`--ask-for-approval`을 직접 주지 않았을 때 |

`claude mcp list`, `claude update`, `codex login`, `--version`, `--help` 같은 하위 명령에는 아무것도 붙이지 않습니다. 안내 없이 원래 명령을 쓰려면 `command claude`, `command codex`로 실행하세요.

짧은 안내(세 문장)는 `cozzle` 명령으로 앱을 움직이고, 웹은 `cozzle browser`로 보며, 먼저 cozzle 스킬이나 `cozzle guide`를 읽으라는 내용입니다. 사용자가 준 `--append-system-prompt`·`--plugin-dir`도 그대로 함께 붙습니다.

긴 안내는 스킬입니다. cozzle은 버전마다 Claude Code 플러그인을 `${XDG_DATA_HOME:-~/.local/share}/cozzle/claude-plugin/<버전>/`에 씁니다(폴더 권한 700, 파일 600). 안에는 `cozzle` 스킬(`skills/cozzle/SKILL.md`, 세션은 본문이 필요할 때까지 짧은 설명만 읽습니다)과 에이전트 상태 훅(`hooks/hooks.json`)이 있습니다. 사용자 `~/.claude` 설정은 고치지 않습니다. 스킬 안에서는 읽기 명령(`cozzle guide`, `status`, `tab list`, `tab read`, `browser snapshot`, `text`, `info`, `tabs`, `screenshot`, `console`, `network`, `git status`, `git log`, `agents`, `agent config`, `settings`)과 `cozzle notify`만 권한을 묻지 않습니다. 명령·스크립트를 돌리거나 페이지를 움직이거나 로그인하는 명령은 사용자 권한 설정대로 묻습니다. Codex는 **설정 → 에이전트 → Codex 스킬 → 설치**를 누르면 같은 스킬을 `~/.codex/skills/cozzle`(`CODEX_HOME`이 있으면 그 아래)에 넣습니다. cozzle이 만들어 `.cozzle-managed` 파일로 표시한 폴더만 고칩니다.

cozzle 안내는 레포의 [`src/agent_guide.md`](https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md)와 같고, 터미널에서 `cozzle guide`로 볼 수 있습니다. 주요 내용:[^agent-guide]

- `browser snapshot` 끝에 다음에 쓸 길이 붙습니다: 그 페이지의 WebMCP 도구(`pageTools`)와 이 사이트에 저장한 로그인(`savedLogin`).

- 웹 화면 확인은 별도 브라우저를 띄우지 말고 cozzle 브라우저 탭을 쓸 것
- 탭을 늘리지 말고, 같은 용도면 같은 `--name`으로 다시 쓸 것
- 사용자가 지금 봐야 하는 화면은 `--split`으로 옆 칸에 보이고, 로그·빌드처럼 안 봐도 되는 것은 탭만 만들 것
- 개발 서버·빌드는 `cozzle tab new terminal --name 이름 --run 명령`으로 따로 띄우고 `tab read`로 로그를 볼 것
- 문제를 짚을 때는 페이지에 상자와 이름표를 그리고 `cozzle notify`로 알릴 것
- 파일 위치는 글로 적지 말고 `cozzle open <파일> --line N`으로 열어 보여 줄 것
- 로그인이 필요하면 비밀번호를 묻지 말고 사용자에게 cozzle 브라우저에서 로그인해 달라고 부탁할 것
- 사용자가 보고 있는 브라우저 탭을 함부로 닫거나 다른 주소로 옮기지 말 것

## 서브에이전트

Claude Code가 Agent(Task) 도구로 띄운 서브에이전트와 Codex가 `spawn_agent`로 띄운 하위 에이전트는 왼쪽 사이드바에서 그 터미널 탭 아래에 목록으로 보입니다. 에이전트 팀에서 tmux 창으로 도는 팀원도 같은 목록에 나옵니다.[^subagents]

- 줄마다 이름(Agent 도구의 `description`, 팀원 이름, Codex는 에이전트 별명이나 없으면 맡긴 일의 첫 줄)과 오른쪽에 상태가 상태 색으로 나옵니다. 줄에 올리면 종류(Agent 도구의 에이전트 종류나 Codex 역할), 상태의 뜻, 걸린 시간과 끝난 지 얼마나 됐는지가 보입니다.
- 서브에이전트가 띄운 서브에이전트는 부모 바로 아래에 단계마다 한 칸씩(3단계까지) 들여 나옵니다. 부모가 끝나 목록에서 빠지면 자식은 그만큼 왼쪽으로 옵니다. 목록에는 실행 중이거나 답을 기다리는 것, 나머지는 마지막 활동 뒤 5분 동안, 그리고 기록 탭이 열린 것이 남습니다.
- 상태는 그렇다고 적힌 기록으로만 정합니다. 기록이 조용하다고 끝난 것으로 보지 않습니다.

| 상태 | 표시 | 언제 |
|---|---|---|
| **실행 중** | 숨 쉬는 파란 점 | 끝 기록이 아직 없고, 그것을 가진 탭의 Claude Code·Codex 프로세스가 살아 있습니다. 뒤에서 도는 서브에이전트는 부모 차례가 끝나도, 기록이 아무리 오래 조용해도 실행 중입니다. |
| **입력 대기** | 노란 점 | 실행 중이고, 그 서브에이전트의 권한 요청이나 질문이 답을 기다립니다. |
| **완료** | 초록 체크 | 설명 파일의 끝 표시, `SubagentStop` 훅, 기록 끝의 `SubagentStop` 훅 줄이나 끝난 응답이 있고, 띄운 백그라운드 셸·에이전트·모니터가 모두 알림을 보냈을 때입니다. Codex는 차례가 끝났을 때입니다. |
| **실패** | 빨간 원 안 ×표 | 기록이 API 오류(사용 한도 등)로 끝났습니다. Codex는 차례 안에 오류가 났을 때입니다. |
| **취소됨** | 회색 금지 표시 | 기록이 중단(`Esc`)으로 끝났거나 작업 목록에서 멈췄습니다. Codex는 차례가 끊겼을 때입니다. |
| **알 수 없음** | 회색 물음표 | 끝 기록이 없는데 그것을 돌리던 프로세스가 없습니다(꺼졌거나, 새 프로세스가 세션을 이어 열었습니다). 실행 중으로도 완료로도 보이지 않습니다. |

- 기록의 마지막 차례보다 먼저 적힌 끝 표시는 같은 서브에이전트의 앞선 실행 것입니다. 일을 더 받으면 다시 실행 중이 됩니다. Codex 하위 에이전트도 새 차례가 시작되면 다시 실행 중입니다.
- 목록 머리 줄을 누르면 목록을 접고 폅니다. 머리 줄에 개수와 실행 중인 수가 보입니다.
- 줄을 누르면 리더 칸 옆 칸에 보입니다. 처음 것은 리더 오른쪽에 열리고, 같은 리더의 다른 서브에이전트·팀원이 이미 칸을 갖고 있으면 그 칸 아래에 쌓입니다. 이미 보이는 것을 누르면 그 칸으로 갑니다.
- 줄을 오른쪽 클릭하면 **기록 보기**가, 기록 탭이 열려 있으면 **기록 탭 닫기**가 나옵니다.

### 서브에이전트 보기

서브에이전트는 Claude Code나 Codex 프로세스 안에서 돌아 따로 터미널이 없습니다. 보기 탭은 기록을 Claude Code 화면처럼 터미널 글꼴과 색으로 그립니다.

- `>`는 요청, `⏺`는 답과 `Bash(cargo test)` 같은 도구 호출, `⎿`는 도구 결과의 앞 3줄입니다. 나머지는 `… +N줄`로 줄입니다. 실패한 결과는 빨간색입니다.
- 새 줄은 적히는 대로 나타납니다(보이는 탭은 0.4초마다 기록을 다시 읽습니다). 맨 아래를 보고 있을 때만 기록 끝을 따라 내려갑니다. 위로 올리면 따라가기를 멈추고, **맨 아래로**를 누르면 다시 따라갑니다. 긴 실행은 마지막 400단계만 보입니다.
- 머리 줄에는 설명(길면 …으로 자름), 에이전트 종류, 상태와 **보기 전용** 배지가 있습니다. 입력해도 아무 일이 없기 때문이며, 배지에 올리면 **읽기 전용 · 서브에이전트는 입력을 받지 않습니다**가 뜹니다. 글은 골라서 복사할 수 있습니다.
- 기록에 줄이 생기기 전에는 설명과 **아직 기록이 없습니다**를 보입니다. 기록 파일이 아예 없으면 **기록 파일이 없습니다 · 세션 기록 저장이 꺼져 있으면 생기지 않습니다**라고 적습니다.
- 서브에이전트가 완료되면 마지막 줄에 **완료 · 걸린 시간**이 나옵니다. 끝나면(완료·실패·취소) 탭은 그대로 남고 기록은 더 읽지 않습니다.
- 서브에이전트 보기 탭은 cozzle을 다시 켜면 되살아나지 않습니다.
- 보기 탭은 기록 파일만 읽습니다. 보기 탭을 닫아도 서브에이전트는 계속 돕니다.

### cozzle 탭의 팀원

진짜 tmux 밖의 cozzle 터미널은 프로그램에게 tmux 안이라고 알립니다(`TMUX=cozzle,…`, `TMUX_PANE=%<탭>`). 그래서 Claude Code 에이전트 팀(`teammateMode`가 `auto`나 `tmux`)은 팀원을 tmux 창 대신 터미널 탭으로 엽니다. cozzle 명령 폴더의 `tmux`는 Claude Code가 쓰는 칸 명령(`split-window`, `respawn-pane`, `send-keys`, `select-pane -T`, `kill-pane`, `display-message`, `list-panes`, 레이아웃·색 명령은 아무것도 하지 않고 성공)만 맡고, 직접 치는 `tmux`, `tmux attach` 같은 나머지는 진짜 tmux로 넘깁니다.

- 팀원 탭은 리더 칸 옆 칸에 열리고, 같은 리더의 다음 팀원은 그 아래에 쌓입니다. 입력하던 칸은 그대로입니다. 탭을 누르면 입력할 수 있습니다.
- 팀원 탭은 세션에 저장하지 않고, 리더 탭을 닫으면 함께 닫힙니다. 이 길로는 팀원 탭만 바꾸거나 닫을 수 있습니다.
- `TMUX`를 본 프로그램은 알림·제목·클립보드를 tmux 통과 묶음으로 싸서 보내는데, 터미널 호스트가 풀어 그대로 동작합니다. 24비트 색도 그대로입니다(`CLAUDE_CODE_TMUX_TRUECOLOR=1`). 이 터미널에서 Claude Code는 그림을 화면에 그리지 않습니다.

### tmux 창의 팀원

에이전트 팀을 켜고 `teammateMode`를 `tmux`로(tmux 안이면 `auto`로도) 두면 팀원마다 tmux 창에서 온전한 Claude Code 세션이 돕니다. 이 줄을 누르면 그 창에 `tmux attach`로 붙는 터미널 탭이 열려, 팀원의 실제 터미널을 보고 입력할 수 있습니다.

- 리더가 cozzle 터미널처럼 tmux 밖에서 돌면 Claude Code는 창을 자기 tmux 서버 `claude-swarm-<리더 pid>`에 둡니다. cozzle은 `tmux -L claude-swarm-<pid> attach-session -t <창>`으로 붙고 그 창을 고릅니다.
- 창이 사용자 tmux 서버에 있으면 사용자 세션을 바꾸지 않게 읽기 전용(`-r`)으로 붙습니다.
- tmux 기본 키(`Ctrl-b d`)로 떼거나 탭을 닫으면 됩니다. 팀원은 계속 돕니다.

cozzle은 서브에이전트 기록을 `<설정 폴더>/projects/<폴더>/<세션>/subagents/` 아래에서, 팀원 창은 `<설정 폴더>/teams/session-<세션 번호 앞 8자>/config.json`에서 읽습니다. 설정 폴더는 `CLAUDE_CONFIG_DIR`을 따르고, 없으면 `~/.claude`입니다. 보기 탭은 `<설정 폴더>/projects` 안 `subagents` 폴더의 `agent-*.jsonl`과 `<Codex 폴더>/sessions` 아래 Codex `rollout-*.jsonl`만 읽습니다. `..`가 든 경로나 그 폴더 밖으로 나가는 링크는 읽지 않습니다.

탭의 세션은 Claude Code가 프로세스마다 남기는 세션 파일, cozzle 훅 기록, 실행 인자의 `--resume`·`--session-id` 순서로 찾습니다. 도는 Claude Code 여럿이 같은 세션을 가리키면(여러 터미널에서 같은 `--resume` 번호로 연 경우) 가장 늦게 시작한 것만 그 세션을 가집니다. 다른 탭에는 그 세션의 서브에이전트, 상태, **마침**, 알림이 나오지 않고, AI 편집과 컨텍스트 사용량도 가진 탭에만 나옵니다. 알림을 누르면 그 알림을 보낸 프로세스의 탭으로 갑니다. 다시 켤 때도 한 탭만 그 세션을 이어 엽니다. 이것이 하나도 없는 Claude Code(cozzle 0.5.0 전에 띄운 것 등)는, 그 폴더의 세션 기록 중 그 프로세스가 시작한 뒤 처음 쓰였고 같은 폴더의 다른 Claude Code가 시작하기 전인 기록을 씁니다. 그런 기록이 꼭 하나이고 다른 프로세스가 쓰지 않을 때만 고릅니다. 아니면 다른 탭의 것을 보이는 대신 서브에이전트를 보이지 않습니다.

Codex는 Codex 프로세스가 열어 둔 파일로 탭의 세션 기록을 찾고, `$CODEX_HOME/sessions`(기본 `~/.codex/sessions`)에서 첫 줄의 `parent_thread_id`가 그 세션(이나 그 하위 에이전트)인 기록을 찾습니다. 하위 에이전트마다 기록이 따로 있습니다.

에이전트는 같은 목록을 `cozzle agents`로 읽습니다.

## 에이전트 구성 보기

오른쪽 패널 [에이전트 구역](Side-Panels-ko.md#에이전트)의 **구성** 탭에서 Claude Code나 Codex가 이 워크스페이스에서 읽는 규칙, 스킬, 서브에이전트, 명령, MCP 서버, 훅을 봅니다. 에이전트는 `cozzle agent config`로 전체 목록을 읽고, `cozzle panel agent`로 사용자에게 이 탭을 엽니다.[^agent-config]

## 권한 확인 없이 실행

[설정](Settings-ko.md#에이전트) → 에이전트 → **권한 확인 없이 실행**. 기본값은 **꺼짐**입니다. `~/.config/cozzle/settings.json`에 이미 `"bypassPermissions": true`가 있으면 그대로 따릅니다.

켜져 있으면 에이전트가 파일 수정·명령 실행마다 묻지 않습니다. Codex는 샌드박스도 끕니다. 터미널에서 `claude`나 `codex`를 직접 입력할 때만 붙습니다. 에이전트가 자기 셸 도구로 돌린 `claude -p`·`codex exec`나 입력·출력이 파이프인 명령은 권한 확인과 샌드박스를 그대로 둡니다. cozzle은 에이전트를 띄울 때마다 설정을 읽으므로, 바꾼 값은 이미 열린 터미널에서도 다음 실행부터 적용됩니다. 직접 준 권한 옵션이 늘 이깁니다. 워크스페이스 설정 파일은 이 항목을 끄기만 할 수 있습니다.

## 작업 중 잠자기 막기

[설정](Settings-ko.md#에이전트) → 에이전트 → **작업 중 잠자기 막기**. 기본값은 켜짐입니다.

cozzle 터미널에서 Claude Code나 Codex가 일하는 동안 화면이 꺼지거나 컴퓨터가 잠들지 않게 합니다. 답을 기다리는 에이전트는 일하는 것으로 치지 않습니다. 마지막 에이전트가 일을 멈추고 30초 뒤에 풀리고, 설정을 끄면 바로 풀립니다.

종료할 때 **백그라운드에서 계속**을 고르면([터미널](Terminal-ko.md#다시-켜도-살아-있는-터미널)) 터미널 호스트가 이어 맡습니다. 붙은 cozzle 앱이 없고 일하는 에이전트가 있는 동안 macOS는 `caffeinate -i -w <호스트 pid>`, Linux는 `systemd-inhibit --what=sleep`을 돌립니다(시스템만 깨워 두고 화면은 꺼질 수 있음). Windows에는 터미널 호스트가 없습니다.

| 운영체제 | 방법 |
|---|---|
| macOS | `caffeinate -dims` |
| Linux | `systemd-inhibit --what=idle:sleep`, cozzle이 끝나면 함께 끝남 |
| Windows | cozzle이 끝날 때까지 `SetThreadExecutionState`를 거는 PowerShell 도우미 |

## 작업이 끝나면 알림 받기

에이전트가 `cozzle notify "제목" "내용"`을 부르면 cozzle 알림 목록에 남고 운영체제 알림으로도 뜹니다. 에이전트 안내에는 진행 상황마다 보내지 말고 완료와 확인 요청에만 쓰며, 제목·내용은 사용자가 쓰는 언어(모르면 `cozzle settings get language`의 cozzle 화면 언어)로 쓰라고 적혀 있습니다. Claude Code와 Codex가 직접 보내는 영어 알림은 cozzle이 아는 글이면 화면 언어로 바꿔 보입니다. 끄는 법은 [알림](Side-Panels-ko.md#알림)에 있습니다.[^notify]

## 권한과 질문에 앱에서 답하기

Claude Code가 권한·질문(`AskUserQuestion`)·계획 승인을 물으면 cozzle은 `PermissionRequest` 훅으로 바로(Claude Code 자신의 알림보다 6초쯤 먼저) 받아, 그 터미널을 보고 있지 않을 때 오른쪽 아래에 카드로 보입니다. 머리에 물은 워크스페이스와 탭이 나옵니다. 권한이면 명령·파일을 최대 여섯 줄까지 보이고 아래로 흐려지며, 질문이면 선택지를 설명과 함께 줄로 한 번만 보입니다. 요청이 여럿이면 오래된 것부터 하나씩 보이고, [알림](Side-Panels-ko.md#알림) 맨 위 **확인할 것**에도 나옵니다. 운영체제 알림에는 **허용**·**거부** 단추가 있습니다.[^cli]

- **허용**, **세션 동안 허용**(Claude Code가 규칙을 제안할 때), **거부**, 선택지 줄. 여러 개 고르는 질문은 줄을 누르면 체크가 켜지고 꺼지며 **제출**이 체크한 것을 보냅니다. 카드를 누른 뒤 `1`–`9`는 선택지를 고르거나(여러 개면 켜고 끄기), `↑` `↓`는 옮기고, `Space`는 켜고 끄며, `Enter`는 고르거나 제출합니다. cozzle은 그 터미널에 키를 0.15초 간격으로 하나씩 쳐서 답합니다(`1`, `2`, `Esc`, 선택지 번호). Claude Code는 자기 프롬프트가 떠 있는 동안 훅의 답을 무시하기 때문입니다. 여러 문항, 번호 없는 선택지(10개 이상), 같은 터미널에 더 오래된 프롬프트가 떠 있는 요청은 카드에 선택지를 적고 **터미널로 이동**만 둡니다.
- **터미널로 이동**은 물은 탭을 보여 줍니다(필요하면 워크스페이스도 바꿉니다). **×**(카드를 누른 뒤 `Esc`도 같음)는 답하지 않고 카드만 숨깁니다. Claude Code는 터미널에서 계속 기다리고 요청은 **확인할 것**에 남습니다.
- 이 카드와 업데이트 카드는 오른쪽 아래에 한 줄로 쌓여(요청이 위) 겹치지 않습니다.
- 카드와 알림은 물은 탭에서 도는 에이전트(Claude Code, Codex 등)의 이름을 적고, 알 수 없으면 **에이전트**라고 적습니다. 에이전트가 `cozzle checkpoint restore`로 [체크포인트 되돌리기](Side-Panels-ko.md#체크포인트)를 청할 때도 같은 카드를 씁니다.
- 백그라운드로 도는 서브 에이전트는 훅으로만 묻고 터미널에 프롬프트가 없어, 키를 치면 입력칸에 들어갑니다. 이런 요청은 훅으로 답하고, 그 탭을 보고 있어도 카드를 보입니다.
- 요청이 더는 기다리는 중이 아니면 카드는 바로 사라집니다. 터미널에서 답했거나 차례가 끝났을 때(그 도구의 다음 훅 이벤트, `Stop`, `UserPromptSubmit`, `SessionEnd`, 또는 OSC 7501로 더 기다리지 않는다고 알림), 훅이 끝났거나 연결이 끊겼을 때, 탭을 닫았을 때입니다. 그 알림도 목록에서 사라집니다. 사라진 요청의 훅이 아직 돌면 멈추라고 알리고, 30초쯤 안에 같은 요청으로 다시 물어도 새 카드를 띄우지 않습니다. 훅은 한 번에 최대 20초 기다렸다가 같은 요청으로 다시 묻고, 8초 안에 다시 묻지 않는 카드는 거둡니다. 그 사이에는 프롬프트가 바뀌었을 수 있어 단추를 끄고 **터미널에서 답하세요**를 보이며, 훅이 다시 물으면 단추가 살아납니다. Claude Code가 더는 기다리지 않는다고 알렸으면(OSC 7501) 키를 치지 않습니다. 알림 단추도 같은 검사를 거칩니다.
- cozzle이 꺼져 있거나 옛 판이거나 입력을 모르면 훅은 아무것도 찍지 않고 0으로 끝나 Claude Code가 그대로 묻습니다. `claude -p`와 SDK에서는 아무것도 하지 않습니다.
- Qwen Code, GitHub Copilot CLI, OpenCode: 권한 요청이 같은 카드에 **허용**·**거부**로 뜨고, cozzle은 키를 치지 않고 그 에이전트의 훅이 내는 결정으로 답합니다([에이전트별 지원 수준](#에이전트별-지원-수준)). Qwen Code와 GitHub Copilot CLI는 훅이 끝나야 자기 확인 창을 띄우므로, 그 탭을 보고 있어도 카드가 뜹니다. **터미널로 이동**은 결정 없이 훅을 끝내서 에이전트가 터미널에서 평소처럼 묻게 합니다. 15분 안에 답하지 않은 요청은 거부되며, cozzle이 스스로 허용하는 일은 없습니다. cozzle이 꺼져 있으면 훅은 아무것도 찍지 않고 에이전트가 터미널에서 묻습니다. 이 에이전트들의 질문은 터미널에 남습니다.

## 사이드바에서 에이전트 상태 보기

Claude Code나 Codex가 도는 사이드바 탭 줄에는 그 터미널 작업 폴더의 Git 브랜치(예: `main`)가 보입니다. 워크트리는 자기 브랜치를 보여 줍니다. 브랜치 없이 커밋에 있으면(detached HEAD) 커밋 앞 7자를 보입니다. 마우스를 올리면 전체 내용이 도움말로 뜹니다.[^agent-state]

탭 줄에는 에이전트가 무엇을 하는지도 보입니다.

| 표시 | 뜻 |
|---|---|
| 숨 쉬듯 흐려졌다 진해지는 파란 **작업 중** | 에이전트가 일하는 중입니다. 동작 줄이기를 켜면 글자가 멈춰 있습니다 |
| 노란 **입력 대기** | 권한 확인처럼 사용자의 답을 기다립니다. 도움말에 무엇을 묻는지 나오며, cozzle이 아는 글이면 화면 언어로 바꿉니다. 권한이나 답을 묻는 기다림이면 카드로 이미 알리지 않았을 때 1.5초 뒤 cozzle도 알립니다. 차례를 마치고 쉬는 동안 오는 알림은 기다림이 아닙니다. 기다림이 끝나면 그 알림을 지우고, 닫은 탭의 알림은 읽지 않은 수에 세지 않습니다. Claude Code, [cozzle 훅이 붙는 에이전트](#에이전트별-지원-수준), 그리고 알림·벨을 보내는 [다른 에이전트](#다른-터미널-에이전트)에 해당합니다 |
| 초록 체크와 **마침** | 다른 탭을 보는 사이 일을 마쳤습니다. 그 탭을 열면 사라집니다 |

쉬는 탭은 알림을 만들지 않습니다. 알림과 **마침**은 그 탭 자신의 Claude Code에서 일어난 일에서만 옵니다. 권한·질문, cozzle을 켠 뒤 프롬프트를 보낸 차례의 끝, 실패입니다. 프롬프트 자리에서 1분 쉬면 Claude Code가 보내는 알림("입력을 기다린다"), 선택창 같은 대화상자(요청이 아닙니다), 이어 연 세션이나 백그라운드 에이전트가 깨운 세션에서 프롬프트를 보내기 전에 끝난 차례(훅이 마지막 프롬프트 시각을 적어 둡니다), 에이전트가 쉬는 동안 터미널이 다시 그린 출력은 알림이 되지 않습니다. **마침** 표시는 훅이나 터미널 상태가 알린 **작업 중**이 있어야 하고 출력만으로는 생기지 않습니다.

Claude Code 2.1.295부터는 물음에 답하는 터미널에 상태를 터미널 시퀀스(OSC 7501)로 알립니다. cozzle 터미널 호스트가 이 물음에 답하므로, 이 상태가 있으면 가장 앞섭니다. 없으면 훅을 씁니다. cozzle 플러그인에(플러그인을 못 쓰면 [상태 줄](#사용량컨텍스트-표시)을 정하는 같은 `--settings`에) `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification`, `Stop`, `SessionStart`, `SessionEnd`, `SubagentStop`, `PermissionRequest` 이벤트의 `cozzle-cli agent-hook` 훅을 붙입니다. 사용자 훅도 그대로 함께 돕니다. 백그라운드 서브 에이전트의 권한 요청에 답할 때를 빼면 이 훅은 아무것도 찍지 않고 늘 성공으로 끝나 Claude Code 동작을 바꾸지 않습니다. 훅 상태가 `<설정 폴더>/sessions/<pid>.json`보다 앞섭니다(팀원이 살아 있으면 세션 파일은 차례가 끝나도 busy). 다만 `Esc`로 멈춘 차례는 훅이 없어 세션 파일이 쉬는 것으로 바뀌면 끝으로 보고(세션 기록의 마지막 차례가 중단인지도 봅니다), 질문 뒤에 세션 파일이 busy가 되면 터미널에서 답한 것으로 봅니다. 세션 파일의 `shell`(백그라운드 명령만 남음)은 쉬는 것입니다. 대화 압축 뒤의 `SessionStart`는 상태를 바꾸지 않습니다. 상태는 2초마다 확인합니다.[^cli]

둘 다 없으면(cozzle 0.5.0 전에 띄웠거나 cozzle 밖에서 `--resume`으로 연 Claude Code, Codex) 터미널 출력을 봅니다. 에이전트는 일하는 동안 화면을 1초에 여러 번 다시 그리고 프롬프트에서 기다릴 때는 조용합니다. 그래서 두 번 잇달아 확인할 때 출력이 있으면 **작업 중**으로 보이고, 3초 조용하면 돌아갑니다. 키를 누르거나 크기·포커스를 바꾼 뒤 0.3초 안의 출력은 세지 않습니다. 훅이 쉰다고 했어도 출력이 5초 넘게 이어지면 놓친 훅으로 보고 **작업 중**을 보입니다. **입력 대기**는 Claude Code가 알린 상태, [cozzle 훅이 붙는 에이전트](#에이전트별-지원-수준)의 훅, [다른 에이전트](#다른-터미널-에이전트)가 직접 보낸 알림·벨로만 보입니다.

## 사용량·컨텍스트 표시

에이전트가 cozzle 터미널에서 돌 때만 하단 상태 줄에 나옵니다. 15초마다 새로 읽습니다.[^usage]

```
● Claude  Opus 5.5 medium ⚡   5시간 77% [■■■■□]   주간 93% [■■■■■]   컨텍스트 50% [■■■□□]
```

한도와 컨텍스트마다 짧은 이름과 작은 배터리가 붙고, 비율 숫자는 배터리 안에 보입니다. **사용량 표시** 설정으로 무엇을 보일지 고릅니다. **남은 양**(기본값)이면 남은 만큼, **사용한 양**이면 쓴 만큼 찹니다. 색은 어느 쪽이든 남은 양을 따라 넉넉하면 초록, 20% 이하 남으면 주황, 10% 이하 남으면 빨강입니다. 마우스를 올리면 전체 이름, 지금 보이는 쪽을 밝힌 비율(`5시간 40% 남음` 또는 `5시간 60% 사용`), 초기화까지 남은 시간(`3시간 12분 후 초기화`)이 보입니다. 값이 바뀌면 채움이 200ms 동안 새 값으로 움직이고, 시스템의 동작 줄이기가 켜져 있으면 바로 바뀝니다.

Claude는 상태 줄에 있는 한도를 모두 보입니다: 5시간, 주간, 모델별 주간(`seven_day_opus`는 **Opus 주간**), 추가 사용(`spend_limit`, **추가 사용 $사용액/$한도**). cozzle이 모르는 모델 키는 뺍니다. API 키, 옛 Claude Code, `claude -p`, 직접 준 `--settings`처럼 한도를 읽지 못했으면 0% 배터리 대신 **한도 정보 없음**이 보입니다. Fable처럼 상태 줄에 아직 주간 한도가 오지 않는 모델은 모델 이름만 보이고, 도움말 풍선에 Claude Code에서 `/usage`로 확인하라고 적힙니다.

| 항목 | 읽는 곳 |
|---|---|
| 모델 | Claude Code 상태 줄(아래 설명)의 모델 이름, 노력 단계, 빠른 모드면 ⚡. 없거나 기록보다 오래됐으면 그 터미널 작업 폴더의 최신 세션 기록의 모델 ID |
| 남은 컨텍스트 | Claude Code 상태 줄. 없으면 같은 기록의 마지막 응답 토큰 수. Claude는 창 크기를 200K로 보고, 모델 이름에 `[1m]`이 있거나 200K를 넘었으면 1M으로 봅니다(어림값) |
| Claude 남은 한도 | 최근 5분 안에 저장된 Claude Code 상태 줄(`rate_limits`) 중 가장 새것(세션 무관). 쉬는 세션의 파일은 다른 세션이 쓴 양을 모르므로 그보다 오래된 것은 쓰지 않습니다. 없으면 **한도 정보 없음** |
| Codex 한도 | Codex 세션 기록의 `rate_limits` 값(`primary`, `secondary`)과 초기화 시각 |

cozzle 터미널에서 `claude`를 실행하면, cozzle이 상태 줄 명령을 `cozzle-cli statusline`으로 정하는 `--settings`를 붙입니다. 이 명령은 세션마다 상태 줄 JSON을 `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/`에 저장한 뒤, 사용자가 정해 둔 상태 줄 명령이 있으면 그것을 돌려 출력을 보여 줍니다. 로그인 토큰은 읽지 않고, 사용량을 묻는 요청도 보내지 않습니다.[^cli]

Gemini CLI, Qwen Code, OpenCode는 [cozzle 훅](#에이전트별-지원-수준)이 답을 마칠 때마다 알려 주는 모델과 남은 컨텍스트를 Claude·Codex 옆에 보입니다. 요금제 한도는 없습니다.

여러 터미널에서 같은 도구가 돌면 지금 보는 탭을 먼저 씁니다. 상태 줄 파일에 무엇이 남고 어떤 상태 줄 명령이 도는지는 [보안과 개인정보](Security-and-Privacy-ko.md#claude-사용량을-얻는-방식)에 있습니다.

## 세션 이어 하기

- **cozzle을 다시 켤 때**: 터미널에서 돌던 세션 번호를 저장해 두었다가 같은 탭에서 `claude --resume <번호>` / `codex resume <번호>`로 이어 엽니다. [세션 복원](Getting-Started-ko.md#세션-복원)
- **다른 에이전트**: [다른 터미널 에이전트](#다른-터미널-에이전트)
- **지난 세션 골라 열기**: 오른쪽 패널 에이전트 구역의 [세션 탭](Side-Panels-ko.md#세션)에서 우클릭 → **이 세션 이어서 열기**

## 파일 편집기에서

문제의 **에이전트로 고치기**와 고른 코드의 **에이전트에게 묻기**는 이 워크스페이스에서 도는 세션으로, 없으면 읽기만 하는 한 번 실행으로 코드를 보냅니다. [파일 편집기](File-Editor-ko.md#에이전트로-고치기와-에이전트에게-묻기)를 봅니다.

## Codex와 Claude Code 사이 작업 연결

같은 폴더에서 Codex 세션 하나가 분석·설계·검토를 맡고 Claude Code 세션 하나가 구현을 맡는데, 둘 사이의 프롬프트와 결과를 손으로 옮기고 있다면 **작업 연결**을 씁니다. cozzle이 정해진 순서로 작업을 넘깁니다. Codex 분석 → Claude Code 구현 → Codex 검토이고, 검토가 **REWORK**일 때만 Claude Code가 다시 구현합니다. 횟수는 **최대 보완 횟수**(기본 3회)까지입니다.[^relay]

1. 에이전트 구역에서 **작업 연결**을 열고 **새 작업**을 고릅니다.
2. **요청**을 적고 **시작**을 누릅니다.

새 요청의 ID는 `TASK001`, `TASK002`, …이고 작업명은 `작업 001`, `작업 002`, …입니다. AI 호출 없이 번호로 만듭니다. 화면은 워킹트리별 연결 전체를 한 번에 보여 줍니다. **요청** 아래에 에이전트 칸 두 개가 나란히(패널이 좁으면 위아래로) 있습니다. **에이전트 1**은 분석·검토를 맡는 Codex 세션과 `analyze`·`review` 프롬프트 경로, **에이전트 2**는 구현을 맡는 Claude Code 세션과 `implement`·`rework` 프롬프트 경로입니다. 칸마다 세션 메뉴에서 그 에이전트의 탭이나 **자동**을 고릅니다. 그 아래에 **결과를 에이전트 1에 돌려주고 반복**(끄면 최대 보완 횟수 0으로 저장: 검토 한 번, 보완 없음), `SHARED.md`의 **공유 자료** 목록(`경로 | 용도`를 한 줄에 하나씩, 사전분석·설계서·흐름도나 그 밖의 자료), **최대 보완 횟수**가 있습니다. **연결 저장**으로 저장하면 다음 요청에서 다시 씁니다. 실행 중인 작업은 누가 누구에게 넘기는지와 회차/한도를 보여 줍니다. 작업 칩을 우클릭해 **삭제**를 고르면 실행 중이 아닌 작업을 지웁니다. `SHARED.md`의 항목을 빼고 `.ade/<작업>/` 폴더는 휴지통으로 보냅니다. 미리 정한 프롬프트가 교대 방식과 판정 기준을 정하므로 별도 완료 기준 입력란이나 필수 문서는 없습니다. 세션이 없으면 새 탭에서 시작합니다. 같은 워킹트리에 실행 중이거나 일시 중지·막힘 상태인 작업이 있을 때 들어온 요청은 순서대로 기다리며, 어떤 작업을 기다리는지 보여 줍니다. 그 작업이 통과하거나 **중지**하면 시작합니다. 시작할 때는 그 요청에서 고른 세션, 없으면 이전 작업의 세션, 없으면 저장된 세션을 쓰고, 그래도 없으면 **시작**처럼 세션을 고르거나 새로 엽니다. 사용자가 일하던 세션은 고르지 않습니다. 스스로 고를 수 없으면 일시 중지하고 **세션**에서 고를 세션을 알려 주며, 고른 뒤 **재개**하면 시작합니다. **세션**에서 고른 세션은 `SHARED.md`에 저장되어 다음 요청에서도 씁니다.

작업이 도는 방식:
- 순서와 상태는 cozzle이 정합니다. 에이전트는 분석·구현·검토만 합니다. 워킹트리 루트의 `SHARED.md`에 자료 경로와 용도, 프롬프트 경로, 세션, 작업별 산출물·결과·보완 지시 경로를 저장합니다. 상대 경로는 루트 기준입니다. 폴더를 지정하면 에이전트가 요청에 필요한 파일만 찾아 읽고 기존 자료는 옮기거나 복사하지 않습니다. 외부에서 연결 설정을 고치면 패널을 열거나 **SHARED.md 다시 읽기**를 눌러 반영합니다. 오래된 화면 값으로 저장하려 하면 충돌을 표시합니다. 각 단계는 같은 `SHARED.md`와 최신 자료를 다시 읽습니다.
- 메시지는 고정된 단계별 템플릿(`analyze`, `implement`, `review`, `rework`)에서 지정된 변수만 채웁니다. 연결 저장 시 기본 템플릿을 `.ade/prompts/`에 만들고, 기존 워킹트리 파일 경로를 지정할 수도 있습니다. 작업 시작 때 `.ade/<작업>/prompts/`에 복사해 그 작업 동안 고정합니다. 세션에 보내는 첫 메시지만 역할 안내를 가리킵니다. 상태를 묻거나 깨우는 메시지는 보내지 않습니다.
- 각 작업은 빈 `.ade/<작업>/artifacts.json`으로 시작합니다. 에이전트는 새 산출물이 생기면 경로·종류·설명을 목록에 더하고, 아직 만들 파일에는 `"planned": true`를 둡니다. 목록에서 예정이 아닌 파일은 실제로 있어야 합니다. 아직 예정인 파일이 있으면 구현은 `partial`이고 검토는 PASS가 될 수 없습니다. 구현은 통과한 검증이 있고 실패한 검증이 없을 때만 `done`입니다. 사전분석·설계서·흐름도 문서는 사용자가 정한 프롬프트나 요청에 있을 때만 만듭니다.
- 한 번에 한 에이전트만 일합니다. 다른 세션도 쉬고 있어야 메시지를 보냅니다. 두 에이전트는 작업 폴더에서 일해야 하며, 에이전트 프로세스의 작업 폴더가 다르면 작업을 멈춥니다.
- 한 단계는 두 가지가 모두 맞을 때만 끝납니다. 메시지를 보낸 뒤 에이전트의 차례 완료 신호가 왔고(Claude Code: 보낸 뒤의 프롬프트에 대한 `Stop` 훅, Codex: 보낸 지점 뒤 세션 기록의 `task_complete`), 실행 결과 파일 `.ade/<작업>/runs/<실행>.json`이 JSON으로 읽히고 이 실행과 단계를 적었으며 단계에 필요한 항목을 갖춘 경우입니다. 터미널이 조용해진 것만으로는 끝나지 않습니다.
- Codex의 검토 판정은 **PASS**(작업 끝), **REWORK**(근거·수정 대상·수정 내용·검증 기준을 갖춘 지적과 Claude Code용 보완 지시), **BLOCKED**(사유와 함께 멈춤, **재개**하면 그 단계를 다시 보냄)입니다.
- 결과가 없거나 JSON이 아니거나 다른 실행을 적었거나 항목이 빠졌을 때, 차례가 중단되거나 실패했을 때, 세션의 에이전트가 사라졌을 때, 차례가 시작되지 않을 때, 완료 신호 없이 차례가 끝났을 때는 멈추고 이유를 보입니다. 권한 요청은 **답을 기다리는 중**으로 보이고, 답하면 이어 갑니다. 마지막 구현이 적용 상태를 `unknown`으로 적었으면 REWORK도 사용자를 기다립니다.
- 실행 중이거나 일시 중지·막힘 상태인 작업을 **중지**하면 다음 메시지를 보내지 않습니다. 이미 도는 차례는 취소하지 않습니다. **재개**는 두 세션이 작업 폴더의 같은 에이전트 프로세스인지 확인한 뒤 지금 실행의 결과를 확인하거나 계속 지켜봅니다. 같은 완료로 단계를 두 번 보내지 않습니다.
- 입력은 고른 두 탭에만, 세션이 비어 있을 때만(작업 중·질문 중이 아니고 다른 실행 중인 작업이 쓰지 않을 때) 합니다. 조직 정책 `agentTabInput: false`이면 막힙니다. 메시지마다 내용을 뺀 `relay.send` 감사 이벤트가 남습니다.
- 상태와 인계 파일은 `<워킹트리>/.ade/<작업>/`의 `state.json`, `request.md`, 안내 파일, `artifacts.json`, `runs/`입니다. `.ade/.gitignore`가 Git에서 뺍니다. 프로젝트 자료는 `SHARED.md`가 가리키는 자리에 그대로 둡니다.
- cozzle을 다시 켜면 실행 중이던 작업은 일시 중지로 돌아옵니다. 탭 번호는 바뀌어도 에이전트 프로세스는 계속 돌기 때문에 **재개**가 다시 찾습니다. 세션이 끝났으면 **세션**에서 새 탭을 고릅니다.

## 에이전트별 지원 수준

에이전트마다 cozzle이 보여 줄 수 있는 것은 그 에이전트가 문서로 열어 둔 것에 달려 있습니다. cozzle은 에이전트의 훅이나 플러그인을 cozzle이 만든 파일로만, 문서에 있는 실행 옵션이나 환경 변수로 넘겨서 씁니다. 사용자 설정이나 저장소 설정은 고치지 않습니다.[^agent-cli]

| 에이전트 | 작업 중 / 입력 대기 / 완료 | 상태 줄의 모델·컨텍스트 | 권한 요청 | 사이드바 서브에이전트 | 다시 켤 때 이어 열기 |
|---|---|---|---|---|---|
| Claude Code | 정확함(OSC 7501, 훅) | 모델, 컨텍스트, 요금제 한도 | **허용**·**거부**·선택지가 있는 카드 | 있음 | 그 세션 ID |
| Codex | 출력과 Codex 알림 | 모델, 컨텍스트, 한도 | 알림, **터미널로 이동** | 있음 | 그 세션 ID |
| Gemini CLI | 정확함(훅) | 모델, 컨텍스트 | 알림, **터미널로 이동** | 없음 | 최근 세션 |
| Qwen Code | 정확함(훅) | 컨텍스트 | **허용**·**거부** 카드(질문은 터미널) | 없음 | 최근 세션 |
| GitHub Copilot CLI | 정확함(훅, 플러그인) | 없음 | 기본 모드에서 **허용**·**거부** 카드(질문은 터미널) | 없음 | 최근 세션 |
| OpenCode | 정확함(플러그인) | 모델, 컨텍스트 | **허용**·**거부** 카드(질문은 터미널) | 없음 | 최근 세션 |
| Goose, Amp, Aider | 출력과 벨 | 없음 | 벨만 | 없음 | Goose, Aider: 최근 세션 |
| Cursor CLI, Kiro CLI, Crush | 출력, 그리고 켜 두면 그 알림 | 없음 | 알림만 | 없음 | Cursor CLI, Kiro CLI: 최근 세션 |

cozzle이 훅을 넘기는 방법과, 나머지가 어림으로 남는 까닭:

- **Gemini CLI**: `GEMINI_CLI_SYSTEM_DEFAULTS_PATH`로 cozzle 설정 파일을 넘깁니다. `BeforeAgent`, `BeforeTool`, `AfterTool`, `Notification`(`ToolPermission`), `AfterAgent`, `SessionStart`, `SessionEnd` 훅이 들어 있습니다. Gemini CLI는 설정 층마다의 훅 목록을 합치므로 사용자 훅도 그대로 돕니다. 모델과 토큰 수는 `AfterAgent`가 알려 주는 대화 기록의 마지막 답에서 읽고, 컨텍스트 창은 모델 이름으로 정합니다(Gemini 2.x·3은 1M). Gemini CLI에는 도구를 허용할 수 있는 훅이 없습니다. `BeforeTool`은 거부하거나 확인 창을 띄우게 할 수만 있고 Gemini CLI 정책이 물을지 정하기 전에 돌며, `Notification` 훅은 지켜보기만 합니다. 그래서 요청은 터미널에 남습니다. 컴퓨터에 시스템 기본 설정 파일(`/Library/Application Support/GeminiCli/system-defaults.json`, `/etc/gemini-cli/system-defaults.json`)이 따로 있으면 그것을 그대로 두고, 그 탭은 예전처럼 알림을 씁니다.
- **Qwen Code**: 같은 방식으로 `QWEN_CODE_SYSTEM_DEFAULTS_PATH`에 `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Notification`, `Stop`, `StopFailure`, `SessionStart`, `SessionEnd` 훅을 넘깁니다. 남은 컨텍스트는 `Stop`의 `context_usage`로 압니다. Qwen Code는 거기에 모델을 넣지 않습니다. `PermissionRequest` 훅(제한 960초)은 Qwen Code가 사용자에게 물을 요청을 받습니다. cozzle은 카드를 보이고 `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`(또는 `"deny"`)를 찍으며, 그러면 Qwen Code는 자기 확인 창을 띄우지 않습니다. 질문(`ask_user_question`)은 터미널에 맡깁니다.
- **GitHub Copilot CLI**: `--plugin-dir`로 cozzle 플러그인을 넘깁니다. 그 `hooks.json`은 `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Notification`(`permission_prompt`, `elicitation_dialog`), `Stop`, `SessionStart`, `SessionEnd`를 받습니다. 대화형으로 시작할 때만, macOS와 Linux에서만 붙습니다(훅이 셸 명령이라서). 모델과 컨텍스트는 사용자 설정의 상태 줄 명령에만 주어져서 보이지 않습니다. `PermissionRequest` 훅(제한 960초)은 Copilot 자신의 규칙과 확인 창보다 먼저 모든 요청을 받습니다. cozzle은 카드를 보이고 `{"behavior":"allow"}`(또는 `"deny"`, 같은 답을 `hookSpecificOutput` 꼴로도 함께)를 찍습니다. 훅이 Copilot 규칙보다 먼저 돌기 때문에, Copilot을 `--allow-all`, `--yolo`, `--allow-all-tools`, `--allow-tool`, `--allow-all-paths`, `--allow-url`, `--allow-all-urls`로 시작했으면 cozzle은 묻지 않습니다. 세션 안에서 준 허용(**세션 동안 허용**, `/allow-all`)은 cozzle이 알 수 없어서 그런 호출에도 카드가 뜰 수 있고, **터미널로 이동**하면 Copilot에 다시 맡깁니다. 훅이 허용할 수 없는 샌드박스 밖 실행 요청(`requestSandboxBypass`)과 질문(`ask_user`)은 터미널에 남습니다.
- **OpenCode**: `OPENCODE_CONFIG_DIR`로 cozzle 폴더를 넘기고, 그 안의 `plugins/cozzle.js`가 최상위 세션의 `session.status`, `session.idle`, `permission.asked`·`replied`, `question.asked`·`replied`·`rejected`와 끝난 답을 보냅니다(서브에이전트 세션은 뺍니다). 컨텍스트 창은 OpenCode가 알려 주는 제공자 목록에서 읽습니다. `permission.asked`이면 플러그인이 훅의 답을 기다렸다가 OpenCode가 플러그인에 주는 SDK 클라이언트의 답하기 호출(`postSessionIdPermissionsPermissionId`, `once`나 `reject`)로 넘깁니다. 그동안 OpenCode 자신의 확인 창도 떠 있고, 거기서 답하면 플러그인이 훅을 멈춰 카드가 사라집니다. 플러그인 클라이언트에 그 호출이 없는 OpenCode는 카드 없이 터미널에서 묻습니다. 질문(`question.asked`)은 터미널에 남습니다.
- **Codex**: 답할 수 있는 `PermissionRequest` 훅이 있지만, Codex는 사용자가 `/hooks` 화면에서 검토해 믿는다고 한 훅(또는 관리되는 훅)만 돌립니다. cozzle이 그 목록에 자신을 넣어야 해서 요청은 터미널에 남습니다.
- **Aider**: 훅이 없습니다. cozzle이 `AIDER_NOTIFICATIONS=true`와 터미널 벨을 울리는 `AIDER_NOTIFICATIONS_COMMAND`를 넣고, Aider는 사용자를 기다릴 때마다(답을 마쳤거나 예/아니요를 물을 때) 그 명령을 돌립니다.
- **Cursor CLI, Kiro CLI, Amp, Goose, Crush**: 훅이나 플러그인을 사용자 폴더나 저장소(`~/.cursor/hooks.json`, `~/.kiro/hooks/`, `~/.config/amp/plugins/`, `~/.config/goose/hooks.json`, `crush.json`)에서만 읽고 실행할 때 파일을 더할 옵션이나 변수가 없습니다. 쓰려면 사용자 설정에 파일을 써야 해서 출력·알림 어림으로 남고, 훅이나 플러그인이 답할 수 있는 경우(Amp의 `tool.call`, Cursor의 `beforeShellExecution`)에도 요청은 터미널에 남습니다.
- `Esc`로 멈춘 차례는 끝 이벤트가 없을 수 있습니다. Claude Code가 아닌 훅 에이전트가 **작업 중**인데 터미널이 20초 조용하면 쉬는 것으로 봅니다. 이 에이전트들은 일하는 동안 화면이 움직입니다.
- 아직 없는 것: 이 에이전트들의 서브에이전트 기록(형식이 다릅니다)과 특정 세션 ID로 이어 열기.

## 다른 터미널 에이전트

cozzle 터미널에서 아래 에이전트를 돌려도 cozzle이 알아봅니다. 설치와 로그인은 직접 합니다.[^agent-cli]

아래 에이전트는 모두 이렇게 됩니다.

- **탭**: 탭에 이름과 아이콘이 붙고, 출력이 이어지는 동안 **작업 중**이 보입니다([사이드바에서 에이전트 상태 보기](#사이드바에서-에이전트-상태-보기)).
- 에이전트가 직접 사용자를 부를 때 **입력 대기**: cozzle 훅([에이전트별 지원 수준](#에이전트별-지원-수준)), 터미널 알림(OSC 9·OSC 777)이나 터미널 벨. 그 탭에 입력할 때까지 남습니다. 알림은 목록에, 보고 있지 않은 탭이면 시스템 알림으로도 갑니다. 이런 신호가 없으면 짐작하지 않고 아무것도 표시하지 않으며, 출력이 멎었다고 **완료**로 표시하지 않습니다.
- **작업 중**일 동안 **작업 중 잠자기 막기**가 적용됩니다.

| 에이전트 | 명령 | 부르는 신호 | cozzle 안내 | 권한 확인 생략 | 다시 켤 때 |
|---|---|---|---|---|---|
| Gemini CLI | `gemini` | cozzle 훅([지원 수준](#에이전트별-지원-수준)) | **설정 → 에이전트 → Gemini CLI 확장** | `--approval-mode=yolo` | `gemini --resume latest` |
| GitHub Copilot CLI | `copilot` | cozzle 훅 | — | `--allow-all` | `copilot --continue` |
| Qwen Code | `qwen` | cozzle 훅 | `--append-system-prompt <짧은 안내>` | `--approval-mode=yolo` | `qwen --continue` |
| Goose | `goose` | 벨(cozzle이 `GOOSE_CLI_BELL=true`를 줌) | `GOOSE_MOIM_MESSAGE_FILE=<짧은 안내 파일>` | —(기본이 자율) | `goose session -r` |
| Amp | `amp` | 벨(cozzle이 `AMP_FORCE_BEL=1`을 줌) | — | —(기본이 확인 없음) | — |
| Cursor CLI | `cursor-agent` | `~/.cursor/cli-config.json`의 `notifications`를 켜면 알림 | — | `--force` | `cursor-agent resume` |
| Kiro CLI | `kiro-cli` | `chat.enableNotifications`(`bel`·`osc9`)를 켜면 알림 | — | — | `kiro-cli chat --resume` |
| Aider | `aider` | 벨(cozzle이 `AIDER_NOTIFICATIONS`와 벨 명령을 넣음) | — | `--yes-always` | `aider --restore-chat-history` |
| Crush | `crush` | 출력만(`option notifications osc`·`bell`을 주면 알림·벨) | — | `--yolo` | — |
| OpenCode | `opencode` | cozzle 플러그인 | — | — | `opencode --continue` |

- **명령**: 이 이름의 프로그램, 또는 인터프리터(`node`, `python`, 셸)가 돌리는 스크립트 이름으로 알아보므로 npm으로 깐 것도 됩니다. 다른 명령의 인자에 같은 낱말이 있는 것은 치지 않습니다. Cursor의 짧은 `agent` 명령은 너무 흔한 이름이라 알아보지 않습니다.
- **cozzle 안내**·**권한 확인 생략**: 이 표에서 붙일 것이 있을 때만 `claude`처럼 셸 함수로 감싸고, 옵션은 하위 명령이나 프롬프트 없이 대화로 켜면서 권한 방식을 직접 정하지 않은 실행에만 붙입니다. 이미 정해 둔 환경 변수가 이깁니다. 원래 명령은 `command <이름>`.
- **Gemini CLI 확장**: Gemini CLI는 자기 프롬프트를 통째로 바꾸는 시스템 프롬프트나 사용자 폴더의 파일만 읽어서, 켤 때는 아무것도 넘기지 않습니다. **설치**는 `~/.gemini/extensions/cozzle/`에 `gemini-extension.json`, `COZZLE_ADDR`가 있을 때만 따르라는 짧은 안내 `GEMINI.md`, 표시 파일 `.cozzle-managed`를 씁니다. **제거**는 그 파일만 지우고, cozzle이 만들지 않은 폴더는 건드리지 않습니다.
- **다시 켤 때**: 터미널 호스트 없이 다시 켜면 같은 탭에 이 문서화된 명령을 입력합니다. 세션 번호가 아니라 그 폴더·저장소의 마지막 세션을 이어 열므로, 같은 폴더에 같은 에이전트 탭이 둘이면 둘 다 마지막 세션을 엽니다.
- 쓰지 않는 것: 사용자나 저장소 설정 폴더의 훅과 플러그인, 사용자 안내 파일(`AGENTS.md` 등). cozzle의 훅 파일은 `${XDG_DATA_HOME:-~/.local/share}/cozzle/agent-hooks/<에이전트>/<판>/`에 두고 그 실행에만 넘깁니다.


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
[^agent-cli]: [src/agent_cli.rs](../../src/agent_cli.rs), [src/agent_skill.rs](../../src/agent_skill.rs)
[^agent-state]: [src/agent_state.rs](../../src/agent_state.rs), [src/workspace.rs](../../src/workspace.rs), [src/app.rs](../../src/app.rs)
[^relay]: [src/relay.rs](../../src/relay.rs), [src/relay_view.rs](../../src/relay_view.rs)
