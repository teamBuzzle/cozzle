---
type: Guide
title: "파일 편집기"
description: "편집 탭에서 파일을 열고 고치고 저장하는 법입니다."
tags: [editor]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
---

[English](File-Editor.md) | 한국어

# 파일 편집기

편집 탭에서 파일 하나를 열어 고치고 저장합니다. 에이전트가 보여 주는 코드 위치도 이 탭에 열립니다.

확장자로 구문 강조 언어를 고릅니다.[^app] 구문 강조: Rust, TypeScript·TSX, JavaScript(`.js`, `.jsx`, `.mjs`, `.cjs`), JSON, HTML, CSS, Markdown, Python, Go, TOML, YAML, Bash(`.sh`, `.zsh` 등).

## 열기

- 오른쪽 [파일 패널](Side-Panels-ko.md#파일)에서 파일을 누릅니다.
- 터미널에서, 또는 에이전트가 `cozzle open`으로 엽니다.

```sh
cozzle open src/app.rs            # 이 셸의 작업 폴더 기준 상대 경로
cozzle open src/app.rs --line 120 # 120번째 줄에 커서
```

- 이미 열린 파일이면 새 탭을 만들지 않고 그 탭으로 갑니다.
- 파일이 든 워크스페이스에 탭이 열립니다. 어느 워크스페이스에도 속하지 않으면 지금 워크스페이스에 열립니다.
- 2MB가 넘는 파일, UTF-8 글자가 아닌 파일(이미지·바이너리)은 열지 않고 알림으로 이유를 알립니다.[^readme]

## 저장

- `⌘S`(macOS 외 `Ctrl+Shift+S`)로 저장합니다.
- 고친 뒤 저장하지 않은 탭은 이름 앞에 `●`이 붙습니다.
- 저장하지 않은 탭을 닫으면 한 번은 막고 알림을 띄웁니다. **한 번 더 닫으면** 변경을 버리고 닫습니다.
- 저장하면 소스 제어의 변경 목록이 새로 읽힙니다.

## 언어 기능

파일 언어의 언어 서버가 있으면 편집기가 코드 완성, 이름에 마우스를 올리면 타입과 설명 카드, 오류와 경고 밑줄을 보입니다. 정의로 가려면 `⌘`를 누른 채 이름을 누르거나, `F12`를 누르거나, 이름을 우클릭합니다. `⌃Space`는 완성 목록을 엽니다. 서버 설치는 [설정 → 언어 서버](Settings-ko.md#언어-서버)를 봅니다.[^lsp]

서버 때문에 할 일이 있으면 편집기 위에 띠가 보입니다.

| 띠 | 단추 |
|---|---|
| 이 폴더를 신뢰하고 언어 기능을 켤까요? | **신뢰**, **이번만 안 함**. 서버는 프로젝트 코드를 실행할 수 있어서 신뢰한 폴더에서만 뜹니다 |
| `<언어>` 언어 서버가 설치되어 있지 않습니다 | **설치**(설치 명령을 도는 터미널 탭을 엶), 설치 도구가 없으면 **설정**, **이번만 안 함** |
| `<언어>` 언어 서버가 멈췄습니다, 아래 줄에 까닭 | **다시 시도**, **설정**, **이번만 안 함** |

- 서버가 뜨는 중이거나 도는 동안은 아무것도 보이지 않습니다. 서버가 없어도 완성 목록에 키워드와 열린 파일의 단어가 나옵니다.
- 멈춘 서버는 2, 4, 8…초 뒤 세 번까지 다시 띄웁니다. **다시 시도**는 바로 띄웁니다.
- TypeScript·JavaScript는 `typescript-language-server`를 먼저 띄우고, 뜨지 못하면(TypeScript 7에는 그 서버가 쓰는 `tsserver`가 없음) TypeScript 7의 `tsc --lsp --stdio` 서버를 씁니다.

## 커서 줄의 커밋 정보

Git 저장소 안 파일이면 커서가 있는 줄 끝에 흐린 글로 작성자, 얼마 전인지, 커밋 요약이 보입니다. 예: `Jane Doe, 3 days ago • fix: keep scroll`.[^blame]

- 그 글에 마우스를 올리면 짧은 해시, 작성자, 작성자 시간대의 날짜, 커밋 메시지 전체가 보입니다.
- 새로 쓰거나 고치고 아직 커밋하지 않은 줄은 **아직 커밋 안 됨**이 보입니다. 저장하지 않은 편집도 반영되어, 편집한 줄 아래 줄은 자기 커밋을 그대로 보입니다.
- 입력을 멈추고 잠시 뒤, 그리고 저장소에서 커밋·체크아웃·리셋이 있으면 다시 읽습니다.
- 저장소 밖 파일과 Git이 추적하지 않는 파일에는 아무것도 보이지 않습니다.
- **설정 → 일반 → 편집기 → 커서 줄의 커밋 정보 보기**로 끕니다.

## 알아 둘 것

- 편집 탭은 복제되지 않습니다.
- 디스크의 파일이 밖에서 바뀌어도 열린 탭에 자동으로 다시 읽어 오지 않습니다. 에이전트에게 같은 파일을 고치게 하기 전에 탭의 변경을 먼저 저장하세요. cozzle이 에이전트에게 주는 안내에도 같은 내용이 들어 있습니다.[^agent-guide]
- 다시 켜면 편집 탭이 열던 파일이 복원됩니다. 그새 지워진 파일의 탭은 되살리지 않습니다.

[^app]: [src/app.rs](../../src/app.rs)
[^readme]: [README.md](../../README.md)
[^lsp]: [src/lsp/mod.rs](../../src/lsp/mod.rs)
[^blame]: [src/blame.rs](../../src/blame.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
