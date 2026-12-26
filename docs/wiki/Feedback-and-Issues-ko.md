---
type: Policy
title: "제보와 이슈"
description: "버그 제보, 기능 요청, 문의, 보안 문제 제보 방법과 이슈 라벨의 뜻을 정리해요."
tags: [issues, contributing]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: close-prs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md
    title: "CONTRIBUTING.md"
  - id: templates
    resource: https://github.com/teamBuzzle/cozzle/tree/main/.github/ISSUE_TEMPLATE
    title: ".github/ISSUE_TEMPLATE/"
  - id: security
    resource: https://github.com/teamBuzzle/cozzle/blob/main/SECURITY.md
    title: "SECURITY.md"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
---

[English](Feedback-and-Issues.md) | 한국어

# 제보와 이슈

버그, 기능 요청, 문의를 팀에 알리는 방법이에요. cozzle은 버즐 팀이 만들어요. 누구나 Pull Request도 열 수 있어요. 큰 변경은 먼저 이슈로 방향을 맞춰 주세요.[^close-prs] 팀원이 외부 PR을 모두 검토해요. 합치는 건 팀원만 할 수 있어요.

**이슈 쓰기: https://github.com/teamBuzzle/cozzle/issues/new/choose**

macOS 메뉴 막대 도움말 → **문제 제보…**를 눌러도 이 이슈 쓰기 화면이 열려요.[^menubar]

