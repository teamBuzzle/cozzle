---
type: Guide
title: "홈"
description: "웹 개발자를 위한 ADE, cozzle의 소개와 이 위키의 목차예요."
tags: [overview]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: menubar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/menubar.rs
    title: "src/menubar.rs"
---

[English](Home.md) | 한국어

# cozzle

**웹 개발자를 위한 ADE, cozzle**

터미널, 브라우저, Git을 창 하나에서 써요. 에이전트는 내가 보는 브라우저를 그대로 써서 로그인한 사이트에서도 일할 수 있어요. 비밀번호는 보지 못해요.

ADE는 에이전트 개발 환경(Agentic Development Environment)을 뜻해요. cozzle 터미널에서 Claude Code나 Codex를 켜면, 에이전트가 `cozzle` 명령으로 같은 화면을 다뤄요. 에이전트는 코드를 쓴 뒤 내가 보는 브라우저 탭에서 페이지를 확인해요. 이상한 곳이 있으면 바로 고쳐요. Git 그래프와 파일 편집기도 있어요.

- Rust와 [gpui](https://www.gpui.rs/)로 만든 네이티브 앱이에요. 모두 내 컴퓨터에서 돌아가요.[^readme]
- 화면 글자는 8개 언어로 볼 수 있어요. [설정](Settings-ko.md#일반) → 일반 → **언어**에서 바꿔요.
- 개요는 [README](https://github.com/teamBuzzle/cozzle/blob/main/README.ko.md)에도 있어요. README는 영어, 한국어, 日本語, 简体中文, Español, Français, Deutsch, Português (Brasil)로 읽을 수 있어요.

## 바로 설치하기

터미널에서 아래 명령을 실행하세요(권장). 최신 릴리스를 `/Applications`에 넣어요. macOS가 경고 없이 열어요.

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

dmg로 설치하려면:

1. [Releases](https://github.com/teamBuzzle/cozzle/releases/latest)에서 macOS용 `cozzle-v<버전>-macos-universal.dmg`(예: `cozzle-v0.29.0-macos-universal.dmg`)를 받아요.
2. dmg를 연 뒤 cozzle을 응용 프로그램 폴더로 끌어 놓아요.
3. cozzle을 한 번 열어 봐요. Apple Developer ID 서명이 없어 macOS가 막아요.
4. 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 누르거나, `xattr -dr com.apple.quarantine /Applications/cozzle.app`을 실행해요.

직접 빌드하는 방법과 첫 실행은 [시작하기](Getting-Started-ko.md)에 있어요.

## 화면 구성

| 자리 | 있는 것 |
|---|---|
| 왼쪽 사이드바 | 워크스페이스(폴더) 목록, 그 아래 탭 목록과 서브에이전트 목록. **새 탭**, **새 워크스페이스** 버튼 |
| 가운데 | 탭 줄과 지금 보는 탭. 여러 칸으로 나눠 탭 여러 개를 함께 볼 수 있어요 |
| 오른쪽 패널 | 아이콘 네 개(파일, 변경 사항, 검색, 에이전트). **⋯**에서 문제·디버그를 열어요. 종 버튼은 알림, 톱니 버튼은 설정 |
| 하단 상태 줄 | cozzle 터미널에서 도는 Claude Code·Codex의 모델, 남은 한도, 남은 컨텍스트. 오른쪽은 지금 탭의 작업 폴더 |
| 메뉴 막대(macOS) | cozzle, 파일, 편집, 보기, 이동, 창, 도움말 메뉴[^menubar] |

좌우 사이드바는 가장자리를 끌어 넓이를 바꿔요. 접을 때는 `⌘B`·`⌥⌘B`를 눌러요.

## 목차

**시작**
- [시작하기](Getting-Started-ko.md): 설치, 빌드, 실행, 세션 복원

**화면**
- [워크스페이스와 탭](Workspaces-and-Tabs-ko.md): 탭 종류, 화면 나누기, 사이드바 크기
- [오른쪽 패널](Side-Panels-ko.md): 파일, 변경 사항, 검색, 에이전트, 알림
- [터미널](Terminal-ko.md): 키, 찾기, 터미널 설정
- [브라우저](Browser-ko.md): 주소 칸, 로그인 유지, 확장, 개발자 도구
- [Git 그래프](Git-Graph-ko.md)
- [풀 리퀘스트와 이슈 (GitHub, GitLab, Gitea)](GitHub-ko.md)
- [파일 편집기](File-Editor-ko.md)

**에이전트**
- [AI 에이전트](AI-Agents-ko.md): Claude Code·Codex 연동, 서브에이전트, 권한
- [컨테이너 안의 에이전트](Agent-Containers-ko.md): 워크스페이스만 보이는 docker·podman 컨테이너에서 에이전트 실행
- [컴퓨터 제어](Computer-Use-ko.md): 에이전트에게 다른 앱 맡기기(기본은 꺼짐)
- [cozzle 명령](Cozzle-CLI-ko.md): `cozzle` 명령 레퍼런스

**참고**
- [단축키](Keyboard-Shortcuts-ko.md)
- [설정](Settings-ko.md)
- [보안과 개인정보](Security-and-Privacy-ko.md)
- [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md): CI, 의존성, 릴리스 검사
- [기업 보안 검토](Enterprise-and-Security-Review-ko.md): 회사 보안 설문에 한 페이지로 답하기
- [조직에서 쓰기](For-Organizations-ko.md): 관리 정책, 감사 기록, 프록시
- [지원 플랫폼](Platform-Support-ko.md)
- [FAQ·문제 해결](FAQ-ko.md)
- [제보와 이슈](Feedback-and-Issues-ko.md)
- [릴리스와 버전](Releases-and-Versioning-ko.md): 팀원용

[^readme]: [README.md](../../README.md)
[^menubar]: [src/menubar.rs](../../src/menubar.rs)
