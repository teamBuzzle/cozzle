---
type: Reference
title: "지원 플랫폼"
description: "macOS, Linux, Windows에서 되는 것과 macOS에서만 되는 기능의 까닭을 다뤄요."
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

Linux나 Windows에서 cozzle을 쓰거나, 세 운영체제가 섞인 팀에 들이려는 사람을 위한 페이지예요. Linux와 Windows도 1급 지원이에요. ✓는 그 기능이 같은 방식이나 그 운영체제의 같은 목적 기능으로 된다는 뜻이에요. 빠진 것마다 이유를 한 줄로 적었어요.

CI는 macOS·Linux(x86_64)·Windows(x86_64)에서 cozzle을 빌드한 뒤 테스트해요. `main`에 올라오는 커밋과 풀 리퀘스트마다, 그리고 매주 한 번 돌아요.[^ci] 매일 쓰는 곳은 macOS예요.

## 운영체제별 지원

| 기능 | macOS | Linux | Windows | 방법, 또는 안 되는 까닭 |
|---|---|---|---|---|
| 터미널, 에이전트, Git, 파일, 편집기, 찾기, 브라우저 탭, 에이전트 브라우저 명령 | ✓ | ✓ | ✓ | |
| 관리 정책과 감사 기록 | ✓ | ✓ | ✓ | 구성 프로필, `/etc/cozzle/policy.json`(root 소유), `HKLM\Software\Policies\Buzzle\cozzle` |
| **지금 업데이트**(서명된 체크섬과 버전 확인) | ✓ | ✓ | ✓ | 앱이나 실행 파일 둘을 바꿔요.[^install] cozzle이 쓸 수 없는 폴더면 내려받기를 열어요. `.deb`·`.rpm`으로 설치했으면 터미널 탭에서 `apt`나 `dnf`를 실행해요. cozzle 저장소를 추가하지 않았으면 릴리스 페이지를 열어요 |
| 로그인 정보 저장 | ✓ | ✓ | ✓ | macOS는 키체인, 그 밖에는 암호화한 보관함을 써요. 그곳의 비밀번호 저장소는 내가 실행한 어떤 프로그램이든 읽을 수 있기 때문이에요. [보안과 개인정보](Security-and-Privacy-ko.md#linux와-windows의-로그인-정보)를 보세요[^vault] |
| 사이드바의 Claude Code 백그라운드 세션 | ✓ | ✓ | ✗ | Windows에서는 터미널 앞에 어떤 프로그램이 있는지 cozzle이 볼 수 없어요. [AI 에이전트](AI-Agents-ko.md#백그라운드-세션-보기)를 보세요 |
| 권한 확인 없이 도는 에이전트는 바로 허용 | ✓ | ✓ | 일부 | Windows에서는 Claude Code의 `cozzle` 명령과, 요청이 cozzle에 온 백그라운드 서브 에이전트만 돼요. [AI 에이전트](AI-Agents-ko.md#그-모드에서는-cozzle-카드-건너뛰기)를 보세요 |
| 에이전트 작업 중 잠자기 막기 | ✓ | ✓ | ✓ | `caffeinate`, `systemd-inhibit`, `SetThreadExecutionState` |
| 휴지통으로 지우기 | ✓ | ✓ | ✓ | 휴지통, `gio trash`, 휴지통(Recycle Bin) |
| 동영상 재생 | ✓ | ✓ | ✓ | 시스템 웹뷰가 재생해요. 그래서 되는 형식이 서로 달라요. [동영상 재생하기](File-Editor-ko.md#동영상-재생하기)를 보세요. Linux와 Windows에서는 재생 화면을 손으로 확인하지 못했어요 |
| 알림 | ✓ | ✓ | ✓ | 알림 센터, `notify-send`, 시스템 토스트 |
| 알림을 눌러 이동, 거부 버튼 | ✓ | ✓ | ✓ | Linux는 알림 동작을 써요. Windows 토스트는 cozzle이 내 사용자에게만 등록한 `cozzle:` 링크를 열어요. 설치 프로그램은 필요 없어요. [사이드 패널](Side-Panels-ko.md#알림) 참고 |
| 알림 소리 스위치 | ✓ | — | — | 필요 없음: 그곳에서는 운영체제 알림 설정이 소리를 정해요 |
| 알림 묶기 | ✓ | — | — | 그곳에서는 시스템이 알림을 정리해요. [사이드 패널](Side-Panels-ko.md#알림)을 보세요 |
| [컴퓨터 제어](Computer-Use-ko.md)(에이전트가 다른 앱 쓰기) | ✓ | ✗ | ✗ | macOS의 손쉬운 사용으로 먼저 만들었어요. 다른 곳에서는 설정과 `cozzle computer`가 쓸 수 없다고 알려요. 창 그림은 macOS 14부터 돼요 |
| 권한 페이지(카메라, 마이크, 디스크) | ✓ | — | — | 필요 없음: 앱마다 묻는 것은 macOS뿐이에요 |
| 앱을 다시 켜도 터미널 유지 | ✓ | ✓ | ✓ | 터미널 호스트가 셸을 쥐어요. Windows에서는 셸의 ConPTY를 쥐어요. 요청은 AF_UNIX 소켓(Windows 10 1803 이상)으로 받아요. [터미널](Terminal-ko.md#다시-켜도-살아-있는-터미널) 참고 |
| 에이전트가 로그인 정보를 쓰기 전 묻는 카드 | ✓ | ✓ | ✓ | cozzle이 페이지 위에 그려요. 마우스로 눌러야만 허락돼요 |
| 페이지 대화상자 카드(`alert`·`confirm`·`prompt`, `browser dialog`) | ✓ | ✓ | ✓ | macOS는 WKWebView UI 델리게이트로, Linux는 WebKitGTK `script-dialog` 신호로 받아요. Windows는 WebView2의 대화상자를 끈 뒤 `ScriptDialogOpening`으로 받아요. Linux에서 페이지를 떠날지 묻는 대화상자는 엔진이 띄워요 |
| 웹 페이지나 동영상 위의 짧은 알림, 업데이트 카드, 도움말 풍선 | ✓ | ✓ | 일부 | Windows에서는 알림이 떠 있는 동안 페이지가 숨어요. 업데이트 카드는 왼쪽 사이드바 아래쪽에 나와요. 도움말 풍선은 페이지와 겹치는 곳에서 가려질 수 있어요 |
| 연 페이지와 이어진 채 그 위에 뜨는 팝업 | ✓ | ✓ | ✓ | macOS(두 엔진의 탭 모두)와 Linux는 페이지의 `window.open` 호출 안에서 팝업의 페이지를 만들어요. Linux에서 크기나 자리를 정하지 않은 팝업은 연 페이지와 이어진 탭으로 열려요. WebKitGTK가 그런 팝업을 새 탭과 구별해 주지 않기 때문이에요. Windows에서는 cozzle이 탭을 만들어 새 창으로 넘길 때까지 페이지가 기다려요. Windows의 웹뷰는 cozzle이 그린 것을 덮어요. 그래서 팝업이 떠 있는 동안 아래 페이지를 숨겨요. [브라우저](Browser-ko.md#팝업)를 보세요 |
| 비밀번호 저장 막대 | ✓ | ✓ | ✓ | 입력한 비밀번호를 따로 떨어진 스크립트 세계(Linux는 WebKitGTK 스크립트 세계, Windows는 DevTools 격리 세계)에서 읽어요. 페이지 스크립트와 에이전트 `eval`이 함께 쓰는 페이지 세계에서는 읽지 않아요 |
| 디자인 모드 | ✓ | ✓ | ✓ | 따로 떨어진 스크립트 세계에서 돌아가요. 페이지 세계에서는 페이지가 고른 요소를 꾸며 낼 수 있어요 |
| `browser screenshot` | ✓ | ✓ | ✓ | WKWebView와 WebKitGTK의 스냅숏 호출, WebView2 DevTools 캡처를 써요. Linux의 `--full`은 보이는 화면을 찍어 이어 붙여요 |
| 브라우저 확장 | ✓ (15.4+) | ✗ | ✓ | WKWebExtension, WebView2 프로필 확장을 써요. 툴바 팝업을 여는 **열기** 버튼은 macOS에만 있어요. WebView2에는 팝업을 여는 호출이 없어요. WebKitGTK는 브라우저 확장을 읽지 못해요. 그 확장은 페이지 프로세스에 읽어 들이는 네이티브 라이브러리뿐이에요 |
| 패스키 | ✗ (Developer ID 빌드만) | 엔진 | 엔진 | macOS에서는 Apple이 Developer ID에만 내주는 권한이 필요해요. 지금 릴리스에는 그 권한이 없어요. Linux와 Windows는 웹뷰 자체 지원을 따라요 |
| Chromium 탭(선택) | Apple 실리콘 | — | — | Apple 실리콘에서만 확인했어요. 다른 곳에서는 설정이 보이지 않아요. `browser engine`도 쓸 수 없다고 알려요 |
| 메뉴 막대, 정보 창, Dock 아이콘 | ✓ | — | — | macOS의 개념이에요. 같은 명령은 명령 팔레트와 단축키에 있어요 |
| 시스템 언어 순서 | ✓ | ✓ | ✓ | 시스템 목록, `LANG` |
| 브라우저 안전한 렌더링 | — | ✓ | — | WebKitGTK 우회책이에요. [브라우저](Browser-ko.md#linux-렌더링)를 보세요 |

✓ 됨, ✗ 없음, — 그 운영체제에는 필요 없음.

## 필요한 것

- macOS: 12 이상. 브라우저 별도 세션은 macOS 14, 브라우저 확장은 macOS 15.4부터 돼요.
- Linux: glibc 2.39 이상과 WebKitGTK 4.1. WebKitGTK가 없으면 앱이 켜지지 않아요. 설치 스크립트가 먼저 확인해요. `.deb`는 Ubuntu 24.04·26.04와 Debian 13에서, `.rpm`은 Fedora 44·45에서 시험해요. [시작하기](Getting-Started-ko.md#apt-dnf로-설치하기-linux)를 보세요.
- 에이전트 통합에는 zsh, bash, sh 중 하나가 필요해요.

[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
[^install]: [src/update/install.rs](../../src/update/install.rs)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