올리기 전에 [기존 이슈](https://github.com/teamBuzzle/cozzle/issues)와 [FAQ](FAQ-ko.md)에 같은 내용이 있는지 먼저 찾아 주세요.

## 양식 세 가지

### 버그 리포트 (Bug report)

기대한 대로 동작하지 않을 때. 자동으로 `bug`, `needs-triage` 라벨이 붙어요.[^templates]

| 칸 | 쓸 것 | 필수 |
|---|---|---|
| What happened | 본 것. 오류 문구가 있으면 그대로 | 예 |
| Steps to reproduce | 1, 2, 3 순서로 따라 하면 다시 나는 방법 | 예 |
| What you expected | 원래 어떻게 되어야 했는지 | 예 |
| Area | 터미널, 브라우저, Git 그래프, 파일 편집기, Claude Code·Codex 연동, cozzle CLI, 단축키, 설정, 세션 복원, 기타 | 예 |
| Operating system | macOS, Linux, Windows | 예 |
| Versions | 운영체제 버전과 cozzle 버전이나 커밋. 예: `macOS 26.1, main@7d3c633` | |
| Screenshots or logs | 화면이나 로그. **토큰·비밀번호 같은 비밀값은 붙이지 마세요** | |

지금 쓰는 커밋은 레포 폴더에서 이렇게 봐요.

```sh
git rev-parse --short HEAD
```

### 기능 요청 (Feature request)

새 기능이나 바뀌었으면 하는 점. 자동으로 `enhancement`, `needs-triage` 라벨이 붙어요.

| 칸 | 쓸 것 | 필수 |
|---|---|---|
| Problem | 하려는 일과 지금 무엇이 막는지 | 예 |
| Proposal | 어떻게 동작하면 좋겠는지 | 예 |
| Alternatives or workarounds | 지금 대신 쓰는 방법 | |
| Area | 관련 영역 | |

### 문의 (Question)

쓰는 법이 궁금할 때. **어느 나라 말로 써도 돼요.** 자동으로 `question` 라벨이 붙어요.

| 칸 | 쓸 것 | 필수 |
|---|---|---|
| Question | 묻고 싶은 것 | 예 |
| Context | 하려는 일, 운영체제, 이미 해 본 것 | |

빈 이슈는 열 수 없어요. 세 양식 중 하나를 고르세요.

## 충돌과 멈춤 보고서

cozzle(앱, `cozzle` 명령, 터미널 호스트)이 패닉으로 끝나거나 창이 5초 넘게 응답하지 않으면 이 컴퓨터에 글 파일로 보고서를 남겨요. 어디로도 보내지 않아요.

macOS에서는 웹 페이지만 클릭을 받을 때도 남겨요. 창의 나머지 부분에서 아래 가운데 하나가 일어난 경우예요.

- 클릭을 잇달아 놓침
- 클릭한 뒤 다시 그려지지 않음
- 페이지가 마우스를 놓은 뒤에야 클릭을 받음

보고서를 보내려면:

1. 다음 실행 때 알림에 뜨는 **cozzle이 비정상 종료되었거나 멈췄어요**를 누르세요. 파일 관리자에서 최근 보고서가 보여요.
2. 그 파일을 [버그 리포트](https://github.com/teamBuzzle/cozzle/issues/new/choose)에 첨부해 주세요.

보고서는 이 폴더에 있어요.

| 시스템 | 폴더 |
|---|---|
| macOS | `~/Library/Logs/cozzle` |
| Linux | `$XDG_STATE_HOME/cozzle/logs` (기본 `~/.local/state/cozzle/logs`) |
| Windows | `%LOCALAPPDATA%\Cozzle\Logs` |

보고서에 들어가는 것은 이래요.

| 보고서 | 들어가는 것 |
|---|---|
| 모두 | 시각, cozzle 버전, 운영체제, 어느 부분이 멈췄는지 |
| 충돌 | 스레드 이름, 패닉 메시지, 소스 위치, 백트레이스 |
| 멈춤 | 응답하지 않은 시간 |
| 클릭에 답하지 않음 | 마지막 마우스 버튼 기록 16개(어느 버튼을 언제 눌렀는지와 페이지에서 눌렀는지만. 누른 자리는 없어요), 창을 마지막으로 그린 때, 키를 받는 뷰 |

터미널이나 페이지 내용은 모으지 않아요. 다만 패닉 메시지에 값이 들어갈 수 있어요. 첨부하기 전에 파일을 읽어 봐 주세요.

최근 20개만 남겨요. cozzle 코드 밖(시스템 라이브러리 안 등)에서 난 충돌은 잡지 못해요. 그때는 운영체제의 충돌 보고서를 봐 주세요.

## 터미널에 저절로 입력될 때

치지 않은 글자가 보이면 바로 다른 터미널 탭에서 `cozzle tab input-log <id>`를 실행하세요. id는 `cozzle tab list`로 찾아요. 에이전트가 실행할 때도 cozzle이 먼저 카드로 물어요. 허용하면 명령이 위 폴더에 만든 파일의 경로를 보여 줘요.

파일에는 입력마다 시각과 크기가 있어요. 그래서 그 탭에서 친 비밀번호의 길이가 드러날 수 있어요. 비밀번호를 쳤다면 파일을 열어 그 줄을 지운 뒤 버그 리포트에 첨부해 주세요.

cozzle은 탭마다 마지막 입력 200개를 메모리에만 둬요. 이 명령을 실행할 때만 파일로 써요. 하루가 지난 파일은 cozzle을 켤 때 지워요.

한 줄에 적는 것은 이래요.

| 항목 | 내용 |
|---|---|
| 시각 | 입력이 들어온 때 |
| 종류 | 키, 글, 붙여넣기, 마우스, 포커스, 터미널이 프로그램에 스스로 보낸 답 |
| 크기 | 글과 붙여넣기는 `10-99`자처럼 대강만 |
| 보낸 쪽 | 사용자 또는 cozzle |
| 키(macOS) | 이 탭에서 새로 누른 키인지, 앞줄과 같은 키인지, 키 없이 들어왔는지. 키가 있으면 얼마 전에 눌렀는지, 반복 입력인지, 다른 프로그램이 만든 키인지 |

입력한 글이나 어떤 키였는지는 적지 않아요. 다른 탭에서 누른 키는 전혀 드러내지 않아요.

## 터미널에 한글이 안 쳐질 때(macOS)

터미널에 친 글자 가운데 한글만 사라지면 위 폴더의 `input-method.txt`를 버그 리포트에 첨부해 주세요. cozzle은 아래 일이 생기면 이 파일에 한 줄을 더해요. 종류마다 1분에 한 줄까지만 써요.

- 잇달아 친 글자가 터미널에 닿지 않음
- cozzle이 웹 페이지가 쥔 키보드를 되찾음
- cozzle이 창 안의 아무도 쥐지 않은 키보드를 되찾음
- 터미널에 있는 동안 입력 소스가 바뀜

한 줄에는 시각, 무슨 일이 있었는지, 키를 받는 뷰, 고른 입력 소스를 적어요. 친 글자와 글 내용은 적지 않아요. `cozzle tab status <id>`는 그 순간의 같은 상태를 보여 줘요.

## 보안 문제

취약점은 **공개 이슈로 올리지 마세요.**[^security] [비공개 보안 권고](https://github.com/teamBuzzle/cozzle/security/advisories/new)로 알려 주세요.

- 무엇을 찾았는지, 다시 나게 하는 방법, 시험한 버전이나 커밋을 적어 주세요.
- 어느 나라 말로 써도 돼요.
- 지원하는 버전은 최신 `main`뿐이에요.

## 라벨 뜻

| 라벨 | 뜻 |
|---|---|
| `bug` | 버그 리포트 |
| `enhancement` | 기능 요청 |
| `question` | 문의 |
| `needs-triage` | 아직 팀이 살펴보지 않음 |
| `needs-info` | 확인하려면 정보가 더 필요함. 질문에 답해 주세요 |
| `confirmed` | 팀이 재현했거나 하기로 함 |
| `in-progress` | 작업 중 |
| `duplicate` | 이미 있는 이슈와 같음. 기존 이슈로 이어 가요 |
| `wontfix` | 이번에는 하지 않기로 함 |
| `platform: macOS` · `platform: Linux` · `platform: Windows` | 그 운영체제에서만 생기는 일 |

[^close-prs]: [CONTRIBUTING.md](https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md): the Pull requests section lists the requirements and the review steps.
[^templates]: [.github/ISSUE_TEMPLATE/](../../.github/ISSUE_TEMPLATE/)
[^security]: [SECURITY.md](../../SECURITY.md)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
