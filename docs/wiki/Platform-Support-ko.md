---
type: Reference
title: "지원 플랫폼"
description: "macOS, Linux, Windows에서 되는 것과 macOS에서만 되는 기능의 까닭."
tags: [platforms, linux, windows, macos]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T12:00:00Z" }
sources:
  - id: ci
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/ci.yml
    title: ".github/workflows/ci.yml"
  - id: install
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update/install.rs
    title: "src/update/install.rs"
  - id: vault
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/login_vault.rs
    title: "src/login_vault.rs"
  - id: browser
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser.rs
    title: "src/browser.rs"
---

[English](Platform-Support.md) | 한국어

Linux나 Windows에서 cozzle을 쓰려는 사람을 위한 페이지입니다. 운영체제마다 되는 것과, macOS에서만 되는 기능마다 그 까닭을 한 줄로 정리합니다.

cozzle은 `main`에 올라오는 커밋, 풀 리퀘스트, 매주 한 번 macOS·Linux(x86_64)·Windows(x86_64)에서 빌드하고 테스트합니다.[^ci] 매일 쓰는 곳은 macOS입니다.

## 어디서나 되는 것

터미널, 에이전트와 그 상태, 알림, Git과 Git 그래프, 파일 편집기와 언어 서버, 찾기, 브라우저 탭과 에이전트 브라우저 명령, 관리 정책과 감사 기록.

## 차이

| 기능 | macOS | Linux | Windows | 까닭 |
|---|---|---|---|---|
| **지금 업데이트** | 앱을 바꿈 | 실행 파일 둘을 바꿈 | 실행 파일 둘을 바꾸거나 winget 실행 | 어디서나 같은 서명된 체크섬과 버전을 확인합니다.[^install] cozzle이 쓸 수 없는 폴더면 내려받기를 엽니다 |
| 로그인 정보 저장 | 키체인 | 암호화한 보관함 | 암호화한 보관함 | 그곳의 운영체제 비밀번호 저장소는 내가 실행한 어떤 프로그램이든 읽을 수 있습니다. [보안과 개인정보](Security-and-Privacy-ko.md#linux와-windows의-로그인-정보)를 보세요[^vault] |
| 에이전트가 로그인 정보를 쓰기 전 묻는 카드 | 있음 | 에이전트를 거절 | 에이전트를 거절 | 카드는 macOS 페이지 대화상자 코드로 그립니다. 다른 곳에 생기기 전까지는 거절이 안전합니다 |
| 에이전트 작업 중 잠자기 막기 | `caffeinate` | `systemd-inhibit` | `SetThreadExecutionState` | |
| 휴지통으로 지우기 | 휴지통 | `gio trash` | 휴지통(Recycle Bin) | |
| 앱을 다시 켜도 터미널 유지 | 됨 | 됨 | 안 됨 | 터미널 호스트에 Unix 소켓과 프로세스 사이 터미널 넘기기가 필요합니다 |
| 페이지 대화상자 카드(`alert`·`confirm`·`prompt`, `browser dialog`) | 됨 | 엔진 기본 | 엔진 기본 | WKWebView UI 델리게이트에 걸어 씁니다. 다른 엔진은 자기 대화상자를 띄웁니다 |
| 디자인 모드 | 됨 | 안 됨 | 안 됨 | 따로 떨어진 스크립트 세계에서 도는데, 다른 웹뷰에는 그것이 없습니다 |
| `browser screenshot` | 됨 | 안 됨 | 안 됨 | WKWebView 스냅숏 호출을 씁니다 |
| 브라우저 확장 | macOS 15.4+ | 안 됨 | 안 됨 | WKWebExtension을 씁니다 |
| 패스키 | 서명한 빌드 | 엔진 기본 | 엔진 기본 | 앱의 서명된 권한이 필요합니다 |
| 알림 단추와 눌러서 이동 | 됨 | 일반 알림 | 일반 알림 | macOS 알림 센터를 씁니다 |
| 알림 소리 스위치 | 있음 | 숨김 | 숨김 | 그곳에서는 운영체제 알림 설정이 정합니다 |
| 권한 페이지(카메라, 마이크, 디스크) | 있음 | 필요 없음 | 필요 없음 | 앱마다 묻는 것은 macOS뿐입니다 |
| 메뉴 막대, 정보 창, Dock 아이콘 | 있음 | 없음 | 없음 | macOS의 개념입니다 |
| 시스템 언어 순서 | 시스템 목록 | `LANG` | `LANG` | |
| 브라우저 안전한 렌더링 | 없음 | 설정 | 없음 | WebKitGTK 우회책입니다. [브라우저](Browser-ko.md#linux-렌더링)를 보세요 |

## 필요한 것

- Linux: glibc 2.39 이상과 WebKitGTK 4.1. 앱이 WebKitGTK에 링크되어 있어 없으면 켜지지 않고, 설치 스크립트가 먼저 확인합니다. [시작하기](Getting-Started-ko.md)를 보세요.
- 에이전트 통합에는 zsh, bash, sh 중 하나가 필요합니다.

[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
[^install]: [src/update/install.rs](../../src/update/install.rs)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
