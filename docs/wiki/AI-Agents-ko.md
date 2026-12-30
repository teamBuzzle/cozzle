---
type: Guide
title: "AI 에이전트"
description: "cozzle이 Claude Code·Codex와 함께 동작하는 방식: 붙이는 안내, 서브에이전트, 권한, 잠자기 막기, 사용량 표시를 다뤄요."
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
    title: "src/subagents.rs, src/subagent_view.rs, src/subagent_panel.rs"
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
---

[English](AI-Agents.md) | 한국어

# AI 에이전트

이 페이지는 cozzle 터미널에서 Claude Code·Codex를 쓰는 사람을 위한 안내예요. 에이전트를 켜는 법, cozzle이 에이전트에 붙이는 것, 서브에이전트 보기, 권한과 사용량 표시를 다뤄요.

cozzle 터미널에서 Claude Code나 Codex를 켜면, cozzle이 에이전트에게 cozzle을 다루는 법을 알려 줘요. 에이전트는 [`cozzle` 명령](Cozzle-CLI-ko.md)으로 사용자가 보는 브라우저 탭을 조작해요. 다른 터미널의 로그도 읽어요. 파일을 편집 탭에 열어 보여 주기도 해요.

Claude Code와 Codex는 따로 설치해 로그인해 두어야 해요. cozzle은 둘을 실행만 해요.

## 켜기

평소처럼 cozzle 터미널에서 실행해요.

```sh
claude
claude "로그인 화면 깨진 곳 찾아 줘"
codex
```

## 자동으로 붙는 것

cozzle 터미널(셸이 zsh·bash·sh일 때)에는 `claude`·`codex` 셸 함수가 정의돼요. 대화 세션을 열 때만 아래 인자를 앞에 붙여요. 사용자가 적은 인자는 그대로 뒤에 둬요.[^cli]

