---
type: Guide
title: "컴퓨터 제어"
description: "에이전트가 Mac의 다른 앱을 보고 쓰게 하는 법. 켜기, 앱 허락하기, 멈추기, 표시에 답하기, 막아 둔 것을 다뤄요."
tags: [agents, security, macos]
generated: { by: "claude-code/claude-opus-5-6", at: "2026-12-27T12:00:00Z" }
sources:
  - id: engine
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/engine.rs
    title: "src/computer/engine.rs"
  - id: rules
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/rules.rs
    title: "src/computer/rules.rs"
  - id: identity
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer/mac_identity.rs
    title: "src/computer/mac_identity.rs"
  - id: link
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/computer_link.rs
    title: "src/computer_link.rs"
---

[English](Computer-Use.md) | 한국어

# 컴퓨터 제어

에이전트에게 Mac의 다른 앱을 맡기는 법과 멈추는 법을 알려 드려요. 직접 켜기 전에는 꺼져 있어요. Linux와 Windows에서는 아직 쓸 수 없어요.

예: Claude Code에게 메모 앱의 목록을 옮겨 달라고 해요. 에이전트가 그 앱을 요청해요. **허용**을 누르면 목록을 읽어요. 그동안 하던 일을 계속할 수 있어요.

## 켜기

1. **설정 › 권한 › 컴퓨터 제어**를 여세요.
2. 값을 고르세요.

| 값 | 동작 |
|---|---|
| **끔**(기본) | 에이전트가 다른 앱을 보거나 쓰지 못해요 |
| **켬, 매번 허락** | 에이전트마다, 앱마다 직접 허락해요 |
| **켬, 허락 없이** | 에이전트가 앱을 바로 써요. 고르면 경고가 먼저 나와요 |

3. 시스템 설정의 **개인정보 보호 및 보안 › 손쉬운 사용**이 열려요. **cozzle Computer Use**를 켜세요. 마지막 값이면 **cozzle Computer Use (No Questions)**를 켜세요.

다시 켜도 값이 그대로예요. 이 값은 cozzle 파일이 아니라 macOS가 보관해요. 그래서 다른 프로그램이 대신 켤 수 없어요.[^identity] 낮추려면 cozzle에서 다른 값을 고르세요. 바로 적용돼요.

**창 그림**은 선택 사항이에요. 없으면 에이전트가 글자만 읽어요. macOS 14와 **화면 기록** 권한이 필요해요.

## 앱 허락하기

cozzle 창이 다른 앱 위에 떠요. 어떤 에이전트가 어떤 앱을 왜 쓰려는지 보여 줘요.

- **허용**은 그 에이전트와 그 앱에만 통해요.
- 끝나는 때: 30분이 지났을 때, 10분 동안 쓰지 않았을 때, 에이전트나 탭이나 앱이 닫혔을 때, 화면이 잠겼을 때, **멈춤**을 눌렀을 때.
- 마우스, 트랙패드, 키보드로 직접 누르세요. 프로그램이 만든 클릭은 통하지 않아요. 원격 조종 도구나 음성 도구로는 허락할 수 없어요.
- 에이전트가 권한 확인 없이 도는 모드여도 물어요.

어떤 동작은 할 때마다 다시 물어요.[^rules]

- 보내기, 게시, 구매, 삭제, 공유, 설치, 로그아웃, 동의 버튼과 메뉴
- 이름이 없는 버튼
- 대화상자의 다른 버튼
- 입력 칸의 Enter

**켬, 허락 없이**에서도 똑같이 물어요.

## 에이전트 멈추기

에이전트가 앱을 쓰는 동안 화면 위쪽에 cozzle 막대가 보여요.

- 막대의 **멈춤**을 누르세요. 어느 앱에서든 `⌃⌥Esc`를 눌러도 돼요. cozzle이 멈춰 있어도 통해요.
- 사람의 손이 먼저예요. 그 앱을 직접 쓰는 동안 에이전트는 기다려요.

## 앱 위의 표시

에이전트는 허락받은 앱 위에 상자, 화살표, 이름표를 그릴 수 있어요. 브라우저에서와 같아요. 표시는 창을 따라다녀요. 다른 창에 가리면 함께 가려져요. 클릭은 막지 않아요.

