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

## 알아 둘 것

- 편집 탭은 복제되지 않습니다.
- 디스크의 파일이 밖에서 바뀌어도 열린 탭에 자동으로 다시 읽어 오지 않습니다. 에이전트에게 같은 파일을 고치게 하기 전에 탭의 변경을 먼저 저장하세요. cozzle이 에이전트에게 주는 안내에도 같은 내용이 들어 있습니다.[^agent-guide]
- 다시 켜면 편집 탭이 열던 파일이 복원됩니다. 그새 지워진 파일의 탭은 되살리지 않습니다.

[^app]: [src/app.rs](../../src/app.rs)
[^readme]: [README.md](../../README.md)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