| 도구 | 붙는 인자 | 조건 |
|---|---|---|
| Claude Code | `--append-system-prompt-file <짧은 cozzle 안내>`와 `--plugin-dir <cozzle 플러그인>` | 항상. 플러그인 폴더를 못 쓰면 대신 긴 안내 전체 |
| Claude Code | `--permission-mode bypassPermissions` | 셋을 모두 채울 때. ① [권한 확인 없이 실행](#권한-확인-없이-실행)이 켜져 있음 ② 터미널에서 직접 입력함(입력·출력이 모두 터미널) ③ 권한 방식을 직접 정하지 않음(`--permission-mode`, `--allow-dangerously-skip-permissions`, `--dangerously-skip-permissions`, `--cloud`, `--teleport`) |
| Codex | `-c developer_instructions=<짧은 cozzle 안내>` | 항상 |
| Codex | `--dangerously-bypass-approvals-and-sandbox` | 셋을 모두 채울 때. ① 권한 확인 없이 실행이 켜져 있음 ② 터미널에서 직접 입력함 ③ 그 옵션이나 `--yolo`, `--approve-for-me`(`--not-so-yolo`), `--full-auto`, `-s`/`--sandbox`, `-a`/`--ask-for-approval`을 직접 주지 않음. Codex는 `-a`나 `--approve-for-me`와 이 옵션을 함께 받으면 시작하지 않아요 |

`claude mcp list`, `claude update`, `codex login`, `--version`, `--help` 같은 하위 명령에는 아무것도 붙이지 않아요. 안내 없이 원래 명령을 쓰려면 `command claude`, `command codex`로 실행하세요.

짧은 안내(세 문장)의 내용은 세 가지예요. 앱은 `cozzle` 명령으로 움직이기, 웹은 `cozzle browser`로 보기, 먼저 cozzle 스킬이나 `cozzle guide` 읽기예요. 사용자가 준 `--append-system-prompt`·`--plugin-dir`도 그대로 함께 붙어요.

긴 안내는 스킬이에요. cozzle은 버전마다 Claude Code 플러그인을 `${XDG_DATA_HOME:-~/.local/share}/cozzle/claude-plugin/<버전>/`에 써요(폴더 권한 700, 파일 600). 안에는 `cozzle` 스킬(`skills/cozzle/SKILL.md`, 세션은 본문이 필요할 때까지 짧은 설명만 읽어요), 에이전트 상태 훅(`hooks/hooks.json`), [서브에이전트를 여는](#서브에이전트에게-메시지-보내기) 모듈(`hooks/open-subagent.js`)이 있어요. 사용자 `~/.claude` 설정은 고치지 않아요. 스킬 안에서는 읽기 명령(`cozzle guide`, `status`, `tab list`, `tab read`, `browser snapshot`, `text`, `info`, `tabs`, `screenshot`, `console`, `network`, `git status`, `git log`, `agents`, `agent config`, `settings`), `cozzle notify`, `cozzle browser press`(`Enter`, `Meta+A` 같은 키와 단축키)만 권한을 묻지 않아요. `press Enter`는 포커스된 양식을 제출할 수 있어요. 명령·스크립트를 돌리거나 페이지 요소를 고르거나 로그인하는 명령은 사용자 권한 설정대로 물어요. Codex는 **설정 → 에이전트 → Codex 스킬 → 설치**를 누르면 같은 스킬을 `~/.codex/skills/cozzle`(`CODEX_HOME`이 있으면 그 아래)에 넣어요. cozzle이 만들어 `.cozzle-managed` 파일로 표시한 폴더만 고쳐요.

cozzle 안내는 레포의 [`src/agent_guide.md`](https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md)와 같아요. 터미널에서 `cozzle guide`로 볼 수 있어요. 주요 내용:[^agent-guide]

- `browser snapshot` 끝에 다음에 쓸 길이 붙어요: 그 페이지의 WebMCP 도구(`pageTools`)와 이 사이트에 저장한 로그인(`savedLogin`).

- 웹 화면 확인은 별도 브라우저를 띄우지 말고 cozzle 브라우저 탭을 쓸 것
- 탭을 늘리지 말고, 같은 용도면 같은 `--name`으로 다시 쓸 것
- 사용자가 지금 봐야 하는 화면은 `--split`으로 옆 칸에 보일 것. 로그·빌드처럼 안 봐도 되는 것은 탭만 만들 것
- 개발 서버·빌드는 `cozzle tab new terminal --name 이름 --run 명령`으로 따로 띄울 것. 로그는 `tab read`로 볼 것
- 화면에 보이는 것을 설명할 때는 부탁하지 않아도 페이지에 상자와 이름표를 그려 짚을 것
- 파일 위치는 글로 적지 말고 `cozzle open <파일> --line N`으로 열어 보여 줄 것
- 로그인이 필요하면 비밀번호를 묻지 말고 사용자에게 cozzle 브라우저에서 로그인해 달라고 부탁할 것
- 사용자가 보고 있는 브라우저 탭을 함부로 닫거나 다른 주소로 옮기지 말 것

## 서브에이전트

Claude Code가 Agent(Task) 도구로 띄운 서브에이전트, Codex가 `spawn_agent`로 띄운 하위 에이전트, Gemini CLI·Qwen Code·GitHub Copilot CLI·OpenCode의 서브에이전트는 왼쪽 사이드바에서 그 터미널 탭 아래에 목록으로 보여요. 에이전트 팀의 팀원도 [cozzle 탭](#cozzle-탭의-팀원)에서 돌든 tmux 창에서 돌든 같은 목록에 나와요.[^subagents]

- 줄마다 이름(Agent 도구의 `description`, 팀원 이름, Codex는 에이전트 별명이나 없으면 맡긴 일의 첫 줄)이 상태 표시(아래 표) 뒤에 나와요. 상태를 글로 따로 적지 않아 이름이 넓게 보여요. 줄에 올리면 종류(Agent 도구의 에이전트 종류나 Codex 역할), 상태의 뜻, 걸린 시간과 끝난 지 얼마나 됐는지가 보여요.
- 서브에이전트가 띄운 서브에이전트는 부모 바로 아래에 단계마다 한 칸씩(3단계까지) 들여 나와요. 부모가 끝나 목록에서 빠지면 자식은 그만큼 왼쪽으로 와요. 목록에는 작업 중이거나 답을 기다리는 것, 나머지는 마지막 활동 뒤 5분 동안, 그리고 기록 탭이 열린 것이 남아요.
- 상태는 그렇다고 적힌 기록으로만 정해요. 기록이 조용하다고 끝난 것으로 보지 않아요.

| 상태 | 표시 | 언제 |
|---|---|---|
| **작업 중** | 도는 파란 고리(탭의 **작업 중**과 같음) | 끝 기록이 아직 없어요. 그 서브에이전트를 가진 탭의 에이전트 프로세스가 살아 있어요. 그리고 정말 일하고 있어요. 앞에서 도는 서브에이전트는 탭의 차례가 진행 중일 때 일해요. 뒤에서 도는 서브에이전트(서브에이전트가 띄운 것, Codex 하위 에이전트 포함)는 탭의 차례와 상관없어요. 최근 10분 안에 기록을 썼거나, 자기 명령이나 백그라운드 일을 기다리는 중이면 몇 시간이 걸려도 **작업 중**이에요. |
| **입력 대기** | 노란 손 | 작업 중인 서브에이전트의 권한 요청이나 질문이 답을 기다려요. |
| **완료** | 회색 체크 | 끝 표시가 있어요(설명 파일의 끝 표시, `SubagentStop` 훅, 기록 끝의 `SubagentStop` 훅 줄이나 끝난 응답). 띄운 백그라운드 셸·에이전트·모니터도 모두 알림을 보냈어요. Codex는 차례가 끝났을 때예요. |
| **실패** | 빨간 원 안 ×표 | 기록이 API 오류(사용 한도 등)로 끝났어요. Codex는 차례 안에 오류가 났을 때예요. |
| **취소됨** | 회색 금지 표시 | 기록이 중단(`Esc`)으로 끝났거나 작업 목록에서 멈췄어요. Codex는 차례가 끊겼을 때예요. |
| **알 수 없음** | 회색 물음표 | 끝 기록이 없어요. 위 기준으로 일하고 있지도 않아요. 아래 네 가지 가운데 하나예요.<br>• 돌리던 프로세스가 없음(꺼졌거나, 새 프로세스가 세션을 이어 엶)<br>• 앞에서 도는 서브에이전트: 탭의 차례가 끝남<br>• 나머지 서브에이전트: 10분 넘게 조용함. 기다리는 자기 일도 없음. 탭의 차례가 진행 중이어도 같음<br>• Claude Code 서브에이전트가 모델의 답을 기다리다 끊김. 띄운 쪽이 답을 받는 동안 그 요청에만 30분 넘게 답이 없으면 이렇게 봐요<br>시간은 마지막 기록에서 멈춰요. 그 기록에서 5분이 지나면 사이드바에서 사라져요. |

- 기록의 마지막 차례보다 먼저 적힌 끝 표시는 같은 서브에이전트의 앞선 실행 것이에요. 일을 더 받으면 다시 작업 중이 돼요. Codex 하위 에이전트도 새 차례가 시작되면 다시 작업 중이에요.
- 목록 머리 줄을 누르면 목록이 접히거나 펼쳐져요. 머리 줄에 개수와 작업 중인 수가 보여요.
- 일하고 있는 Claude Code 서브에이전트를 누르면 그 에이전트의 터미널에서 열려요. 거기서 [메시지를 보낼](#서브에이전트에게-메시지-보내기) 수 있어요.
- 다른 줄을 누르면 기록이나 tmux 창이 리더 칸 옆 칸에 보여요. 처음 것은 리더 오른쪽에 열려요. 같은 리더의 다른 서브에이전트·팀원이 이미 칸을 갖고 있으면 그 칸 아래에 쌓여요. 이미 보이는 것을 누르면 그 칸으로 가요.
- 줄을 오른쪽 클릭하면 **기록 보기**가, 기록 탭이 열려 있으면 **기록 탭 닫기**가 나와요.

### 서브에이전트에게 메시지 보내기

일하고 있는 Claude Code 서브에이전트에게 메시지를 보낼 수 있어요. 대화는 그것을 띄운 에이전트의 터미널에서 열려요.

1. 사이드바에서 서브에이전트 줄을 누르세요. 에이전트의 터미널에서 바로 열려요. 입력칸 위에 이름이 보여요.
2. 메시지를 쓰세요. Enter를 누르면 이 서브에이전트에게 가요.
3. 돌아가려면 ↑나 ↓로 목록에서 **main**을 고르세요. 그다음 Enter를 누르세요.

다른 서브에이전트가 띄운 것도 바로 열려요. 목록에서 가려진 것도 열려요. 이름이 같은 둘 가운데 하나를 눌러도 그것이 열려요.

터미널에서 열 수 없으면 실시간 [기록](#서브에이전트-보기)이 터미널 옆에 열려요. 할 일은 한 줄로 알려요.

| 안내 | 이유 | 할 일 |
|---|---|---|
| **기록을 열었어요. 서브에이전트에게 쓰려면 쓰던 메시지를 보내거나 지운 뒤 다시 누르세요** | 보내지 않은 글이 다음 Enter에 서브에이전트에게 가요 | 글을 보내거나 지워요. 그다음 줄을 다시 눌러요 |
| **기록을 열었어요. 메시지를 보내려면 요청에 먼저 답한 뒤 다시 누르세요** | 권한 요청이나 질문이 답을 기다려요 | 요청에 답해요. 그다음 줄을 다시 눌러요 |
| **터미널에서 열리지 않아 기록을 열었어요. 메시지를 보내려면 입력칸에서 ↓로 고른 뒤 Enter를 누르세요** | 아래 경우 가운데 하나예요 | ↓로 서브에이전트를 고른 뒤 Enter를 눌러요 |

마지막 안내는 이럴 때 나와요.

- Claude Code가 2.1.333보다 옛 버전
- cozzle 플러그인 없이 켠 세션. cozzle을 업데이트하기 전에 켰거나, `command claude`로 켰거나, 컨테이너 안에서 켠 경우예요
- Claude Code의 모드(mod)가 꺼져 있음(`disableAllHooks`, `--safe-mode`, 조직 설정)
- 다른 서브에이전트가 열려 있거나 목록의 줄이 골라져 있음. 동시에 세션에 [아티팩트](https://code.claude.com/docs/en/artifacts)가 있거나, 대화에서 커서를 움직이는 중(`Shift+←`)
- `keybindings.json`에서 Ctrl+^나 Ctrl+]를 씀. cozzle이 서브에이전트를 열 때 누르는 키예요
- 누른 바로 뒤에 터미널에서 키를 누름. 또는 Claude Code가 답하지 않음. cozzle은 길면 3초 동안 시도해요

cozzle은 Ctrl+^와 Ctrl+]만 눌러요. 화살표 키와 Enter는 누르지 않아요. 두 키는 권한 요청과 질문에서 아무 일도 하지 않아요. 그래서 줄을 눌러도 요청에 답하는 일은 없어요. 다른 플러그인에 Ctrl+] 버튼(`app:openArtifact`)이 있으면 Claude Code가 그 버튼을 누를 수 있어요.

- 목록에서 `x`를 누르면 고른 서브에이전트가 멈춰요. 서브에이전트를 연 동안에는 Esc로도 멈출 수 있어요.
- 바로 이어서 다른 줄을 누르면 마지막에 누른 것이 열려요.
- 길면 몇 초 동안 `cozzle tab send`는 그 터미널에 입력하지 못해요.
- 끝난 서브에이전트, 워크플로가 띄운 것, Codex 같은 다른 에이전트의 것은 [기록](#서브에이전트-보기)이 열려요.
- Claude Code 2.1.295부터 2.1.358까지 확인했어요. 한 번 눌러 열기는 2.1.339와 2.1.358에서 확인했어요.[^subagents]

### 서브에이전트 보기

보기 탭은 서브에이전트의 기록을 에이전트 옆에 보여 줘요. 줄을 오른쪽 클릭한 뒤 **기록 보기**를 고르세요. 끝난 서브에이전트와 Claude Code가 아닌 에이전트의 서브에이전트는 줄을 누르면 열려요. 기록은 Claude Code 화면처럼 터미널 글꼴과 색으로 그려요.

- `>`는 요청, `⏺`는 답과 `Bash(cargo test)` 같은 도구 호출, `⎿`는 도구 결과의 앞 3줄이에요. 나머지는 `… +N줄`로 줄여요. 실패한 결과는 빨간색이에요.
- 새 줄은 적히는 대로 나타나요(보이는 탭은 0.4초마다 기록을 다시 읽어요). 맨 아래를 보고 있을 때만 기록 끝을 따라 내려가요. 위로 올리면 따라가기를 멈춰요. **맨 아래로**를 누르면 다시 따라가요. 긴 실행은 마지막 400단계만 보여요.
- 머리 줄에는 설명(길면 …으로 자름), 에이전트 종류, 상태와 **보기 전용** 배지가 있어요. 이 탭은 기록만 보여 줘요. 일하고 있는 Claude Code 서브에이전트에게 글을 쓰려면 [줄을 누르세요](#서브에이전트에게-메시지-보내기). 글은 골라서 복사할 수 있어요.
- 기록에 줄이 생기기 전에는 설명과 **아직 기록이 없어요**를 보여요. 기록 파일이 아예 없으면 **기록 파일이 없어요 · 세션 기록 저장이 꺼져 있으면 생기지 않아요**라고 적어요.
- 서브에이전트가 완료되면 마지막 줄에 **완료 · 걸린 시간**이 나와요. 끝나면(완료·실패·취소) 탭은 그대로 남아요. 기록은 더 읽지 않아요.
- 서브에이전트 보기 탭은 cozzle을 다시 켜면 되살아나지 않아요.
- 보기 탭은 기록 파일만 읽어요. 보기 탭을 닫아도 서브에이전트는 계속 돌아가요.

### cozzle 탭의 팀원

진짜 tmux 밖의 cozzle 터미널은 프로그램에게 tmux 안이라고 알려요(`TMUX=cozzle,…`, `TMUX_PANE=%<탭>`). 그래서 Claude Code 에이전트 팀(`teammateMode`가 `auto`나 `tmux`)은 팀원을 tmux 창 대신 터미널 탭으로 열어요. cozzle 명령 폴더의 `tmux`는 Claude Code가 쓰는 칸 명령만 맡아요(`split-window`, `respawn-pane`, `send-keys`, `select-pane -T`, `kill-pane`, `display-message`, `list-panes`). 레이아웃·색 명령은 아무 일 없이 성공으로 끝나요. 직접 치는 `tmux`, `tmux attach` 같은 나머지는 진짜 tmux로 넘겨요.

- 팀원 탭은 리더 칸 옆 칸에 열려요. 같은 리더의 다음 팀원은 그 아래에 쌓여요. 입력하던 칸은 그대로예요. 탭을 누르면 입력할 수 있어요.
- 사이드바에서 팀원은 따로 탭 줄을 차지하지 않아요. 리더 탭 아래 목록에 한 줄로 나와요. 팀원이 띄운 서브에이전트는 그 아래에 들여 나와요.
- 팀원 탭은 세션에 저장하지 않아요. 리더 탭을 닫으면 함께 닫혀요. 이 길로는 팀원 탭만 바꾸거나 닫을 수 있어요.
- `TMUX`를 본 프로그램은 알림·제목·클립보드를 tmux 통과 묶음으로 싸서 보내요. 터미널 호스트가 묶음을 풀어요. 그래서 그대로 동작해요. 24비트 색도 그대로예요(`CLAUDE_CODE_TMUX_TRUECOLOR=1`).

이름 앞의 표시로 상태를 알 수 있어요.

| 상태 | 표시 | 언제 |
|---|---|---|
| **작업 중** | 파란색으로 도는 고리 | 일하고 있거나, 팀원이 띄운 서브에이전트가 아직 일할 때 |
| **작업 중**(차례 끝남) | 회색 시계 | 차례가 끝난 뒤에도 팀원이 띄운 백그라운드 명령이나 서브에이전트가 돌 때 |
| **입력 대기** | 노란 손 | 사용자의 답을 기다릴 때 |
| **완료** | 회색 체크 | 일을 마친 뒤 새 지시를 기다리거나, Claude Code가 끝났을 때 |
| **실패** | 빨간 원 안의 엑스 | 사용량 제한 같은 오류로 멈췄을 때 |
| **알 수 없음** | 회색 물음표 | 막 시작했거나, 아직 일하는지 cozzle이 알 수 없을 때 |

| 할 일 | 방법 |
|---|---|
| 팀원의 터미널 보기 | 팀원 줄을 누르거나 다음·이전 탭 단축키로 옮겨 가요. 사이드바에 보이는 순서대로 가요 |
| 다른 칸으로 옮기기 | 팀원 줄을 그 칸으로 끌어요 |
| 이름 바꾸기, 닫기, 탭 ID 복사 | 팀원 줄을 오른쪽 클릭해요. 탭 메뉴가 그대로 나와요 |
| 줄 숨기기 | 목록 머리 줄을 눌러요. 팀원은 계속 돌아가요. 답을 기다리는 팀원이 있으면 머리 줄에 손 표시가, 읽지 않은 알림이 있으면 그 수가 보여요 |
| 끝난 팀원 모두 닫기 | 목록 머리 줄 오른쪽 끝의 목록 버튼을 눌러요. **완료**인 팀원이 있을 때만 보여요 |

버튼을 눌러도 다시 묻지 않아요. 끝난 팀원에는 돌고 있는 작업이 없기 때문이에요. cozzle은 탭을 닫기 바로 전에 상태를 다시 읽어요. 그래서 방금 새 지시를 받은 팀원은 닫히지 않아요. 실패한 팀원도 닫지 않아요. 에이전트는 `cozzle tab close-finished <리더 탭 ID>`로 똑같이 할 수 있어요.

### Claude Code의 그림

Claude Code가 전체 화면 대화에 그리는 작은 그림을 cozzle 터미널에서 볼 수 있어요(2.1.358에서 확인).

| Claude Code가 가진 것 | 화면에 보이는 것 |
|---|---|
| 내가 붙인 그림 | 작은 그림(2.1.353부터) |
| 읽은 그림 파일 | 작은 그림(2.1.353부터). 한 번에 여러 장을 읽으면 세 장까지 |
| 모드(Claude Code 화면에 기능을 더하는 플러그인)의 `Image` | 그림 |
| 답변 속 그림이나 경로 | 경로 글자. [마우스를 올려 두면](Terminal-ko.md#경로로-이미지-미리-보기) 그림이 보여요 |

작은 그림을 누르면 커져요. 다시 누르면 작아져요. 작은 그림을 끄려면 셸 시작 파일에 `export CLAUDE_CODE_IMAGE_THUMBNAILS=0`을 넣으세요. 새 터미널에서 Claude Code를 켜면 적용돼요.

- Claude Code는 계정과 터미널에 따라 그림을 그리지 않기도 해요. 그래서 cozzle이 대화용으로 `CLAUDE_CODE_IMAGE_THUMBNAILS=1`, 모드용으로 `CLAUDE_CODE_FORCE_TERMINAL_IMAGES=1`을 넣어요. 셸 시작 파일에서 직접 정한 값은 그대로 둬요. cozzle 터미널에서 진짜 tmux를 켜면 두 변수를 지워요. GNU screen 안에서는 Claude Code를 켜기 전에 두 변수를 지우세요.
- 그림의 줄 사이에 가는 선이 보일 수 있어요.
- 앱을 다시 켜도 그림이 돌아와요. 빈 그림이 있으면 Claude Code에서 `Ctrl+L`을 눌러 화면을 다시 그리세요.

### tmux 창의 팀원

에이전트 팀을 켠 뒤 `teammateMode`를 `tmux`로(tmux 안이면 `auto`로도) 두면 팀원마다 tmux 창에서 온전한 Claude Code 세션이 돌아가요. 이 줄을 누르면 그 창에 `tmux attach`로 붙는 터미널 탭이 열려요. 팀원의 실제 터미널이라 입력도 할 수 있어요.

- 리더가 cozzle 터미널처럼 tmux 밖에서 돌면 Claude Code는 창을 자기 tmux 서버 `claude-swarm-<리더 pid>`에 둬요. cozzle은 `tmux -L claude-swarm-<pid> attach-session -t <창>`으로 붙은 뒤 그 창을 골라요.
- 창이 사용자 tmux 서버에 있으면 사용자 세션을 바꾸지 않게 읽기 전용(`-r`)으로 붙어요.
- tmux 기본 키(`Ctrl-b d`)로 떼거나 탭을 닫으면 돼요. 팀원은 계속 돌아가요.

cozzle은 서브에이전트 기록을 `<설정 폴더>/projects/<폴더>/<세션>/subagents/` 아래에서, 팀원 창은 `<설정 폴더>/teams/session-<세션 번호 앞 8자>/config.json`에서 읽어요. 설정 폴더는 `CLAUDE_CONFIG_DIR`을 따라요. 없으면 `~/.claude`예요. 보기 탭은 `<설정 폴더>/projects` 안 `subagents` 폴더의 `agent-*.jsonl`과 `<Codex 폴더>/sessions` 아래 Codex `rollout-*.jsonl`, 아래 표에 있는 다른 에이전트의 기록만 읽어요. `..`가 든 경로나 그 폴더 밖으로 나가는 링크는 읽지 않아요.

| 에이전트 | 서브에이전트 기록 | 끝난 것으로 보는 때 |
|---|---|---|
| Gemini CLI | `~/.gemini/tmp/<프로젝트>/chats/<세션>/<id>.jsonl` | `complete_task` 호출이 성공했을 때 |
| Qwen Code | `~/.qwen/projects/<폴더>/subagents/<세션>/agent-<id>.jsonl`과 `.meta.json` | `.meta.json`의 `status`가 끝을 알릴 때 |
| GitHub Copilot CLI | `~/.copilot/session-state/<세션>/events.jsonl`에서 `agentId`가 있는 이벤트 | `subagent.completed`나 `subagent.failed` 이벤트가 있을 때 |
| OpenCode | `~/.local/share/opencode/opencode.db`에서 부모가 있는 세션(`sqlite3`로 읽어요) | 마지막 응답에 끝난 이유나 오류가 있을 때 |

이 네 에이전트의 세션은 [훅](#에이전트별-지원-수준)이 알려 줘요. 그래서 목록은 세션의 첫 훅 이벤트부터 보여요. 2026년 12월에 Gemini CLI 0.73.0, Qwen Code 0.30.2, GitHub Copilot CLI 1.0.127, OpenCode 1.19.6으로 확인했어요. Gemini CLI는 서브에이전트 이름을 남기지 않아요. 그래서 줄에는 맡긴 일이 보여요.

탭의 Claude Code 세션은 이 순서로 찾아요.

1. Claude Code가 프로세스마다 남기는 세션 파일
2. cozzle 훅 기록
3. 실행 인자의 `--resume`·`--session-id`
4. 셋 다 없으면(cozzle 0.5.0 전에 띄운 Claude Code 등) 그 폴더의 세션 기록. 그 프로세스가 시작한 뒤, 같은 폴더의 다른 Claude Code가 시작하기 전에 처음 쓰인 기록이에요. 그런 기록이 꼭 하나일 때만 골라요. 다른 프로세스가 쓰는 기록은 고르지 않아요. 아니면 서브에이전트를 보이지 않아요. 다른 탭의 것을 잘못 보이지 않으려는 거예요.

여러 터미널에서 같은 `--resume` 번호로 열면 도는 Claude Code 여럿이 같은 세션을 가리켜요. 이때는 가장 늦게 시작한 것만 그 세션을 가져요. 서브에이전트, 상태, **마침**, 알림, AI 편집, 컨텍스트 사용량은 그 탭에만 나와요. 알림을 누르면 그 알림을 보낸 프로세스의 탭으로 가요. 다시 켤 때도 한 탭만 그 세션을 이어 열어요.

Codex는 Codex 프로세스가 열어 둔 파일로 탭의 세션 기록을 찾아요. 하위 에이전트의 기록은 `$CODEX_HOME/sessions`(기본 `~/.codex/sessions`)에서 찾아요. 첫 줄의 `parent_thread_id`가 그 세션(이나 그 하위 에이전트)인 기록이에요. 하위 에이전트마다 기록이 따로 있어요. Codex가 이 기록 앞에 부모의 대화를 복사해 두면, 보기 탭은 복사된 부분을 빼고 보여요. Codex가 맡긴 일을 암호화해 적으면 요청 줄 없이 하위 에이전트의 첫 작업부터 보여요.

에이전트는 같은 목록을 `cozzle agents`로 읽어요.

## 백그라운드 세션 보기

macOS와 Linux에서 백그라운드로 보낸 Claude Code 세션을 지켜볼 수 있어요. `/background`, `←`, `claude --bg`로 세션을 보내면 사이드바에 줄이 생겨요. 세션 폴더가 든 워크스페이스의 탭 아래에서 볼 수 있어요. 세션을 열지 않아도 상태가 보여요.

| 아이콘 | 상태 | 줄이 남는 동안 |
|---|---|---|
| 도는 표시 | 작업 중 | 끝날 때까지 |
| 손 | 입력 대기 | 답할 때까지 |
| 체크 | 완료 | Claude Code가 프로세스를 남겨 두는 동안. 마지막 차례 뒤 한 시간쯤 |
| 오류 | 실패 | 열거나 멈출 때까지. 프로세스가 없으면 시작한 지 48시간까지 |

- 줄을 누르면 `claude attach`를 실행하는 터미널 탭에서 세션이 열려요. 이미 보여 주는 탭이 있으면 하나 더 만들지 않아요. 탭이 열려 있는 동안에는 탭이 줄을 대신해요.
- 탭을 닫아도 세션은 계속 돌아요. 줄도 다시 나타나요.
- 일을 끝내려면 줄을 오른쪽 클릭한 뒤 **세션 멈추기**를 고르세요. cozzle이 한 번 물어요. 대화는 남아요. `claude attach <id>`로 이어 갈 수 있어요.
- 탭으로 열지 않은 세션이 나를 기다리거나, 끝나거나, 실패하면 알림이 와요. **설정**의 탭 알림 스위치를 그대로 따라요.
- 권한 요청과 질문에는 그 탭에서 답하세요. cozzle 카드는 나오지 않아요.
- 세션이 일하거나 나를 기다리는 동안에는 에이전트가 그 [worktree](Workspaces-and-Tabs-ko.md#에이전트마다-worktree)를 지우지 못해요.

세션은 Claude Code가 직접 돌려요. 그래서 cozzle을 끄거나 다시 켜도 남아요. 컴퓨터를 끄면 Claude Code가 세션을 멈춰요. 멈춘 세션은 실패로 표시해요. 그 세션을 열면 이어 갈 수 있어요.

cozzle은 Claude Code가 지원하는 방법인 `claude agents --json --all`로 목록을 읽어요. 한 번에 0.05초쯤 걸려요. 세션 파일이 바뀌었을 때만 불러요. 간격은 창이 앞에 있으면 10초, 뒤에 있으면 30초보다 짧지 않아요. 바뀐 것이 없으면 프로세스가 남아 있는 세션만 5분마다 확인해요. 창이 앞에 있을 때만 해요. 백그라운드 세션을 쓴 적이 없으면 Claude Code를 부르지 않아요.

Windows에서는 쓸 수 없어요. cozzle은 Windows에서 터미널 앞에 어떤 프로그램이 있는지 볼 수 없어요. 그래서 세션을 보여 주는 탭을 가려내지 못해요.

다음 때에는 줄이 나오지 않아요.

- 세션 폴더가 열어 둔 워크스페이스에 없을 때. `cozzle background`로는 볼 수 있어요.
- Claude Code 버전에 `claude agents --json --all`이 없을 때
- 에이전트 보기를 껐을 때. cozzle을 켜 둔 채 끄면 15분쯤 뒤에 줄이 사라져요.

## 에이전트 구성 보기

오른쪽 패널 [에이전트 구역](Side-Panels-ko.md#에이전트)에는 컴퓨터나 프로젝트에서 찾은 에이전트가 모두 나와요. 에이전트마다 이 워크스페이스에서 읽는 지침, 규칙, 스킬, 명령, 서브에이전트, MCP 서버, 훅·설정을 항목별로 볼 수 있어요. Claude Code에는 [Claude Code가 읽는](Side-Panels-ko.md#구성) `AGENTS.md`도 나와요. 에이전트는 `cozzle agent config`로 전체 목록을 읽어요. 사용자에게 이 구역을 열어 줄 때는 `cozzle panel agent`를 써요.[^agent-config]

## 모든 에이전트에 규칙 주기

**설정 → 에이전트 → 에이전트 규칙**에 규칙을 한 번 적으면 cozzle에서 시작하는 모든 에이전트가 그 규칙을 받아요. "작업은 서브에이전트에 맡기기", "문서는 `docs/`에 모으기"처럼 일하는 방식을 적어 두세요. 코드 저장소가 아닌 폴더에서도 돼요.

| 칸 | 적용 범위 |
|---|---|
| 모든 워크스페이스 | cozzle이 시작하는 모든 에이전트 |
| 이 워크스페이스 | 지금 보는 워크스페이스에서 시작하는 에이전트. 모든 워크스페이스 규칙 뒤에 붙어요. 그래서 둘이 다르면 이쪽이 이겨요 |

- cozzle은 Claude Code, Codex, Qwen Code, Goose를 시작할 때 자기 안내와 같은 길로 규칙을 넣어요(`<user_rules>`). 다른 에이전트는 받지 않아요.
- 바꾼 규칙은 다음에 시작하는 에이전트부터 받아요. 이미 돌고 있는 세션은 그대로예요.
- 칸마다 4,000자까지 적을 수 있어요. 빈 칸은 아무것도 넣지 않아요.
- 규칙은 내 `~/.config/cozzle/settings.json`(`agentRules`, `workspaceAgentRules`)에만 저장돼요. 프로젝트의 `.cozzle/settings.json`은 규칙을 정할 수 없어요. 그래서 저장소가 내 에이전트에 지시를 넣지 못해요.
- 에이전트는 `cozzle agent rules`로 규칙을 읽어요. 에이전트가 규칙을 바꾸려 하면(`cozzle agent rules set`) cozzle이 바뀌기 전과 후의 글을 보여 준 뒤 내 답을 기다려요. [Cozzle CLI](Cozzle-CLI-ko.md)를 보세요.

## 권한 확인 없이 실행

[설정](Settings-ko.md#에이전트) → 에이전트 → **권한 확인 없이 실행**. 기본값은 **꺼짐**이에요. `~/.config/cozzle/settings.json`에 이미 `"bypassPermissions": true`가 있으면 그대로 따라요.

켜져 있으면 에이전트가 파일 수정·명령 실행마다 묻지 않아요. Codex는 샌드박스도 꺼요. 터미널에서 `claude`나 `codex`를 직접 입력할 때만 붙어요. 에이전트가 자기 셸 도구로 돌린 `claude -p`·`codex exec`나 입력·출력이 파이프인 명령은 권한 확인과 샌드박스를 그대로 둬요. cozzle은 에이전트를 띄울 때마다 설정을 읽어요. 그래서 바꾼 값은 이미 열린 터미널에서도 다음 실행부터 적용돼요. 직접 준 권한 옵션이 늘 이겨요. 워크스페이스 설정 파일은 이 항목을 끄기만 할 수 있어요.

## 그 모드에서는 cozzle 카드 건너뛰기

[설정](Settings-ko.md#에이전트) → 에이전트 → **권한 확인 없이 도는 에이전트는 바로 허용**. 기본값은 **켜짐**이에요.

권한 확인 없이 도는 에이전트는 자기 셸로 `git push`나 파일 삭제를 이미 할 수 있어요. 그래서 같은 일을 cozzle에 요청하면 요청 카드 없이 바로 허용해요. 허용한 일은 알림에 남아요.

| 바로 허용 | 계속 물음 |
|---|---|
| `cozzle git`, `pr`, `files`, `media`, `worktree take/merge/remove`, `checkpoint restore`, `language install/retry` | 설정, 브라우저 데이터·세션, 저장된 로그인·패스키, 확장 프로그램, 브라우저 엔진, 알림, 업데이트, 다른 탭에 입력, `debug eval/watch/break`, 컨테이너 탭, `language trust/local` |

Claude Code는 그 모드에서도 몇몇 도구는 물어요. 뜻을 확실히 읽지 못한 Bash 명령이 그 예예요. cozzle은 이런 요청에 바로 **허용**으로 답해요. 카드도 운영체제 알림도 뜨지 않아요. 알림에는 탭과 도구마다 항목 하나만 둬요. 그 항목에 최근 요청 다섯 개가 보여요. [감사 기록](For-Organizations-ko.md#감사-기록)에는 하나하나 남아요. 아래 요청은 계속 내 답을 기다려요. 카드에는 **작업 폴더 밖의 파일을 지울 수 있어 물어봐요**처럼 까닭이 한 줄로 나와요. 질문과 계획에는 이 줄이 없어요.

| 요청 | 이유 |
|---|---|
| 질문, 계획 승인, MCP 서버의 도구 | 내가 골라야 하거나, Claude Code가 내 답만 받아요 |
| 너무 길어서 cozzle에 다 오지 못한 요청 | 전체를 볼 수 없어요 |
| PowerShell 명령 | PowerShell은 삭제 명령의 이름이 달라요. cozzle은 그 이름을 찾지 않아요 |
| 삭제(`rm`, `rmdir`, `unlink`, `git clean`, `-delete`)가 적힌 셸 명령. 따옴표 안에 있어도 해당해요. [작업 폴더 안의 `rm`과 `rmdir`](#작업-폴더-안-삭제)은 빼요. Windows에서는 그런 명령도 물어요. `cmd`, `powershell`, `pwsh`가 적힌 명령도 물어요 | Claude Code는 그 모드에서 삭제를 보통 묻지 않아요. 그래도 묻는 삭제는 루트, 홈, 최상위 폴더, 작업 폴더를 통째로 지울 수 있어요. cozzle은 명령의 글만 봐요. 실수를 막는 장치예요. 보안 경계는 아니에요 |
| `PreToolUse` 훅이 물어보라고 한 모든 도구(`permissionDecision`이 `ask`) | 나나 플러그인, 조직이 내 답을 받으려고 건 훅이에요 |
| 세션 설정 가운데 하나라도 `permissions.ask` 규칙이 있거나 `permissions.blockReadsOutsideWorkingDirectories`, `isolatePeerMachines`를 켰을 때의 모든 도구 | 이 설정을 쓰면 Claude Code가 어느 모드에서나 물어요 |
| [컨테이너](Agent-Containers-ko.md) 안 에이전트의 모든 도구 | 컨테이너 밖에서는 모드를 확인할 수 없어요 |
| 같은 터미널에서 도는 다른 에이전트나 다른 세션의 모든 도구 | cozzle은 맨 앞 에이전트만 확인해요 |

cozzle은 명령이나 요청을 보낸 터미널 앞에 있는 에이전트의 모드를 직접 확인해요. 명령이나 요청이 스스로 적은 모드만으로 카드를 건너뛰지는 않아요.

| 에이전트 | 권한 확인 없이 도는 것으로 보는 때 |
|---|---|
| Claude Code | 둘을 모두 채울 때. ① `--permission-mode bypassPermissions`나 `--dangerously-skip-permissions`로 시작함 ② 세션 기록의 마지막 권한 방식이 `bypassPermissions`임. 그 기록을 읽지 못하거나 기록에 권한 방식이 없으면 카드가 떠요. 메시지 입력칸 아래 줄이나 Claude Code의 훅이 다른 방식을 알리면 그때부터 카드가 떠요. Shift+Tab을 누른 뒤에도 카드가 떠요. 권한 확인 없는 모드에서 다음 프롬프트를 보내면 다시 바로 허용해요. 이미 기다리던 요청도 마찬가지예요. `--allow-dangerously-skip-permissions`로 시작한 세션은 늘 카드가 떠요. 설정 어디서든 Bash 샌드박스(`sandbox.enabled`)를 켰거나, cozzle이 설정을 읽지 못한 세션도 카드가 떠요 |
| Codex | 세션 기록의 마지막 차례가 승인 없음, 샌드박스 없음(`danger-full-access`)일 때 |

Windows에서는 Claude Code의 `cozzle` 명령과, cozzle에 온 백그라운드 서브에이전트의 요청을 바로 허용해요. Claude Code 자신의 요청은 서브에이전트의 것도 [`claude` 셸 함수](#자동으로-붙는-것)로 시작했을 때만 cozzle에 와요. 명령 프롬프트, PowerShell, `bash.exe`로 정한 셸에는 그 함수가 없어요. 이때는 Claude Code가 터미널에서 물어요.

Windows에서는 어떤 프로그램이 터미널 앞에 있는지 cozzle이 알 수 없어요. 대신 명령이나 요청을 보낸 에이전트를 확인해요. 그래서 백그라운드로 보낸 Claude Code의 요청도 바로 허용해요.

아래는 Windows에서 늘 카드가 떠요.

| Windows에서 묻는 쪽 | 이유 |
|---|---|
| 터미널에 프롬프트를 띄우는 Claude Code(그 요청이 cozzle에 올 때) | Windows 콘솔 때문에 Claude Code가 프롬프트를 띄웠다고 cozzle에 알리지 못해요 |
| Codex | 거기서는 cozzle이 세션 기록을 찾지 못해요 |
| 다른 Claude Code나 Codex도 도는 터미널의 Claude Code | 어느 쪽이 앞에 있는지 cozzle이 알 수 없어요 |
| Git Bash에서 npm의 스크립트로 시작한 Claude Code | 그 스크립트가 Claude Code와 터미널 사이의 연결을 끊어요 |
| `persistentTerminals`를 껐을 때의 모든 에이전트 | cozzle이 그 터미널의 셸을 알지 못해요 |

그 모드를 벗어나면(예: Claude Code에서 Shift+Tab) 다시 물어요. 워크스페이스 설정 파일은 이 항목을 끄기만 할 수 있어요. 조직은 **권한 확인 없이 실행**과 함께 이 항목도 꺼요([조직에서 쓰기](For-Organizations-ko.md)).

### 작업 폴더 안 삭제

macOS와 Linux에서는 작업 폴더 안의 `rm`과 `rmdir`을 바로 허용해요. 명령에 경로가 모두 그대로 적혀 있어야 해요. 그 경로가 모두 아래 폴더 안에 있어야 해요.

- 세션이 일하는 폴더
- `--add-dir`로 더한 폴더, 또는 내 `~/.claude/settings.json`의 `permissions.additionalDirectories`에 절대 경로로 적은 폴더
- 세션의 스크래치패드 폴더. 경로에 세션 ID가 있어야 해요. 나만 쓸 수 있는 폴더여야 해요

삭제 앞에는 `/`나 `./`로 시작하는 폴더로 가는 `cd`만 올 수 있어요. 뒤에는 다른 명령이 와도 돼요. 두 번째 삭제가 숨을 수 있는 명령은 안 돼요. 변수, `$(…)`, 백틱, `~`, `eval`, `source`, `.`을 쓴 명령이 그래요. 명령 이름에 패턴이 있어도 그래요. `$?`는 써도 돼요. 그 밖의 삭제는 카드가 떠요.

| 명령 | 결과 |
|---|---|
| `rm -rf dist && npm run build` | 바로 허용해요 |
| `cd ./app && rm -rf .next` | 바로 허용해요 |
| `rm -f *.log`, `rmdir logs 2>/dev/null` | 바로 허용해요 |
| `rm -rf .`, 작업 폴더에서 `rm -rf *` | 카드가 떠요. 작업 폴더 전체를 지워요 |
| `rm -rf .git`, 또는 안에 `.git`이 있는 폴더 | 카드가 떠요 |
| `rm -rf ../other`, 또는 링크를 거쳐 밖으로 나가는 경로 | 카드가 떠요 |
| `find … -delete`, `git clean`, `unlink` | 카드가 떠요 |
| 변수, `$(…)`, `~`, `{a,b}`, `xargs rm`, `sudo rm`, `bash -c '…'`, 반복문 | 카드가 떠요 |
| 삭제 앞에 다른 명령이 있을 때 | 카드가 떠요 |

## 작업 중 잠자기 막기

[설정](Settings-ko.md#에이전트) → 에이전트 → **작업 중 잠자기 막기**. 기본값은 켜짐이에요.

cozzle 터미널에서 Claude Code나 Codex가 일하는 동안 화면이 꺼지거나 컴퓨터가 잠들지 않게 해요. 차례가 끝난 뒤 남은 백그라운드 일(회색 시계)도 일로 쳐요. 끝나지 않는 개발 서버도 마찬가지예요. 답을 기다리는 에이전트는 일하는 것으로 치지 않아요. 백그라운드 세션은 탭에 열려 있을 때만 쳐요. 마지막 에이전트가 일을 멈추면 30초 뒤에 풀려요. 설정을 끄면 바로 풀려요.

종료할 때 **백그라운드에서 계속**을 고르면([터미널](Terminal-ko.md#다시-켜도-살아-있는-터미널)) 터미널 호스트가 이어 맡아요. 붙은 cozzle 앱이 없을 때 일하는 에이전트가 있으면 잠자기를 막아요. macOS는 `caffeinate -i -w <호스트 pid>`, Linux는 `systemd-inhibit --what=sleep`, Windows는 아래 표의 PowerShell 도우미를 돌려요. 시스템만 깨워 둬요. 화면은 꺼질 수 있어요.

| 운영체제 | 방법 |
|---|---|
| macOS | `caffeinate -dims` |
| Linux | `systemd-inhibit --what=idle:sleep`, cozzle이 끝나면 함께 끝남 |
| Windows | cozzle이 끝날 때까지 `SetThreadExecutionState`를 거는 PowerShell 도우미 |

## 작업이 끝나면 알림 받기

에이전트가 `cozzle notify "제목" "내용"`을 부르면 cozzle 알림 목록에 남아요. 운영체제 알림으로도 떠요. 에이전트 안내에는 이렇게 적혀 있어요.

- 완료와 확인 요청에만 보낼 것. 진행 상황마다 보내지 말 것
- 제목·내용은 사용자가 쓰는 언어(모르면 `cozzle settings get language`의 cozzle 화면 언어)로 쓸 것

Claude Code와 Codex가 직접 보내는 영어 알림은 cozzle이 아는 글이면 화면 언어로 바꿔 보여요. 끄는 법은 [알림](Side-Panels-ko.md#알림)에 있어요.[^notify]

## 권한과 질문에 앱에서 답하기

Claude Code가 권한·질문(`AskUserQuestion`)·계획 승인을 물으면 cozzle은 `PermissionRequest` 훅으로 바로 받아요. Claude Code 자신의 알림보다 6초쯤 빨라요. 그 터미널을 보고 있지 않으면 오른쪽 아래에 카드가 떠요.[^cli]

| 보이는 것 | 내용 |
|---|---|
| 카드 머리 | 물은 워크스페이스와 탭 |
| 권한 요청 | 도구가 받는 내용 모두. 명령 전체나, 파일과 바뀌는 내용이 나와요. 카드보다 길면 끝까지 내려 봐야 **허용**을 누를 수 있어요 |
| 질문 | 선택지를 설명과 함께 줄로 한 번만 보여요 |
| 여러 요청 | 오래된 것부터 하나씩 보여요. [알림](Side-Panels-ko.md#알림) 맨 위 **확인할 것**에도 나와요 |
| 운영체제 알림 | 도구와 명령·파일·호스트만 나와요. 파일 내용이나 다른 인자는 나오지 않아요. 버튼은 **거부**만 있어요. 알림을 누르면 cozzle이 열려요. 거기서 답하세요 |

- Claude Code가 권한 확인 없이 도는 동안에는 cozzle이 요청 대부분에 대신 답해요. 카드는 띄우지 않아요. 그래도 내 답을 기다리는 요청은 [그 모드에서는 cozzle 카드 건너뛰기](#그-모드에서는-cozzle-카드-건너뛰기)에 있어요.
  - 터미널에 프롬프트가 뜨는 요청이면 프롬프트가 뜬 뒤 1초쯤 지나 cozzle이 답을 쳐요.
  - Claude Code가 5초 안에 프롬프트를 알리지 않으면 카드가 떠요. Windows에서는 기다림 없이 바로 떠요. 2.1.295 전 버전은 프롬프트를 알리지 않아요.
  - 그 터미널의 다른 요청이 내 답을 기다리는 동안에는 5초를 세지 않아요. 보고 있는 터미널이 위로 스크롤되어 있거나 보내지 않은 글이 있을 때도 세지 않아요. 터미널을 맨 아래로 내리거나 글을 보내면 cozzle이 답해요. 위로 스크롤되어 있으면 카드가 알려 줘요.
- 카드에는 **허용**, **세션 동안 허용**(Claude Code가 규칙을 제안할 때), **거부**, 선택지 줄이 있어요. 여러 개 고르는 질문은 줄을 눌러 체크를 켜거나 꺼요. **제출**을 누르면 체크한 것을 보내요. 카드를 누른 뒤에는 키보드로도 답할 수 있어요.

  | 키 | 하는 일 |
  |---|---|
  | `1`–`9` | 선택지 고르기. 여러 개 고르는 질문이면 켜기·끄기 |
  | `↑` `↓` | 옮기기 |
  | `Space` | 켜기·끄기 |
  | `Enter` | 고르기나 제출 |

- cozzle은 그 터미널에 키를 0.15초 간격으로 하나씩 쳐서 답해요(`1`, `2`, `Esc`, 선택지 번호, 여러 개 고르기를 제출하는 `Tab`과 `Enter`). Claude Code는 자기 프롬프트가 떠 있는 동안 훅의 답을 무시하기 때문이에요.
- 여러 문항, 번호 없는 선택지(10개 이상), 같은 터미널에 더 오래된 프롬프트가 떠 있는 요청은 카드에서 답할 수 없어요. 카드에는 선택지와 **터미널로 이동**만 나와요.
- 계획은 두 가지로 허용할 수 있어요. 첫째 버튼을 누르면 Claude Code가 알아서 진행해요. 이 버튼에는 진행할 모드가 적혀 있어요. 모드는 세션을 시작한 방법에 따라 달라요. 둘째 버튼을 누르면 수정할 때마다 물어요.

  | 버튼 | Claude Code가 하는 일 | 보이는 때 |
  |---|---|---|
  | **허용하고 자동으로 진행** | 자동 모드로 진행해요 | 보통의 세션 |
  | **허용하고 권한 확인 없이 진행** | 권한을 묻지 않는 모드로 돌아가요 | 세션을 그 모드로 시작했을 때 |
  | **허용하고 파일 수정은 자동 승인** | 파일 수정은 묻지 않아요. 명령은 계속 물어요 | 자동 모드를 꺼 두었을 때 |
  | **허용하고 수정마다 확인** | 수정할 때마다 물어요 | 항상 |

- 계획을 허용하면 cozzle이 터미널에 뜬 선택지에서 번호를 찾아 쳐요. cozzle이 모르는 선택지에는 버튼이 없어요. 선택지를 읽지 못했거나 계획에 의견을 쓰기 시작했다면 **터미널로 이동**을 눌러 직접 고르세요.
- **터미널로 이동**은 물은 탭을 보여 줘요(필요하면 워크스페이스도 바꿔요). **×**(카드를 누른 뒤 `Esc`도 같음)는 카드만 숨겨요. 답하지는 않아요. Claude Code는 터미널에서 계속 기다려요. 요청은 **확인할 것**에 남아요.
- 이 카드와 업데이트 카드는 오른쪽 아래에 한 줄로 쌓여요(요청이 위). 서로 겹치지 않아요. 창이 낮으면 업데이트 카드는 요청에 답한 뒤에 나와요. Windows에서는 웹 페이지 자리에 카드가 뜨면 페이지가 숨어요. 그래서 열린 왼쪽 사이드바가 처음 너비보다 좁지 않으면 업데이트 카드는 그 사이드바 아래쪽에 나와요.
- 16,000자가 넘는 요청은 잘려서 와요. 그래서 카드에 **허용**이 없어요. 터미널에서 답하세요. 방금 올라온 카드도 잠깐 **허용**을 받지 않아요. 요청에 든 보이지 않는 글자와 긴 공백은 눈에 보이게 적어요. Claude Code가 규칙을 제안하면 **세션 동안 허용**이 무엇까지 허용하는지 카드에 나와요. 세션 뒤에도 남는 규칙은 저장하는 곳이 대괄호로 붙어요.
- 카드와 알림은 물은 탭에서 도는 에이전트(Claude Code, Codex 등)의 이름을 적어요. 알 수 없으면 **에이전트**라고 적어요. 에이전트가 `cozzle checkpoint restore`로 [체크포인트 되돌리기](Side-Panels-ko.md#체크포인트)를 청할 때도 같은 카드를 써요.
- 백그라운드로 도는 서브에이전트는 훅으로만 물어요. 터미널에는 프롬프트가 없어요. 키를 치면 입력칸에 들어가요. 그래서 cozzle은 이런 요청에 훅으로 답해요. 그 탭을 보고 있어도 카드가 떠요.
- 요청이 더는 기다리는 중이 아니면 카드는 바로 사라져요. 그 알림도 목록에서 사라져요. 사라진 요청의 훅이 아직 돌면 멈추라고 알려요. 카드가 사라지는 때는 이래요.
  - 터미널에서 답했거나 차례가 끝났을 때(그 도구의 다음 훅 이벤트, `Stop`, `StopFailure`, `Interrupt`, `UserPromptSubmit`, `SessionEnd`, 또는 OSC 7501로 더 기다리지 않는다고 알림)
  - 훅이 끝났거나 연결이 끊겼을 때
  - 탭을 닫았을 때
  - 훅이 8초 안에 다시 묻지 않을 때. 훅은 한 번에 최대 20초 기다린 뒤 같은 요청으로 다시 물어요
- 카드에서 답한 뒤 30초쯤 안에 같은 요청이 또 오면 새 카드를 띄우지 않아요.
- 답할 수 없는 동안에는 카드의 버튼이 꺼져요. 키도 치지 않아요. **터미널로 이동**은 언제나 쓸 수 있어요. 알림 버튼도 같은 검사를 거쳐요.

  | 버튼이 꺼지는 때 | 다시 켜지는 때 |
  |---|---|
  | 훅이 다시 묻기를 기다리는 사이. 프롬프트가 바뀌었을 수 있어요. 카드에 **터미널에서 답하세요**가 보여요 | 훅이 다시 물을 때 |
  | Claude Code가 프롬프트를 터미널에 띄우지 않았다고 알리는 동안(OSC 7501) | 프롬프트가 뜰 때 |
  | 입력칸에 보내지 않은 글이 있을 때. Claude Code 2.1.339부터는 이때 프롬프트가 답을 받지 않아요. 카드에 **입력칸에 보내지 않은 글이 있어요. 보내거나 지우면 답할 수 있어요(잠시 치우기: Ctrl+S)**가 보여요 | 글을 보내거나 지울 때. `Ctrl+S`로 잠시 치워 둬도 돼요 |
  | 보이는 터미널을 위로 스크롤해 두었을 때. 카드에 **터미널을 맨 아래로 내리면 답할 수 있어요**가 보여요 | 맨 아래로 내릴 때 |

- cozzle은 터미널 끝을 읽어 보내지 않은 글을 찾아요. 다 읽기 전에는 키를 치지 않아요.
- 지금 답할 수 있는 요청의 카드가 답할 수 없는 더 오래된 요청보다 먼저 보여요. 버튼이 꺼진 카드가 눌리는 카드를 가리지 않아요.
- cozzle이 꺼져 있거나 옛 판이거나 입력을 모르면 훅은 아무것도 찍지 않아요. 0으로 끝나요. 그러면 Claude Code가 그대로 물어요. `claude -p`와 SDK에서는 아무것도 하지 않아요.
- Qwen Code, GitHub Copilot CLI, OpenCode의 권한 요청도 같은 카드에 **허용**·**거부**로 떠요. cozzle은 키를 치는 대신 그 에이전트의 훅이 내는 결정으로 답해요([에이전트별 지원 수준](#에이전트별-지원-수준)).
  - Qwen Code와 GitHub Copilot CLI는 훅이 끝나야 자기 확인 창을 띄워요. 그래서 그 탭을 보고 있어도 카드가 떠요.
  - **터미널로 이동**을 누르면 훅이 결정 없이 끝나요. 에이전트가 터미널에서 평소처럼 물어요.
  - 15분 안에 답하지 않은 요청은 거부돼요. cozzle이 스스로 허용하는 일은 없어요.
  - cozzle이 꺼져 있으면 훅은 아무것도 찍지 않아요. 에이전트가 터미널에서 물어요.
  - 이 에이전트들의 질문은 터미널에 남아요.

## 사이드바에서 에이전트 상태 보기

Claude Code나 Codex가 도는 사이드바 탭 줄에는 그 터미널 작업 폴더의 Git 브랜치(예: `main`)가 보여요. 워크트리는 자기 브랜치를 보여 줘요. 브랜치 없이 커밋에 있으면(detached HEAD) 커밋 앞 7자를 보여요. 마우스를 올리면 전체 내용이 도움말로 떠요.[^agent-state]

탭 아이콘이 바뀌어 에이전트가 무엇을 하는지도 보여요. 마우스를 올리면 뜻이 나와요.

| 표시 | 뜻 |
|---|---|
| 도는 파란 고리 | 에이전트가 차례를 진행하는 중이에요. 동작 줄이기를 켜면 고리가 멈춰 있어요 |
| 회색 시계 | 차례는 끝났어요. 명령, 모니터, 서브에이전트, 워크플로가 백그라운드에서 아직 돌아요. 도움말에 무엇이 얼마나 돌았는지 나와요 |
| 노란 손 | 권한 확인처럼 사용자의 답을 기다려요. 도움말에 무엇을 묻는지 나와요. cozzle이 아는 글이면 화면 언어로 바꿔요. 권한이나 답을 묻는 기다림이면 1.5초 뒤 cozzle도 알려요. 카드로 이미 알렸으면 다시 알리지 않아요. 차례를 마친 뒤 쉬는 동안 오는 알림은 기다림이 아니에요. 기다림이 끝나면 그 알림을 지워요. 닫은 탭의 알림은 읽지 않은 수에 세지 않아요. Claude Code, [cozzle 훅이 붙는 에이전트](#에이전트별-지원-수준), 그리고 알림·벨을 보내는 [다른 에이전트](#다른-터미널-에이전트)에 해당해요 |
| 회색 체크 | 다른 탭을 보는 사이 일을 마쳤어요. 그 탭을 열면 원래 아이콘으로 돌아와요 |

쉬는 탭은 알림을 만들지 않아요. 알림과 **마침**은 그 탭 자신의 Claude Code에서 일어난 일에서만 와요. 권한·질문, cozzle을 켠 뒤 프롬프트를 보낸 차례의 끝, 실패예요. 아래는 알림이 되지 않아요.

- 프롬프트 자리에서 1분 쉬면 Claude Code가 보내는 알림("입력을 기다린다")
- 선택창 같은 대화상자. 요청이 아니에요
- 이어 연 세션이나 백그라운드 에이전트가 깨운 세션에서 프롬프트를 보내기 전에 끝난 차례. 훅이 마지막 프롬프트 시각을 적어 둬요
- 에이전트가 쉬는 동안 터미널이 다시 그린 출력

**마침** 표시는 훅이나 터미널 상태가 알린 **작업 중**이 있어야 생겨요. 출력만으로는 생기지 않아요.

### 백그라운드 명령과 모니터

Claude Code가 백그라운드에서 돌리는 명령과 모니터는 탭 아래에 터미널 아이콘과 함께 한 줄씩 보여요. 마우스를 올리면 얼마나 돌았는지 나와요. 줄을 누르면 그 터미널로 가요. 거기서 `/tasks`를 입력하면 출력이 보여요. `x`를 누르면 일을 멈춰요. cozzle이 대신 입력하지는 않아요. 보내지 않은 글에 섞일 수 있기 때문이에요. 일이 끝나면 2초 안에 줄이 사라져요. 서브에이전트는 [자기 줄](#서브에이전트)이 따로 있어요. `cozzle agents`는 둘 다 보여 줘요.

Claude Code는 백그라운드 일이 남아 있거나 팀원이 팀에 있는 동안 스스로 일하는 중이라고 알려요. 그래서 cozzle은 차례의 끝을 훅에서 읽어요. 남은 일의 목록은 OSC 7501(2.1.326부터)이나 `Stop` 훅에서 읽어요. 팀원은 자기 줄과 상태가 있어요. 그래서 팀원만으로는 리더의 표시가 켜지지 않아요. 팀원의 메시지로 시작한 차례는 Claude Code가 시작을 알리지 않아요. 그래서 cozzle이 세션 기록 끝에서 그 메시지를 찾아요.

백그라운드 세션을 보여 주는 탭도 똑같이 표시해요. `claude attach`는 세션의 화면만 전해요. 그래서 cozzle은 세션을 돌리는 프로세스의 훅과 세션 파일을 읽어요.

`Stop` 훅이 사라져도 세션 기록 끝을 보고 차례가 끝난 것을 알아요. 이때 남은 일의 이름을 모르면 이름 없는 회색 시계가 보여요.

[에이전트 컨테이너](Agent-Containers-ko.md)에서는 훅이 알린 것만 알아요. 시계와 줄은 마지막 `Stop` 훅을 따라요. `/tasks`로 멈춘 일은 다음 차례까지 목록에 남아요. `Esc`를 누르거나 `Stop` 훅이 사라지면 Claude Code가 붙인 터미널 제목을 보고 몇 초 안에 고리를 멈춰요. 도구를 실행하기 직전이었으면 12초쯤 걸려요. 이때 **마침**은 표시하지 않아요. cozzle이 모르는 명령이 남아 있을 수 있기 때문이에요. `CLAUDE_CODE_DISABLE_TERMINAL_TITLE`을 켜면 다음 이벤트까지 고리가 돌아요.

상태는 아래 순서로 읽어요. 위에 있는 것이 앞서요.

| 순서 | 읽는 것 | 쓰는 때 |
|---|---|---|
| 1 | 터미널 시퀀스(OSC 7501) | 에이전트가 이 시퀀스로 상태를 알릴 때. Claude Code는 2.1.295부터 물음에 답하는 터미널에 알려요. cozzle 터미널 호스트가 이 물음에 답해요 |
| 2 | cozzle 훅 | 1이 없을 때 |
| 3 | Claude Code 세션 파일(`<설정 폴더>/sessions/<pid>.json`) | 아래 두 가지 예외 |
| 4 | 터미널 출력 | 1과 2가 모두 없을 때 |

cozzle은 `cozzle-cli agent-hook` 훅을 cozzle 플러그인에 붙여요. 플러그인을 못 쓰면 [상태 줄](#사용량컨텍스트-표시)을 정하는 같은 `--settings`에 붙여요.

- 받는 이벤트: `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification`, `Stop`, `SessionStart`, `SessionEnd`, `SubagentStop`, `PermissionRequest`
- 플러그인에만 있는 이벤트: `Interrupt`(Claude Code 2.1.335부터, 옛 판은 건너뛰어요), `StopFailure`(API 오류로 끝난 차례)
- 사용자 훅도 그대로 함께 돌아가요.
- 이 훅은 Claude Code 동작을 바꾸지 않아요. 아무것도 찍지 않은 채 늘 성공으로 끝나요. 백그라운드 서브에이전트의 권한 요청에 답할 때만 달라요.

팀원이 살아 있으면 세션 파일은 차례가 끝나도 busy예요. 그래서 훅 상태가 세션 파일보다 앞서요. 세션 파일을 쓰는 예외는 두 가지예요.

- 2.1.335 전에 `Esc`로 멈춘 차례: 훅이 없어요. 세션 파일이 쉬는 것으로 바뀌면 끝으로 봐요. 세션 기록의 마지막 차례가 중단인지도 봐요.
- 질문 뒤에 세션 파일이 busy가 됨: 터미널에서 답한 것으로 봐요.

세션 파일의 `shell`(백그라운드 명령만 남음)은 차례가 끝났다는 뜻이에요. 대화 압축 뒤의 `SessionStart`는 상태를 바꾸지 않아요. 상태는 2초마다 확인해요.[^cli]

Codex 0.163.0부터, Goose 1.56부터, Qwen Code 0.27.0부터(기본 터미널 화면), OpenCode 2.x는 터미널에 묻는 단계 없이 같은 시퀀스를 보내요. 터미널 호스트는 그중 하나가 터미널 앞에서 돌 때만 이를 넘겨요. 그보다 옛 판은 다른 신호를 그대로 써요.

OSC 7501과 훅이 모두 없으면(cozzle 0.5.0 전에 띄웠거나 cozzle 밖에서 `--resume`으로 연 Claude Code, Codex) 터미널 출력을 봐요. 에이전트는 일하는 동안 화면을 1초에 여러 번 다시 그려요. 프롬프트에서 기다릴 때는 조용해요. cozzle은 이렇게 판단해요.

| 출력 | 보이는 상태 |
|---|---|
| 두 번 잇달아 확인할 때 출력이 있음 | **작업 중** |
| 3초 조용함 | **작업 중**이 사라져요 |
| 훅이 쉰다고 한 뒤에도 출력이 5초 넘게 이어짐 | **작업 중**. 훅을 놓친 것으로 봐요 |
| 키를 누르거나 크기·포커스를 바꾼 뒤 0.3초 안의 출력 | 세지 않아요 |
| 에이전트가 스스로 쉰다고 알리는 동안(OSC 7501이나 세션 파일)의 출력 | 세지 않아요 |

**입력 대기**는 Claude Code가 알린 상태, [cozzle 훅이 붙는 에이전트](#에이전트별-지원-수준)의 훅, [다른 에이전트](#다른-터미널-에이전트)가 직접 보낸 알림·벨로만 보여요.

## 사용량·컨텍스트 표시

에이전트가 cozzle 터미널에서 돌 때만 하단 상태 줄에 나와요. 15초마다 새로 읽어요.[^usage]

```
● Claude  Opus 5.5 medium ⚡   5시간 77% [■■■■□]   주간 93% [■■■■■]   컨텍스트 50% [■■■□□]
```

한도와 컨텍스트마다 짧은 이름과 작은 배터리가 붙어요. 비율 숫자는 배터리 안에 보여요.

- **무엇을 보일지**: **사용량 표시** 설정에서 골라요. **남은 양**(기본값)이면 남은 만큼, **사용한 양**이면 쓴 만큼 차요.
- **색**: 어느 쪽이든 남은 양을 따라요. 넉넉하면 초록, 20% 이하 남으면 주황, 10% 이하 남으면 빨강이에요.
- **마우스를 올리면**: 전체 이름, 지금 보이는 쪽을 밝힌 비율(`5시간 40% 남음` 또는 `5시간 60% 사용`), 초기화까지 남은 시간(`3시간 12분 후 초기화`)이 보여요.
- **움직임**: 값이 바뀌면 채움이 200ms 동안 새 값으로 움직여요. 시스템의 동작 줄이기가 켜져 있으면 바로 바뀌어요.

Claude는 상태 줄에 있는 한도를 모두 보여요: 5시간, 주간, 모델별 주간(`seven_day_opus`는 **Opus 주간**), 추가 사용(`spend_limit`, **추가 사용 $사용액/$한도**). cozzle이 모르는 모델 키는 빼요.

| 상황 | 보이는 것 |
|---|---|
| 다음 값이 아직 오지 않음 | 마지막 값을 그대로 보여요. 5분보다 오래된 값이면 도움말 풍선에 언제 값인지(`12분 전 기준`) 붙어요. 그사이 다른 세션이 더 썼을 수 있기 때문이에요 |
| 한도가 한 번도 오지 않음(API 키, 옛 Claude Code, `claude -p`, 직접 준 `--settings`) | 0% 배터리도 보이지 않아요. 에이전트 이름에 마우스를 올리면 까닭이 나와요 |
| 초기화 시각이 지남 | 한도가 사라지지 않아요. 쓰지 않은 상태로 보여요. 도움말 풍선에 초기화됐다고 적혀요. 다음 답이 오면 새 값으로 바뀌어요 |
| 초기화된 뒤 Claude Code가 그 한도만 빼고 알림(요금제를 바꿨을 때 등) | 그 한도는 보이지 않아요 |
| 설정 폴더(`CLAUDE_CONFIG_DIR`)가 다른 세션 | 계정이 다를 수 있어요. 그 폴더의 한도만 보여요 |
| cozzle 터미널에서 도는 Claude Code가 없음 | **Claude** 칸이 통째로 보이지 않아요 |
| Fable처럼 상태 줄에 아직 주간 한도가 오지 않는 모델 | 모델 이름만 보여요. 도움말 풍선에 Claude Code에서 `/usage`로 확인하라고 적혀요 |

Claude Code는 마지막 요청 뒤 5분이나 1시간 동안 대화를 [프롬프트 캐시](https://code.claude.com/docs/en/prompt-caching)에 둬요. 그 시간이 지나면 탭의 도움말 풍선에 **프롬프트 캐시 만료, 다음 메시지는 사용량이 더 들어요**가 붙어요. Claude Code가 대화 전체를 다시 보내 캐시에 넣기 때문이에요. cozzle은 이 시각을 상태 줄의 `prompt_cache` 필드(2.1.251부터)에서 읽어요. 필드가 없으면 아무것도 보이지 않아요. 에이전트는 `cozzle tab list`의 `cache`로 봐요.

| 항목 | 읽는 곳 |
|---|---|
| 모델 | Claude Code 상태 줄(아래 설명)의 모델 이름, 노력 단계, 빠른 모드면 ⚡. 없거나 기록보다 오래됐으면 그 터미널 작업 폴더의 최신 세션 기록의 모델 ID |
| 남은 컨텍스트 | Claude Code 상태 줄. 없으면 같은 기록의 마지막 응답 토큰 수. Claude는 창 크기를 200K로 봐요. 모델 이름에 `[1m]`이 있거나 200K를 넘었으면 1M으로 봐요(어림값) |
| Claude 남은 한도 | 설정 폴더가 같은 모든 세션의 Claude Code 상태 줄에 있는 `rate_limits`(오래돼도 씀. 상태 파일은 7일 동안 남음). 한도마다 가장 나중에 온 값을 써요. 쉬는 세션이 상태 줄만 다시 그리면 값은 바뀌지 않아요 |
| Codex 한도 | Codex 세션 기록의 `rate_limits` 값(`primary`, `secondary`)과 초기화 시각. 새 세션은 첫 값이 올 때까지 마지막 값을 써요 |

cozzle 터미널에서 `claude`를 실행하면, cozzle이 상태 줄 명령을 `cozzle-cli statusline`으로 정하는 `--settings`를 붙여요. 이 명령은 세션마다 상태 줄 JSON을 `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/`에 저장해요. 사용자가 정해 둔 상태 줄 명령이 있으면 그것도 돌려 출력을 보여 줘요. 로그인 토큰은 읽지 않아요. 사용량을 묻는 요청도 보내지 않아요.[^cli]

Gemini CLI, Qwen Code, OpenCode는 [cozzle 훅](#에이전트별-지원-수준)이 답을 마칠 때마다 알려 주는 모델과 남은 컨텍스트를 Claude·Codex 옆에 보여요. 요금제 한도는 없어요.

여러 터미널에서 같은 도구가 돌면 지금 보는 탭을 먼저 써요. 상태 줄 파일에 남는 내용과 도는 상태 줄 명령은 [보안과 개인정보](Security-and-Privacy-ko.md#claude-사용량을-얻는-방식)에 있어요.

## 세션 이어 하기

- **cozzle을 다시 켤 때**: 저장해 둔 세션 번호로 같은 탭에서 `claude --resume <번호>` / `codex resume <번호>`로 이어 열어요. [세션 복원](Getting-Started-ko.md#세션-복원)
- **다른 에이전트**: [다른 터미널 에이전트](#다른-터미널-에이전트)
- **지난 세션 골라 열기**: 오른쪽 패널 에이전트 구역의 [세션 탭](Side-Panels-ko.md#세션)에서 그 줄을 눌러요

## 파일 편집기에서

문제의 **에이전트로 고치기**와 고른 코드의 **에이전트에게 묻기**는 이 워크스페이스에서 도는 세션으로 코드를 보내요. 도는 세션이 없으면 읽기만 하는 한 번 실행으로 보내요. [파일 편집기](File-Editor-ko.md#에이전트로-고치기와-에이전트에게-묻기)를 봐요.

## 에이전트별 지원 수준

에이전트마다 cozzle이 보여 줄 수 있는 것은 그 에이전트가 문서로 열어 둔 것에 달려 있어요. cozzle은 직접 만든 훅·플러그인 파일만 써요. 그 파일은 문서에 있는 실행 옵션이나 환경 변수로 넘겨요. 사용자 설정이나 저장소 설정은 고치지 않아요.[^agent-cli]

| 에이전트 | 작업 중 / 입력 대기 / 완료 | 상태 줄의 모델·컨텍스트 | 권한 요청 | 사이드바 서브에이전트 | 다시 켤 때 이어 열기 |
|---|---|---|---|---|---|
| Claude Code | 정확함(OSC 7501, 훅) | 모델, 컨텍스트, 요금제 한도 | **허용**·**거부**·선택지가 있는 카드 | 있음 | 그 세션 ID |
| Codex | 정확함(OSC 7501, 0.163.0부터), 그 전 판은 출력과 Codex 알림 | 모델, 컨텍스트, 한도 | 알림, **터미널로 이동** | 있음 | 그 세션 ID |
| Gemini CLI | 정확함(훅) | 모델, 컨텍스트 | 알림, **터미널로 이동** | 있음 | 그 세션 ID |
| Qwen Code | 정확함(훅, OSC 7501) | 컨텍스트 | **허용**·**거부** 카드(질문은 터미널) | 있음 | 그 세션 ID |
| GitHub Copilot CLI | 정확함(훅, 플러그인) | 없음 | 기본 모드에서 **허용**·**거부** 카드(질문은 터미널) | 있음 | 그 세션 ID |
| OpenCode | 정확함(1.x는 플러그인, 2.x는 OSC 7501) | 모델, 컨텍스트 | **허용**·**거부** 카드(질문은 터미널) | 있음 | 그 세션 ID |
| Goose | 정확함(OSC 7501, 1.56부터), 그 전 판은 출력과 벨 | 없음 | 벨만 | 없음 | 최근 세션 |
| Amp, Aider | 출력과 벨 | 없음 | 벨만 | 없음 | 최근 세션 |
| Cursor CLI, Kiro CLI, Crush | 출력, 그리고 켜 두면 그 알림 | 없음 | 알림만 | 없음 | 최근 세션(Cursor CLI, Kiro CLI, Crush) |

cozzle에서 시작하기, 세션 목록, 체크포인트, cozzle 안내:

| 에이전트 | 일을 주고 시작 | 에이전트 패널의 세션 | 체크포인트 | cozzle 안내 |
|---|---|---|---|---|
| Claude Code | `claude -- <일>` | 있음 | 있음 | 있음 |
| Codex | `codex -- <일>` | 있음 | 없음 | 있음 |
| Gemini CLI | `--prompt-interactive=<일>` | 있음 | 있음 | 확장을 설치하면 |
| Qwen Code | `--prompt-interactive=<일>` | 있음 | 있음 | 있음 |
| GitHub Copilot CLI | `--interactive=<일>` | 있음 | 있음 | 스킬(macOS·Linux) |
| OpenCode | `--prompt=<일>` | 있음 | 없음 | 없음 |
| Cursor CLI | `cursor-agent -- <일>` | 있음 | 없음 | 없음 |
| Goose | `run --interactive --text=<일>` | 있음 | 없음 | 있음 |
| Kiro CLI | `chat -- <일>` | 없음 | 없음 | 없음 |
| Aider, Crush | 안 됨. 한 번 답하고 끝나는 실행만 있어요 | 있음 | 없음 | 없음 |
| Amp | 안 됨. 파이프로만 받아요 | 없음 | 없음 | 없음 |

- **일을 주고 시작**은 **[여러 에이전트로 시도…](Workspaces-and-Tabs-ko.md#한-가지-일을-여러-에이전트에게)**와 `cozzle worktree new --agent <id> --prompt`가 써요. 일을 주지 않으면 모든 에이전트를 [새 worktree](Workspaces-and-Tabs-ko.md#에이전트마다-worktree)에서 시작할 수 있어요.
- [체크포인트](Side-Panels-ko.md#체크포인트)에는 차례의 첫 수정보다 먼저 도는 훅이 필요해요.
- 2026년 12월에 각 에이전트의 문서와 맞춰 봤어요. Gemini CLI 0.73.0, Qwen Code 0.30.2, GitHub Copilot CLI, OpenCode 1.x, Cursor CLI의 옵션은 `--help`에서도 확인했어요. Goose와 Kiro CLI는 문서로만 확인했어요.

cozzle이 훅을 넘기는 방법과, 나머지가 어림으로 남는 까닭:

- **Gemini CLI**
  - 훅을 넘기는 법: `GEMINI_CLI_SYSTEM_DEFAULTS_PATH`로 cozzle 설정 파일을 넘겨요. `BeforeAgent`, `BeforeTool`, `AfterTool`, `Notification`(`ToolPermission`), `AfterAgent`, `SessionStart`, `SessionEnd` 훅이 들어 있어요. Gemini CLI는 설정 층마다의 훅 목록을 합쳐요. 그래서 사용자 훅도 그대로 돌아가요.
  - 새 판(0.73.0에서 확인): root 소유가 아닌 폴더의 시스템 기본 설정 파일을 읽지 않아요. 정확한 상태를 보려면 같은 훅이 든 **설정 → 에이전트 → Gemini CLI 확장**을 설치하세요.
  - 모델과 컨텍스트: 모델과 토큰 수는 `AfterAgent`가 알려 주는 대화 기록의 마지막 답에서 읽어요. 컨텍스트 창은 모델 이름으로 정해요(Gemini 2.x·3은 1M).
  - 권한 요청: 터미널에 남아요. 도구를 허용할 수 있는 훅이 없기 때문이에요. `BeforeTool`은 거부하거나 확인 창을 띄우게 할 수만 있어요. 게다가 Gemini CLI 정책이 물을지 정하기 전에 돌아요. `Notification` 훅은 지켜보기만 해요.
  - 예외: 컴퓨터에 시스템 기본 설정 파일(`/Library/Application Support/GeminiCli/system-defaults.json`, `/etc/gemini-cli/system-defaults.json`)이 따로 있으면 그것을 그대로 둬요. 그 탭은 예전처럼 알림을 써요.
- **Qwen Code**: 같은 방식으로 `QWEN_CODE_SYSTEM_DEFAULTS_PATH`에 `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Notification`, `Stop`, `StopFailure`, `SessionStart`, `SessionEnd` 훅을 넘겨요. 남은 컨텍스트는 `Stop`의 `context_usage`로 알아요. Qwen Code는 거기에 모델을 넣지 않아요. `PermissionRequest` 훅(제한 960초)은 Qwen Code가 사용자에게 물을 요청을 받아요. cozzle은 카드를 보인 뒤 답에 따라 `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`(또는 `"deny"`)를 찍어요. 그러면 Qwen Code는 자기 확인 창을 띄우지 않아요. 한 번 답하고 끝나는 실행(`qwen -p`, 파이프 입력)에는 카드를 띄우지 않아요. 답할 사람이 없는 실행이에요. 그래서 Qwen Code가 그 호출을 거절한 뒤 이어서 진행해요. 질문(`ask_user_question`)은 터미널에 맡겨요.
- **GitHub Copilot CLI**
  - 훅을 넘기는 법: `--plugin-dir`로 cozzle 플러그인을 넘겨요. 그 `hooks.json`은 `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `Notification`(`permission_prompt`, `elicitation_dialog`), `Stop`, `SessionStart`, `SessionEnd`를 받아요. macOS와 Linux에서 대화형으로 시작할 때만 붙어요. 훅이 셸 명령이기 때문이에요.
  - 모델과 컨텍스트: 보이지 않아요. Copilot이 사용자 설정의 상태 줄 명령에만 알려 줘요.
  - 권한 요청: `PermissionRequest` 훅(제한 960초)은 Copilot 자신의 규칙과 확인 창보다 먼저 모든 요청을 받아요. cozzle은 카드를 보인 뒤 답에 따라 `{"behavior":"allow"}`(또는 `"deny"`, 같은 답을 `hookSpecificOutput` 꼴로도 함께)를 찍어요.
  - 묻지 않는 때: Copilot을 `--allow-all`, `--yolo`, `--allow-all-tools`, `--allow-tool`, `--allow-all-paths`, `--allow-url`, `--allow-all-urls` 가운데 하나로 시작했으면 cozzle은 묻지 않아요. 훅이 Copilot 규칙보다 먼저 돌기 때문이에요.
  - 세션 안에서 준 허용(**세션 동안 허용**, `/allow-all`): cozzle이 알 수 없어요. 그래서 그런 호출에도 카드가 뜰 수 있어요. **터미널로 이동**하면 Copilot에 다시 맡겨요.
  - 터미널에 남는 것: 훅이 허용할 수 없는 샌드박스 밖 실행 요청(`requestSandboxBypass`)과 질문(`ask_user`)
- **OpenCode 1.x**
  - 훅을 넘기는 법: `OPENCODE_CONFIG_DIR`로 cozzle 폴더를 넘겨요. 그 안의 `plugins/cozzle.js`가 최상위 세션의 `session.status`, `session.idle`, `permission.asked`·`replied`, `question.asked`·`replied`·`rejected`와 끝난 답을 보내요. 서브에이전트 세션은 빼요.
  - 컨텍스트: 컨텍스트 창은 OpenCode가 알려 주는 제공자 목록에서 읽어요.
  - 권한 요청: `permission.asked`이면 플러그인이 훅의 답을 기다려요. 답은 OpenCode가 플러그인에 주는 SDK 클라이언트의 답하기 호출(`postSessionIdPermissionsPermissionId`, `once`나 `reject`)로 넘겨요. 그동안 OpenCode 자신의 확인 창도 떠 있어요. 거기서 답하면 플러그인이 훅을 멈춰요. 그러면 카드가 사라져요. 플러그인 클라이언트에 그 호출이 없는 OpenCode는 카드 없이 터미널에서 물어요.
  - 터미널에 남는 것: 질문(`question.asked`)
- **OpenCode 2.x**: cozzle 폴더도 카드도 없어요. 2.x는 1.x용 플러그인을 돌리지 않아요. `OPENCODE_CONFIG_DIR`가 사용자 전역 설정 폴더를 대신하기도 해요. 그래서 cozzle은 시작할 때마다 `opencode --version`을 돌려 봐요(최대 3초). 폴더는 1.x에만 넘겨요. 판을 읽지 못해도 넘기지 않아요.
- **Codex**: 요청은 터미널에 남아요. 답할 수 있는 `PermissionRequest` 훅은 있어요. 하지만 Codex는 사용자가 `/hooks` 화면에서 검토해 믿는다고 한 훅(또는 관리되는 훅)만 돌려요. cozzle이 쓰려면 그 목록에 자신을 넣어야 해요.
- **Aider**: 훅이 없어요. cozzle은 `AIDER_NOTIFICATIONS=true`와 터미널 벨을 울리는 `AIDER_NOTIFICATIONS_COMMAND`를 넣어요. Aider는 사용자를 기다릴 때마다(답을 마쳤거나 예/아니요를 물을 때) 그 명령을 돌려요.
- **Cursor CLI, Kiro CLI, Amp, Goose, Crush**: 상태는 출력과 알림으로 어림해요. 훅이나 플러그인이 답할 수 있는 경우(Amp의 `tool.call`, Cursor의 `beforeShellExecution`)에도 요청은 터미널에 남아요. 실행할 때 훅 파일을 더할 옵션이나 변수가 없기 때문이에요. 쓰려면 사용자 설정에 파일을 써야 해요. `CRUSH_GLOBAL_CONFIG`, `AMP_SETTINGS_FILE`, `KIRO_HOME` 같은 변수는 사용자 설정에 더하는 대신 통째로 바꿔요. 이 에이전트들이 훅이나 플러그인을 읽는 곳은 아래뿐이에요.
  - Cursor CLI: `~/.cursor/hooks.json`
  - Kiro CLI: `~/.kiro/hooks/`
  - Amp: `~/.config/amp/plugins/`, `.amp/plugins/`
  - Goose: `~/.agents/plugins/<이름>/hooks/hooks.json`
  - Crush: `crushrc`, `crush.json`
- `Esc`로 멈춘 차례는 끝 이벤트가 없을 수 있어요. Claude Code가 아닌 훅 에이전트는 **작업 중**이어도 터미널이 20초 조용하면 쉬는 것으로 봐요. 이 에이전트들은 일하는 동안 화면이 움직여요.

## 다른 터미널 에이전트

cozzle 터미널에서 아래 에이전트를 돌려도 cozzle이 알아봐요. 설치와 로그인은 직접 해요.[^agent-cli]

아래 에이전트는 모두 이렇게 돼요.

- **탭**: 탭에 이름과 아이콘이 붙어요. 출력이 이어지는 동안 **작업 중**이 보여요([사이드바에서 에이전트 상태 보기](#사이드바에서-에이전트-상태-보기)).
- 에이전트가 직접 사용자를 부를 때 **입력 대기**: cozzle 훅([에이전트별 지원 수준](#에이전트별-지원-수준)), 터미널 알림(OSC 9·OSC 777)이나 터미널 벨. 그 탭에 입력할 때까지 남아요. 알림은 목록에, 보고 있지 않은 탭이면 시스템 알림으로도 가요. 이런 신호가 없으면 아무것도 표시하지 않아요. 출력이 멎었다고 **완료**로 표시하지도 않아요.
- **작업 중**일 동안 **작업 중 잠자기 막기**가 적용돼요.

| 에이전트 | 명령 | 부르는 신호 | cozzle 안내 | 권한 확인 생략 | 다시 켤 때 |
|---|---|---|---|---|---|
| Gemini CLI | `gemini` | cozzle 훅([지원 수준](#에이전트별-지원-수준)) | **설정 → 에이전트 → Gemini CLI 확장** | `--approval-mode=yolo` | `gemini --resume <세션 ID>` |
| GitHub Copilot CLI | `copilot` | cozzle 훅 | cozzle 플러그인 안의 cozzle 스킬 | `--allow-all` | `copilot --resume=<세션 ID>` |
| Qwen Code | `qwen` | cozzle 훅 | `--append-system-prompt <짧은 안내>`, cozzle 스킬 | `--approval-mode=yolo` | `qwen --resume <세션 ID>` |
| Goose | `goose` | 벨(cozzle이 `GOOSE_CLI_BELL=true`를 줌) | `GOOSE_MOIM_MESSAGE_FILE=<짧은 안내 파일>` | —(기본이 자율) | `goose session -r` |
| Amp | `amp` | 벨(cozzle이 `AMP_FORCE_BEL=1`을 줌) | — | —(기본이 확인 없음) | `amp threads continue --last` |
| Cursor CLI | `cursor-agent` | `~/.cursor/cli-config.json`의 `notifications`를 켜면 알림 | — | `--force` | `cursor-agent resume` |
| Kiro CLI | `kiro-cli` | `chat.enableNotifications`(`bel`·`osc9`)를 켜면 알림 | — | — | `kiro-cli chat --resume` |
| Aider | `aider` | 벨(cozzle이 `AIDER_NOTIFICATIONS`와 벨 명령을 넣음) | — | `--yes-always` | `aider --restore-chat-history` |
| Crush | `crush` | 출력만(`option notifications osc`·`bell`을 주면 알림·벨) | — | `--yolo` | `crush --continue` |
| OpenCode | `opencode` | cozzle 플러그인(1.x) | — | `--auto` | `opencode --session <세션 ID>` |

- **명령**: 이 이름의 프로그램, 또는 인터프리터(`node`, `python`, 셸)가 돌리는 스크립트 이름으로 알아봐요. 그래서 npm으로 깐 것도 돼요. 다른 명령의 인자에 같은 낱말이 있는 것은 치지 않아요. Cursor의 짧은 `agent` 명령은 너무 흔한 이름이라 알아보지 않아요.
- **cozzle 안내**·**권한 확인 생략**: zsh와 bash에서는 모든 에이전트 명령을 `claude`처럼 셸 함수로 감싸요. sh에서는 붙임표가 든 이름을 빼요. 이 함수가 표의 것을 붙여요. [컨테이너를 강제하는](For-Organizations-ko.md) 정책도 지켜요. 옵션은 하위 명령이나 프롬프트 없이 대화로 켠 실행에만 붙여요. 권한 방식을 직접 정했으면 붙이지 않아요. 이미 정해 둔 환경 변수가 이겨요. 원래 명령은 `command <이름>`.
- **Gemini CLI 확장**: Gemini CLI는 자기 프롬프트를 통째로 바꾸는 시스템 프롬프트나 사용자 폴더의 파일만 읽어요. 그래서 켤 때는 아무것도 넘기지 않아요. **제거**는 cozzle이 쓴 파일만 지워요. cozzle이 만들지 않은 폴더는 건드리지 않아요. **설치**는 `~/.gemini/extensions/cozzle/`에 아래 파일을 써요.

  | 파일 | 내용 |
  |---|---|
  | `gemini-extension.json` | 확장 정보 |
  | `GEMINI.md` | `COZZLE_ADDR`가 있을 때만 따르라는 짧은 안내 |
  | `skills/cozzle/SKILL.md` | cozzle 스킬 |
  | `.cozzle-managed` | 표시 파일 |
  | `hooks/hooks.json` | 상태 훅(macOS와 Linux). cozzle 밖에서는 아무 일도 하지 않아요. `~/.local/share/cozzle/agent-hooks/gemini/cozzle-cli`만 실행해요. cozzle 터미널에서 Gemini CLI를 켤 때 cozzle이 이 링크를 새로 맞춰요 |

- **다시 켤 때**: 터미널 호스트 없이 다시 켜면 같은 탭에 이 문서화된 명령을 입력해요. Gemini CLI, Qwen Code, GitHub Copilot CLI, OpenCode는 cozzle 훅이 그 탭에 알려 준 세션 ID를 이어 열어요. ID가 없으면(훅이 돌지 않았거나 세션이 끝났으면) `gemini --resume latest`, `qwen --continue`, `copilot --continue`, `opencode --continue`처럼 마지막 세션을 열어요. 다른 에이전트는 그 폴더·저장소의 마지막 세션을 이어 열어요. 그래서 같은 폴더에 같은 에이전트 탭이 둘이면 둘 다 마지막 세션을 열어요.
- **cozzle 스킬**: 다른 스킬처럼 에이전트가 필요할 때까지 짧은 설명만 읽혀요.

  | 에이전트 | cozzle 스킬을 읽는 곳 |
  |---|---|
  | GitHub Copilot CLI | cozzle이 `--plugin-dir`로 넘기는 플러그인의 `skills/cozzle/SKILL.md`(macOS, Linux) |
  | Qwen Code | cozzle 시스템 기본값 파일 옆의 `skills/cozzle/SKILL.md`. 그 파일의 `skills.directories`가 이 폴더를 가리켜요 |
  | Gemini CLI | 설정에서 설치하는 확장 |
  | Crush | 없음. `CRUSH_SKILLS_DIR`는 스킬 폴더를 더하는 대신 `~/.agents/skills`, `~/.claude/skills`를 포함한 전역 스킬 폴더를 모두 바꿔요. 그러면 사용자 스킬이 가려져요 |
  | OpenCode | 없음. `OPENCODE_CONFIG_DIR`에서 스킬 폴더를 읽는다고 문서화하지 않았어요 |

- 쓰지 않는 것: 사용자나 저장소 설정 폴더의 훅과 플러그인, 사용자 안내 파일(`AGENTS.md` 등). cozzle의 훅 파일은 `${XDG_DATA_HOME:-~/.local/share}/cozzle/agent-hooks/<에이전트>/<판>/`(OpenCode는 판 대신 `current`)에 둬요. 그 실행에만 넘겨요.


## 에이전트에게 시켜 볼 것

```text
localhost:3000을 모바일 크기로 열어 줘. 버튼이 겹치는 곳은 상자로 표시해 줘.
```

```text
dev 서버를 새 터미널 탭에서 띄워 줘. 오류가 나면 로그를 읽은 뒤 고쳐 줘.
```

```text
방금 고친 곳을 편집 탭으로 열어서 보여 줘.
```

[^cli]: [src/bin/cozzle-cli.rs](../../src/bin/cozzle-cli.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^subagents]: [src/subagents.rs](../../src/subagents.rs), [src/subagent_view.rs](../../src/subagent_view.rs), [src/subagent_panel.rs](../../src/subagent_panel.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^notify]: [src/notify.rs](../../src/notify.rs)
[^usage]: [src/usage.rs](../../src/usage.rs)
[^agent-cli]: [src/agent_cli.rs](../../src/agent_cli.rs), [src/agent_skill.rs](../../src/agent_skill.rs)
[^agent-state]: [src/agent_state.rs](../../src/agent_state.rs), [src/workspace.rs](../../src/workspace.rs), [src/app.rs](../../src/app.rs)