- 표시 하나는 **×**로 지워요. 모두 지우려면 막대의 **표시 지우기**를 누르세요. 에이전트에게도 알려 줘요.
- 표시에 질문이 붙을 수 있어요. 글을 적거나 보기에서 고르세요. 답은 에이전트에게 가요. 답은 허락이 아니에요. 허락은 cozzle 창에서 따로 물어요.
- 그곳에 비밀번호를 적지 마세요. 비밀번호를 묻는 질문은 알아볼 수 있으면 cozzle이 거절해요.

## 막아 둔 것

| 앱 | 에이전트가 할 수 있는 일 |
|---|---|
| 비밀번호 관리자, 키체인, 시스템 설정, 보안 창, cozzle | 없음 |
| 터미널, 코드 편집기, 브라우저, 스크립트·자동화 도구, 원격 데스크톱, 가상 머신 | 없음 |
| Apple 인증서로 서명하지 않은 앱(직접 만든 앱 등) | 없음 |
| Finder, App Store, 지갑, 활성 상태 보기 | 보기만 |
| 그 밖의 앱 | 보기. 허락하면 쓰기도 |

cozzle은 앱의 이름이 아니라 서명을 봐요.[^rules] 비밀번호 칸은 읽거나 채우거나 찍지 않아요. 그 칸이 보이는 동안에는 그림을 찍지 않아요.

## 지키는 방법

- **따로 둔 도우미.** cozzle 터미널 속 프로그램은 cozzle의 권한을 물려받아요. 그래서 권한은 `cozzle.app` 안의 작은 앱이 가져요. 허락도 이 앱이 직접 물어요. 자기가 속한 cozzle의 요청만 받아요.[^identity]
- **가짜 입력 없음.** 도우미는 허락받은 앱의 손쉬운 사용 동작만 써요. 키 입력, 클릭, 포인터 이동을 만들지 않아요. 그래서 다른 앱이나 시스템 창의 버튼을 누르지 못해요.
- **저장 없음.** 그림은 허락이 끝나면 지워요. [감사 기록](For-Organizations-ko.md#감사-기록)에는 앱과 동작 종류만 남아요. 글, 버튼 이름, 답은 남지 않아요.
- **다른 곳의 에이전트는 제외.** 컨테이너, 원격 워크스페이스, SSH 탭의 에이전트는 쓸 수 없어요.

## 한계

- 버튼은 이름과 다른 일을 할 수도 있어요. 그때는 cozzle이 알 수 없어요. 에이전트의 계획을 확인하세요.
- 비밀번호 보기를 켜면 그 칸은 보통 글 칸과 같아져요.
- 화면 속 글이 에이전트를 속일 수 있어요. **켬, 허락 없이**에서는 알아챌 기회가 적어요.
- 이미 손쉬운 사용 권한을 가진 앱은 cozzle 없이도 Mac을 조작할 수 있어요. 그 목록을 가끔 확인하세요.
- 손쉬운 사용을 지원하지 않는 앱은 쓸 수 없어요. 게임과 그림판이 대부분 그래요.

## 안 될 때

| 메시지 | 할 일 |
|---|---|
| macOS가 권한을 거뒀어요 | 값을 다시 고르세요. 직접 만든 빌드처럼 cozzle의 서명이 바뀌면 생겨요 |
| macOS에 예전 권한이 남아 있어요 | **시스템 설정 › 개인정보 보호 및 보안 › 손쉬운 사용**에서 그 항목을 끄세요. 그동안 cozzle은 그 권한을 쓰지 않아요 |
| cozzle이 손쉬운 사용 권한을 가지고 있어요 | 그 목록에서 **cozzle**을 빼세요. 그대로 두면 터미널 속 모든 프로그램이 묻지 않고 앱을 쓸 수 있어요 |
| 조직에서 관리해요 | 조직이 [`computerUse`](For-Organizations-ko.md#키)로 껐어요 |

명령은 [cozzle 명령](Cozzle-CLI-ko.md#컴퓨터의-다른-앱)에 있어요.

[^identity]: [src/computer/mac_identity.rs](../../src/computer/mac_identity.rs), [src/computer_link.rs](../../src/computer_link.rs)
[^rules]: [src/computer/rules.rs](../../src/computer/rules.rs)
