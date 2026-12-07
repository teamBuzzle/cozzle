---
type: Policy
title: "제보와 이슈"
description: "버그 제보, 기능 요청, 문의, 보안 문제 제보 방법과 이슈 라벨의 뜻을 정리합니다."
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

버그, 기능 요청, 문의를 팀에 알리는 방법입니다. cozzle은 버즐 팀이 만듭니다. 누구나 Pull Request도 열 수 있고, 큰 변경은 먼저 이슈로 방향을 맞춰 주세요.[^close-prs] 팀원이 외부 PR을 모두 검토하고, 합치는 것은 팀원만 할 수 있습니다.

**이슈 쓰기: https://github.com/teamBuzzle/cozzle/issues/new/choose**

macOS 메뉴 막대 도움말 → **문제 제보…**를 눌러도 이 이슈 쓰기 화면이 열립니다.[^menubar]

올리기 전에 [기존 이슈](https://github.com/teamBuzzle/cozzle/issues)와 [FAQ](FAQ-ko.md)에 같은 내용이 있는지 먼저 찾아 주세요.

## 양식 세 가지

### 버그 리포트 (Bug report)

기대한 대로 동작하지 않을 때. 자동으로 `bug`, `needs-triage` 라벨이 붙습니다.[^templates]

| 칸 | 쓸 것 | 필수 |
|---|---|---|
| What happened | 본 것. 오류 문구가 있으면 그대로 | 예 |
| Steps to reproduce | 1, 2, 3 순서로 따라 하면 다시 나는 방법 | 예 |
| What you expected | 원래 어떻게 되어야 했는지 | 예 |
| Area | 터미널, 브라우저, Git 그래프, 파일 편집기, Claude Code·Codex 연동, cozzle CLI, 단축키, 설정, 세션 복원, 기타 | 예 |
| Operating system | macOS, Linux, Windows | 예 |
| Versions | 운영체제 버전과 cozzle 버전이나 커밋. 예: `macOS 26.1, main@7d3c633` | |
| Screenshots or logs | 화면이나 로그. **토큰·비밀번호 같은 비밀값은 붙이지 마세요** | |

지금 쓰는 커밋은 레포 폴더에서 이렇게 봅니다.

```sh
git rev-parse --short HEAD
```

### 기능 요청 (Feature request)

새 기능이나 바뀌었으면 하는 점. 자동으로 `enhancement`, `needs-triage` 라벨이 붙습니다.

| 칸 | 쓸 것 | 필수 |
|---|---|---|
| Problem | 하려는 일과 지금 무엇이 막는지 | 예 |
| Proposal | 어떻게 동작하면 좋겠는지 | 예 |
| Alternatives or workarounds | 지금 대신 쓰는 방법 | |
| Area | 관련 영역 | |

### 문의 (Question)

쓰는 법이 궁금할 때. **어느 나라 말로 써도 됩니다.** 자동으로 `question` 라벨이 붙습니다.

| 칸 | 쓸 것 | 필수 |
|---|---|---|
| Question | 묻고 싶은 것 | 예 |
| Context | 하려는 일, 운영체제, 이미 해 본 것 | |

빈 이슈는 열 수 없습니다. 세 양식 중 하나를 고르세요.

## 충돌과 멈춤 보고서

cozzle(앱, `cozzle` 명령, 터미널 호스트)이 패닉으로 끝나거나 창이 5초 넘게 응답하지 않으면 이 컴퓨터에 글 파일로 보고서를 남깁니다. 어디로도 보내지 않습니다. 다음 실행 때 알림에 **cozzle이 비정상 종료되었거나 멈췄습니다**가 뜨고, 누르면 파일 관리자에서 최근 보고서를 보여 줍니다. 그 파일을 [버그 리포트](https://github.com/teamBuzzle/cozzle/issues/new/choose)에 첨부해 주세요.

| 시스템 | 폴더 |
|---|---|
| macOS | `~/Library/Logs/cozzle` |
| Linux | `$XDG_STATE_HOME/cozzle/logs` (기본 `~/.local/state/cozzle/logs`) |
| Windows | `%LOCALAPPDATA%\Cozzle\Logs` |

보고서에는 시각, cozzle 버전, 운영체제, 어느 부분이 멈췄는지가 들어가고, 충돌이면 스레드 이름·패닉 메시지·소스 위치·백트레이스, 멈춤이면 응답하지 않은 시간이 들어갑니다. 터미널이나 페이지 내용은 모으지 않지만 패닉 메시지에 값이 들어갈 수 있으니 첨부하기 전에 파일을 읽어 봐 주세요. 최근 20개만 남깁니다. cozzle 코드 밖(시스템 라이브러리 안 등)에서 난 충돌은 잡지 못하니 운영체제의 충돌 보고서를 봐 주세요.

## 보안 문제

취약점은 **공개 이슈로 올리지 마세요.**[^security] [비공개 보안 권고](https://github.com/teamBuzzle/cozzle/security/advisories/new)로 알려 주세요.

- 무엇을 찾았는지, 다시 나게 하는 방법, 시험한 버전이나 커밋을 적어 주세요.
- 어느 나라 말로 써도 됩니다.
- 지원하는 버전은 최신 `main`뿐입니다.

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
| `duplicate` | 이미 있는 이슈와 같음. 기존 이슈로 이어 갑니다 |
| `wontfix` | 이번에는 하지 않기로 함 |
| `platform: macOS` · `platform: Linux` · `platform: Windows` | 그 운영체제에서만 생기는 일 |

[^close-prs]: [CONTRIBUTING.md](https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md): the Pull requests section lists the requirements and the review steps.
[^templates]: [.github/ISSUE_TEMPLATE/](../../.github/ISSUE_TEMPLATE/)
[^security]: [SECURITY.md](../../SECURITY.md)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
