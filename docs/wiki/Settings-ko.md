---
type: Reference
title: "설정"
description: "cozzle 설정 항목과 기본값, 설정 파일, cozzle이 쓰는 그 밖의 파일을 정리해요."
tags: [settings]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: app
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/app.rs
    title: "src/app.rs"
  - id: settings_view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings_view.rs
    title: "src/settings_view.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: lsp
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/lsp/servers.rs
    title: "src/lsp/servers.rs"
---

[English](Settings.md) | 한국어

# 설정

cozzle 설정 항목과 기본값, 설정 파일을 정리한 레퍼런스예요.

오른쪽 패널 위의 톱니 버튼이나 `⌘,`(macOS 밖 `Ctrl+Shift+,`)로 열어요. 왼쪽에 **일반**, **에이전트**, **터미널**, **브라우저**, **언어 서버**, **확장**, **단축키**, **권한** 분류가 있어요. 오른쪽 패널이 좁으면 아이콘만 보이고, 마우스를 올리면 이름이 나와요. 바꾸는 즉시 저장돼요.[^app] 단축키·확장·언어 서버 설정은 모든 프로젝트에 적용돼요.

- 맨 위 **설정 찾기**에 입력하면 모든 분류에서 맞는 설정을 모아 보여 줘요. 이름과 `terminalFontSize` 같은 `settings.json` 키로 찾아요. 설정에 포커스가 있을 때 `⌘F`를 누르면 찾기 칸으로 가요.
- 잘 바꾸지 않는 설정은 분류 끝 **고급** 아래 접혀 있어요. 누르면 펼쳐져요.
- 이름 옆 ⓘ에 마우스를 올리면 긴 설명이 나와요.
- `Tab`·`Shift+Tab`으로 컨트롤 사이를 옮기고, `Space`나 `Enter`로 눌러요. 고르기 단추에서는 메뉴가 열려요.

## 내 설정과 프로젝트 값

설정은 모든 프로젝트에 저장하거나, 지금 연 프로젝트에만 저장할 수 있어요. 실제 값은 조직 정책, 프로젝트 값, 모든 프로젝트에 저장한 내 값, 기본값 순으로 앞서요.[^settings]

| 정하는 곳 | 파일 | 쓰임 |
|---|---|---|
| 조직 | 관리 정책 | 모든 프로젝트. [조직에서 쓰기](For-Organizations-ko.md) |
| 프로젝트 | `<프로젝트 폴더>/.cozzle/settings.json` | 지금 연 프로젝트(워크스페이스)에만, 파일에 든 키만 |
| 나 | `~/.config/cozzle/settings.json` | 모든 프로젝트에서, 프로젝트 값이 없는 항목에 |

- 각 줄에는 지금 실제로 쓰이는 값이 보여요.
- 프로젝트가 열려 있으면 설정 맨 위에 **전체에 저장 | 프로젝트에 저장**이 있어요. 처음에는 **전체에 저장**이고, 연 프로젝트마다 따로 골라요. **프로젝트에 저장**에 포인터를 올리면 쓰는 파일이 보여요.
- **프로젝트에 저장**을 고르면 프로젝트 파일에 둘 수 있는 설정은 `.cozzle/settings.json`에 저장해요. 둘 수 없는 설정은 그대로 모든 프로젝트에 저장하고, 그 줄에 **전체에만 저장**이 붙어요.
- 값이 프로젝트 파일에서 온 줄에는 폴더 아이콘과 프로젝트 이름, **되돌리기**가 붙어요. **되돌리기**(**전체 값 사용**)는 프로젝트 파일에서 그 키를 지워요. **전체에 저장**인 채로 그 줄을 바꾸면 모든 프로젝트 값에 저장하고, 프로젝트 값이 여전히 앞서므로 **프로젝트 값이 계속 적용됨**이 붙어요.
- `.cozzle/settings.json`은 첫 프로젝트 값을 저장할 때 생기고, 그때 **.cozzle/settings.json 만듦**과 **보기**가 잠깐 보여요. **보기**는 파일을 편집 탭으로 열어요. 팀이 함께 쓸 수 있게 `.gitignore`에 넣지 않아요.
- 열린 터미널과 브라우저는 자기 프로젝트의 값을 써요. 파일을 밖에서 고치면 몇 초 안에 다시 읽어요.
- 두 파일 모두 `//`·`/* */` 주석과 닫는 괄호 앞 쉼표를 받아요.

프로젝트 파일은 저장소에 들어 있어 다른 사람이 만들 수 있으므로, 받는 항목을 제한해요.

| 구분 | 항목 |
|---|---|
| 어떤 값이든 받음 | 터미널 글꼴·글자 크기·굵기·줄 간격·색 테마·커서 모양·커서 깜빡임·선택하면 복사·벨·스크롤 속도·새 탭 폴더·스크롤백, 브라우저 검색 엔진·새 탭 화면 크기·확대 비율, 사용량 표시, 커서 줄의 커밋 정보, 줄 끝에 문제 보기 |
| 조직에서 관리함 | 조직 정책이 정한 줄은 정해진 값을 보이고 바꿀 수 없으며 **조직에서 관리함**이 붙어요. 정책은 두 파일보다 앞서요. [조직에서 쓰기](For-Organizations-ko.md) |
| 더 안전한 값만 받음 | 권한 확인 없이 실행·권한 확인 없이 도는 에이전트는 바로 허용은 끄기만, 여러 줄 붙여넣기 확인·실행 중이면 닫기 확인·에이전트가 로그인 정보를 쓸 때 묻기는 켜기만. **프로젝트에 저장**인 채로 반대쪽으로 바꾸면 모든 프로젝트에 저장하고 프로젝트 값을 지우며, **전체에 저장함**이 붙어요 |
| 전체에만 저장 | 언어, 셸·셸 인자, 새 탭 시작 페이지, 새 창 링크, 안전한 렌더링, 작업 중 잠자기 막기, 컨테이너 이미지·컨테이너 네트워크, 시스템 알림과 그 종류·소리·묶기, 업데이트 자동 확인과 확인 시각, 단축키, 확장 |

- 받지 않는 키가 파일에 있으면 무시하고 알림으로 알려요. 읽지 못하는 파일은 통째로 무시하고, 화면에서 덮어쓰지도 않아요.
- `.cozzle` 폴더나 설정 파일이 심볼릭 링크면 읽지도 쓰지도 않아요.

에이전트는 `cozzle settings`로 설정을 읽고 바꿔요. 보호를 약하게 하거나 무엇을 실행할지 정하는 변경은 요청 카드에서 답을 기다리고, 에이전트가 바꾼 것은 모두 알림에 남아요. [cozzle 명령](Cozzle-CLI-ko.md#설정-바꾸기)을 보세요.

## 일반

| 항목 | 기본값 | 설명 |
|---|---|---|
| 언어 / Language | 시스템 설정 따르기 | cozzle 창과 메뉴 막대의 언어예요. 시스템 설정 따르기, 한국어, English, 日本語, 简体中文, Español, Português (Brasil), Deutsch, Français 가운데 골라요. 시스템 설정 따르기는 macOS 언어 순서(시스템 설정 > 일반 > 언어 및 지역)에서 처음 맞는 언어를 쓰고, 맞는 언어가 없으면 영어를 써요. 다시 켜지 않아도 바로 바뀌어요. 제목에 늘 "Language"가 있어 어느 언어에서든 찾을 수 있어요. 모든 프로젝트에서만 |
| 사용량 표시 | 남은 양 | 상태 줄 사용량 배터리가 보일 값이에요. **남은 양**은 남은 만큼, **사용한 양**은 쓴 만큼 차요. 도움말 풍선에 어느 쪽인지 적혀요. [AI 에이전트](AI-Agents-ko.md#사용량컨텍스트-표시) |
| 업데이트 자동 확인 | 켜짐 | 켜고 10초 뒤와 6시간마다 GitHub Releases에서 새 버전을 확인해요(ⓘ). 꺼도 메뉴의 **업데이트 확인…**은 돼요. [보안과 개인정보](Security-and-Privacy-ko.md#밖으로-나가는-네트워크-요청)[^update] |
| 자동 확인 시각 | 아무 때나 | 시각(00:00~23:00)을 고르면 켤 때와 6시간마다 확인하지 않고, cozzle이 켜져 있을 때 그 시각에 하루 한 번 확인해요. 설정 파일에서는 `updateHour`(`0`~`23`)예요. 조직이 시각을 고정할 수 있어요. [조직용](For-Organizations-ko.md)을 보세요 |
| 커서 줄의 커밋 정보 보기 | 켜짐 | **편집기** 묶음에 있어요. 편집 탭에서 커서가 있는 줄 끝에 그 줄 커밋의 작성자, 시간, 요약을 보여 줘요. [파일 편집기](File-Editor-ko.md#커서-줄의-커밋-정보) |
| 줄 끝에 문제 보기 | 켜짐 | **편집기** 묶음에 있어요. 줄마다 가장 심각한 문제의 첫 줄을 그 줄 끝에 보여 줘요. [파일 편집기](File-Editor-ko.md#문제) |
| 저장할 때 서식 정리 | 켜짐 | **편집기** 묶음에 있어요. 신뢰한 폴더에서 프로젝트에 서식 도구 설정이 있으면(Go 파일은 늘) 저장할 때 먼저 그 도구로 서식을 정리하고 저장해요. 설정이 없으면 쓴 그대로 저장해요. [파일 편집기](File-Editor-ko.md#저장) 참고. 사용자 설정 파일에서만 정해요 |
| Vim 키 | 꺼짐 | **편집기** 묶음에 있어요. 파일 편집 탭에서 Vim 키를 써요. 상태 표시줄에 모드가 보여요. [파일 편집기](File-Editor-ko.md#vim-키) 참고 |
| 실행 중인 에이전트가 없을 때 | Claude Code | **편집기** 묶음에 있어요. 워크스페이스에 도는 세션이 없을 때 **에이전트로 고치기**와 **에이전트에게 묻기**에 답할 에이전트: Claude Code, Codex, **매번 묻기**. 고른 것이 없으면 설치된 쪽을 써요. 모든 프로젝트에서만. [파일 편집기](File-Editor-ko.md#에이전트로-고치기와-에이전트에게-묻기) |
| 남길 체크포인트 | 50 | 설정 화면에는 없고 파일에만 적어요. 키는 `checkpointLimit`(1–1000). 워크스페이스마다 남길 에이전트 차례 [체크포인트](Side-Panels-ko.md#체크포인트) 수이고, 오래된 것부터 지워요. 모든 프로젝트에서만 |
| 에이전트 시간 한도 | 180 | 설정 화면에는 없고 파일에만 적어요. 키는 `editorAgentTimeout`, 초 단위(30–1800). 한 번 돌리는 **에이전트로 고치기**·**에이전트에게 묻기**가 이보다 오래 걸리면 멈춰요. 모든 프로젝트에서만 |
| 시스템 알림 | 켜짐 | **알림** 묶음에 있어요. 알림을 운영체제 알림 센터에도 띄워요. 아래 **알림 테스트** 줄의 **보내기**로 확인해요. [알림](Side-Panels-ko.md#알림) |
| 입력이 필요할 때 | 켜짐 | **알림** 묶음에 있어요. 에이전트가 권한을 묻거나 답을 기다리면 시스템 알림을 띄워요. 키는 `notifyNeedsInput` |
| 차례를 마쳤을 때 | 켜짐 | 에이전트가 차례를 마치면 시스템 알림을 띄워요. 키는 `notifyTurnDone` |
| 실패했을 때 | 켜짐 | Git 작업이나 파일 저장처럼 무언가 실패하면 시스템 알림을 띄워요. 키는 `notifyFailed` |
| 소리 | 켜짐 | 시스템 알림과 함께 알림 소리를 내요. macOS에서만 보이고, 다른 운영체제에서는 시스템 알림 설정을 따라요. 키는 `notificationSound` |
| 묶기 | 워크스페이스마다 | 알림 센터가 cozzle 알림을 묶는 방법이에요: 워크스페이스마다, 탭마다, 하나로. 새 알림부터 바뀌어요. macOS에서만 보여요. 키는 `notificationGrouping`(`workspace`, `tab`, `app`). [알림](Side-Panels-ko.md#알림) |

## 에이전트

| 항목 | 기본값 | 설명 |
|---|---|---|
| 감사 기록 | 꺼짐 | 에이전트 동작을 이 컴퓨터의 `~/.config/cozzle/audit.jsonl`에 남겨요(한 줄에 JSON 이벤트 하나). 키 `auditLog`, 파일 `auditLogPath`. [조직에서 쓰기](For-Organizations-ko.md#감사-기록) |
| 권한 확인 없이 실행 | 꺼짐 | cozzle 터미널에서 직접 입력한 Claude Code·Codex를 권한 확인 없이 돌려요. 열린 터미널에서도 다음 실행부터 적용. [AI 에이전트](AI-Agents-ko.md#권한-확인-없이-실행) |
| 권한 확인 없이 도는 에이전트는 바로 허용 | 켜짐 | 에이전트가 권한 확인 없이 도는 동안 파일·Git·PR 요청을 카드 없이 허용하고 알림에 남겨요. [AI 에이전트](AI-Agents-ko.md#그-모드에서는-cozzle-카드-건너뛰기) |
| Codex 스킬 | — | **설치**·**업데이트**를 누르면 cozzle 안내 스킬을 `~/.codex/skills/cozzle`에 넣어요. cozzle이 만든 폴더만 고쳐요. [AI 에이전트](AI-Agents-ko.md#자동으로-붙는-것) |
| Gemini CLI 확장 | — | **설치**·**업데이트**·**제거**로 `~/.gemini/extensions/cozzle`의 cozzle 안내를 다뤄요. cozzle이 만든 폴더만 고쳐요. [AI 에이전트](AI-Agents-ko.md#다른-터미널-에이전트) |
| 에이전트 | — | cozzle이 알아보는 에이전트마다 지원하는 것(상태, 알림, 이어 열기, cozzle 안내, 확인 생략)과 설치 여부. [AI 에이전트](AI-Agents-ko.md#다른-터미널-에이전트) |
| 작업 중 잠자기 막기 | 켜짐 | Claude Code·Codex가 일하는 동안(답을 기다릴 때는 빼고) 화면이 꺼지거나 잠들지 않게 하고, 멈춘 뒤 30초에 풀어요. [AI 에이전트](AI-Agents-ko.md#작업-중-잠자기-막기) |
| 고급 › 컨테이너 › 컨테이너 이미지 | — | 저장소의 `.devcontainer/devcontainer.json`이 이미지를 정하지 않았거나 **설정의 이미지 쓰기**를 골랐을 때 **컨테이너에서 새 에이전트**가 쓰는 이미지예요. 키 `containerImage`. 전체에만 저장. [컨테이너 안의 에이전트](Agent-Containers-ko.md#필요한-것) |
| 고급 › 컨테이너 › 컨테이너 네트워크 | 켬 | **끔**으로 두면 에이전트 컨테이너를 네트워크 없이 시작해요. 키 `containerNetwork`(`on`, `off`). 전체에만 저장. [컨테이너 안의 에이전트](Agent-Containers-ko.md#무엇이-막히나) |

## 터미널

맨 위에 **Ghostty 설정 따르기**가 있어요. [터미널](Terminal-ko.md)을 보세요. 글꼴·모양·동작 묶음은 열린 터미널에 바로 들어가요. 셸·셸 인자·스크롤백은 **고급** 아래에 있고 새 탭부터 적용돼요.[^settings]

| 묶음 | 항목 | 기본값 | 고를 수 있는 값 |
|---|---|---|---|
| 글꼴 | 글꼴 | 기본 | 설치된 고정폭 글꼴 |
| 글꼴 | 글자 크기 | 13 | 9~24, `−`·`+`로 1씩 |
| 글꼴 | 굵기 | 보통 | 보통, 가늘게, 중간, 굵게 |
| 글꼴 | 줄 간격 | 1.0 | 1.0~2.0, 0.1씩 |
| 모양 | 색 테마 | 어둡게 | 어둡게, 밝게, 검정 |
| 모양 | 커서 모양 | 프로그램 설정 | 프로그램 설정, 블록, 세로줄, 밑줄 |
| 모양 | 커서 깜빡임 | 켜짐 | |
| 동작 | 선택하면 복사 | 꺼짐 | |
| 동작 | 여러 줄 붙여넣기 확인 | 켜짐 | 줄마다 바로 실행될 수 있는 붙여넣기를 물어요 |
| 동작 | 실행 중이면 닫기 확인 | 켜짐 | 프로그램이 도는 탭은 한 번 더 닫아야 닫혀요 |
| 동작 | 새 탭 폴더 | 워크스페이스 루트 | 워크스페이스 루트, 지금 탭 폴더, 홈 |
| 동작 | 벨 | 끔 | 끔, 소리, 화면 깜빡임 |
| 동작 | 스크롤 속도 | 1× | 0.25×, 0.5×, 0.75×, 1×, 1.5×, 2×, 3×, 5×. 1×이면 트랙패드는 움직인 만큼, 바퀴는 한 칸에 세 줄 움직여요. 키는 `terminalScrollMultiplier`이고, 파일에는 0.1부터 10까지 아무 값이나 쓸 수 있어요 |
| 고급 › 셸 | 셸 | 로그인 셸 | 로그인 셸, `/etc/shells`의 셸. 고르면 **셸 인자** 칸이 생겨요 |
| 고급 › 셸 | 스크롤백 | 기본 (10MB) | 기본 (10MB), 1천 줄, 1만 줄, 10만 줄 |

### SSH 로그인

**터미널 → SSH 로그인**에 접속하는 서버를 저장해요. 줄마다 **연결**과 **SFTP**, **테스트**, **고치기**, **지우기** 아이콘이 있어요. 아이콘에 포인터를 올리면 이름이 나와요. **SFTP**는 [서버의 파일](Workspaces-and-Tabs-ko.md#서버-파일-주고받기)을 열어요. 저장한 로그인으로 연 탭은 다른 터미널이 그 서버에 이미 연결돼 있어도 따로 로그인해요. 원격 폴더의 패널은 가장 나중에 연 터미널의 연결을 써요.[^ssh-logins]

1. **추가**를 눌러요. **SSH 설정에서 고르기**를 누르면 `~/.ssh/config`의 `Host`로 칸을 채울 수 있어요. cozzle은 이 파일을 읽기만 해요.
2. 호스트와 사용자를 적고 로그인 방법을 골라요.
3. **저장**을 누르고 **테스트**를 눌러요. 처음에는 서버 키의 지문이 카드로 나와요. 서버의 지문과 같으면 **허용**을 눌러요. 줄에 **로그인 확인됨**이 보이면 끝이에요.

| 칸 | 값 |
|---|---|
| 이름 | 목록에 보이고 `cozzle ssh open`에 쓰는 이름 |
| 호스트, 포트, 사용자 | 서버 주소. 포트를 비우면 22 |
| 로그인 방법 | **비밀번호**, **키 파일**(암호 문구는 선택), **SSH 에이전트**. |
| 점프 호스트(선택 사항) | `user@host:port`. 내 SSH 설정, 키, 에이전트로 로그인하거나, 비밀번호를 터미널에 직접 입력해요 |

- 호스트, 포트, 사용자, 로그인 방법을 바꾸면 비밀번호를 다시 입력해요. 저장한 비밀값은 다른 서버로 옮겨 가지 않아요.
- 서버 키가 바뀐 이유를 알고 있으면 **고치기**에서 **호스트 키 잊기**를 눌러요. 다음 로그인 때 새 지문이 나와요.
- 비밀값을 두는 곳은 [보안과 개인정보](Security-and-Privacy-ko.md#저장한-ssh-로그인)에 있어요.

## 언어 서버

언어 서버는 파일 편집기에서 언어마다 코드 완성, 정의로 이동, 오류 표시를 맡는 프로그램이에요. **언어 서버** 분류의 **언어별 서버**에 언어마다 서버가 한 줄씩 있어요.[^lsp]

| 상태 | 보이는 것 |
|---|---|
| 설치됨 | 서버 경로. 열린 파일에 쓰는 동안은 **실행 중** |
| 설치 안 됨 | **설치** 단추. 아래 줄에 **설치 도구: npm**처럼 `npm`, `brew`, `rustup`, `go`, `pipx` 같은 설치 도구 |
| 설치 도구 없음 | **필요한 설치 도구**와 그 이름, 눌리지 않는 **설치**, 도구 설치 안내를 여는 **설치 방법** |
| 설치하는 중 | **설치 중…** |
| 설치 실패 | 오류 아이콘, **설치하지 못했어요**, **다시 시도** |

서버를 설치하려면:

1. 언어 옆 **설치**를 눌러요.
2. 지금 워크스페이스에 `<언어> 서버 설치` 터미널 탭이 열리고 설치 명령이 돌아가요. 출력은 그 탭에서 봐요.
3. 명령이 끝나면 그 줄에 서버 경로가 보여요. 그래도 서버를 찾지 못하면 **다시 시도**가 보여요.

- 설치 명령은 cozzle에 들어 있는 표에서만 와요. 워크스페이스의 파일로는 바꿀 수 없어요.
- 명령은 홈 폴더에서 돌아서 `.npmrc` 같은 프로젝트 파일이 끼어들지 않아요.
- 언어 서버는 신뢰한 폴더에서만 떠요. 같은 분류에 **신뢰한 폴더**(**취소**로 거두기)와 **워크스페이스 안 서버 쓰기**(기본 꺼짐)가 있어요.
- 서버는 앱의 `PATH`, 로그인 셸이 맞추는 `PATH`(뒤에서 한 번 읽어서, Dock에서 띄워도 버전 관리자로 설치한 서버를 찾음), 그리고 흔한 위치에서 찾아요: `~/.cargo/bin`, `~/.local/bin`, `~/go/bin`, `~/.npm-global/bin`, `~/.bun/bin`, `~/.volta/bin`, `~/.deno/bin`, `~/Library/pnpm`, `~/.nvm/versions/node/*/bin`(새 버전 먼저), fnm 기본 별칭, `~/.asdf/shims`, mise shims, `/opt/homebrew/bin`, `/usr/local/bin`. rustup의 `rust-analyzer` 대리 파일은 그 구성 요소가 설치되어 있을 때만 써요.
- 다른 경로의 서버를 쓰려면 `~/.config/cozzle/language.json`에 `"servers": {"rust": "/절대/경로"}`를 적어요. 화면 맨 아래에 이 경로가 적혀 있어요.

## 브라우저

| 항목 | 기본값 | 설명 |
|---|---|---|
| 검색 엔진 | Google | Google, Bing, DuckDuckGo, 네이버, 다음, 네이트, Yahoo! JAPAN, Baidu, Qwant, WEB.DE, UOL. 주소 칸에 주소가 아닌 글을 넣으면 여기서 찾아요 |
| 새 탭 시작 페이지 | 빈 페이지 | 빈 페이지, 또는 **지금 보는 주소로**. `http`·`https` 주소만 받아요 |
| 새 탭 화면 크기 | 맞춤 | 맞춤, 모바일, 태블릿, PC, TV |
| 확대 비율 | 100% | 75%, 90%, 100%, 110%, 125%, 150%, 175% |
| 새 창 링크를 기본 브라우저로 열기 | 꺼짐 | 끄면 새 창을 여는 링크·스크립트가 같은 워크스페이스의 새 브라우저 탭으로 뒤에서 열려요. 켜면 운영체제 기본 브라우저에서 열려요 |
| 브라우저 엔진 | 시스템 웹뷰 | 시스템 웹뷰나 Chromium. 다시 켠 뒤 여는 탭부터 적용돼요. Chromium은 사용자 에이전트만 바꾼 것이 아니라 요청할 때 내려받는 실제 엔진이에요. 확장과 패스키는 그 탭에서 돌지 않아요. Apple 실리콘 Mac에서만 보여요. Chromium을 고르면 **Chromium 엔진** 줄에 내려받을 용량과 **내려받기**, **제거**, **라이선스**가 보여요. 키는 `browser.engine`이에요. [브라우저](Browser-ko.md#chromium-탭-선택)를 보세요 |
| 로그인 정보 | | 저장한 로그인과 **추가**. Linux·Windows에서는 먼저 보관함 마스터 비밀번호와 **보관함 만들기** 또는 **열기**, 그리고 **잠그기**. [브라우저](Browser-ko.md#저장한-로그인) |
| 에이전트가 로그인 정보를 쓸 때 묻기 | 켜짐 | 켜고 끌 때의 차이는 ⓘ에 있어요 |
| 로그인 정보 보관함 자동 잠금 | 15분 | Linux·Windows만. 접속·채우기·저장 없이 보관함을 열어 두는 시간이에요: 15분, 1시간, 4시간, **종료·잠자기·화면 잠금 때만**. 보관함을 열어야 바꿀 수 있어요. 키 `browser.loginVaultLock`(`"15m"`, `"1h"`, `"4h"`, `"quit"`). 모든 프로젝트에서만. 파일에 더 긴 시간을 적어도 여기서 고르거나 `cozzle settings set` 요청을 카드에서 허용하기 전에는 적용하지 않아요. 보관함이 잠겨 있을 때 `cozzle settings set`으로 줄이면 파일에서만 줄어요. `cozzle settings get browser.loginVaultLock`은 실제로 적용되는 시간을 보여줘요. [브라우저](Browser-ko.md#저장한-로그인) |
| 고급 › 사이트 데이터 | | **지우기…** → **모두 지우기**. 모든 사이트의 로그인이 풀려요. [별도 브라우저 세션](Browser-ko.md#별도-세션)의 로그인도 풀려요 |
| 고급 › 안전한 렌더링 | 자동 | Linux만. 페이지가 비거나 꺼질 때 쓰는 WebKitGTK 우회책을 다음 실행부터 켜요: 자동, 켜기, 끄기. 키 `browserSafeRendering`. [브라우저](Browser-ko.md#linux-렌더링). 모든 프로젝트에서만 |

검색 엔진·시작 페이지·화면 크기·확대 비율은 고르기 단추예요.

로그인이 남는 방식은 [브라우저](Browser-ko.md#로그인-유지)에 있어요.

## 단축키

전체 단축키 목록을 이 운영체제의 키로 보여 줘요. 여기서 키를 바꾸지는 못해요. [단축키](Keyboard-Shortcuts-ko.md)

## 더할 수 있는 것

cozzle에는 앱 코드를 넓히는 플러그인 체계가 없어요. 아래 세 가지를 더할 수 있고, 그 밖의 것은 앱에 들어 있거나 에이전트로 해요.

| 더하는 것 | 위치 | 방법 |
|---|---|---|
| 기본 언어의 언어 서버 | **언어 서버** | **설치**를 누르거나, `~/.config/cozzle/language.json`에 `"servers": {"<id>": "/절대/경로"}`로 직접 만든 서버를 가리켜요. id: `rust`, `typescript`, `python`, `go`, `c`, `java`, `kotlin`, `php`, `html`, `css`, `json`, `yaml`, `bash`, 린터 `eslint`, `biome`, `ruff` |
| 브라우저 확장과 사용자 스크립트 | **확장** | 아래와 [브라우저](Browser-ko.md#확장과-사용자-스크립트)를 보세요 |
| 스니펫 | `~/.config/cozzle/snippets/<언어>.json`(내 것), `<워크스페이스>/.cozzle/snippets/<언어>.json`(프로젝트 것) | 언어 이름과 같은 파일 이름(`rust.json` 등). 같은 접두어는 나중 파일이 이겨요 |

- 구문 강조(35개 언어)와 언어 서버 표는 앱에 들어 있어요. 다른 언어의 서버나 새 구문 강조 문법은 cozzle을 고쳐야 하니 이슈로 알려 주세요([의견과 이슈](Feedback-and-Issues-ko.md)).
- 워크스페이스 파일로는 스니펫(글자만)은 더할 수 있지만 서버, 명령, 확장은 더할 수 없어요. 저장소를 열기만 해서 그 코드가 실행되는 일은 없어요.
- 디버그 어댑터 명령(debugpy, lldb-dap)은 `~/.config/cozzle/debug.json`이나 PATH에서만 찾고 저장소에서는 읽지 않아요. 저장소의 `.cozzle/launch.json`은 내가 승인한 뒤에만 실행해요. [파일 편집기](File-Editor-ko.md#디버거)를 보세요.

## 확장

브라우저 확장(폴더, `.zip`, `.crx`)과 사용자 스크립트(`.user.js`)를 설치하고, 켜고 끄고, 지워요. 추가하기 전에 무엇을 읽고 바꿀 수 있는지 보여 주고, 각 줄에도 나와요. 동의가 필요한 항목에는 스위치 대신 **확인**이 있어요. 지우기는 **삭제**를 누른 뒤 **정말 삭제**로 한 번 더 확인해요. 확장은 macOS 15.4 이상과 Windows에서 돌아가요. Linux 웹뷰는 확장을 불러오지 못해서 **이 운영체제는 확장을 지원하지 않아요**가 보여요. 어디서 도는지는 [브라우저](Browser-ko.md#확장-호환성)를 보세요.[^extensions]

## 설정 파일

사용자 설정은 `~/.config/cozzle/settings.json`(Windows는 `%USERPROFILE%\.config\cozzle\settings.json`)에 있어요. 프로젝트 파일 `.cozzle/settings.json`은 같은 모양에 덮어쓸 키만 담아요.

```json
{
  "terminalFontSize": 13.0,
  "terminalTheme": "dark",
  "terminalShell": null,
  "bypassPermissions": false,
  "bypassAutoAllow": true,
  "keepAwake": true,
  "systemNotifications": true,
  "language": "system",
  "usageDisplay": "remaining",
  "browser": {
    "searchEngine": "google",
    "startPage": null,
    "device": "fit",
    "zoom": 1.0,
    "externalLinks": false
  }
}
```

위는 일부예요. 파일에는 터미널 항목(`terminalFont`, `terminalFontWeight`, `terminalLineHeight`, `terminalCursor`, `terminalCursorBlink`, `terminalCopyOnSelect`, `terminalPasteWarning`, `terminalConfirmClose`, `terminalBell`, `terminalShellArgs`, `terminalStartDir`, `terminalScrollback`)이 모두 적혀요.

- 파일이 없으면 기본값을 써요.
- 직접 고친 파일을 읽지 못하면(JSON 오류 등) 지금 설정을 그대로 두고 **settings.json을 읽지 못해 지금 설정을 유지해요** 알림을 한 번 띄워요. 파일을 다시 읽을 수 있을 때까지 설정을 바꿔도 파일에 쓰지 않으므로 고치던 내용이 지워지지 않아요.
- 파일은 같은 폴더의 임시 파일에 다 쓴 뒤 바꿔 넣으므로, 저장 중에 꺼져도 반쯤 쓴 파일이 남지 않아요.
- 모르는 값이나 범위를 벗어난 값은 기본값이나 가장 가까운 끝값으로 맞춰요.
- 저장에 실패하면 설정 패널에 "설정을 저장하지 못했어요"와 이유가 나와요.

## cozzle이 쓰는 그 밖의 파일

| 경로 | 내용 |
|---|---|
| `<워크스페이스 루트>/.cozzle/settings.json` | 이 프로젝트 설정. [위](#내-설정과-프로젝트-값) |
| `~/.config/cozzle/session.json` | 다시 켤 때 복원할 워크스페이스·탭·화면 나누기·사이드바. [세션 복원](Getting-Started-ko.md#세션-복원) |
| `~/.config/cozzle/browser-session-cookies.plist` | 브라우저 세션 쿠키(macOS, 권한 600) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json`, `extension-consents.json` | 설치한 확장·사용자 스크립트, 꺼 둔 목록, 허용한 파일의 지문 |
| `~/.config/cozzle/language.json` | 언어 서버를 띄울 신뢰한 폴더, 워크스페이스 안 서버 허용, 서버 경로 |
| `~/.cache/cozzle/avatars-v2/` | 커밋 작성자 프로필 이미지 캐시 |
| `~/.cache/cozzle/bin-<번호>/` | cozzle 터미널용 `cozzle` 명령 링크 |

[^app]: [src/app.rs](../../src/app.rs), [src/settings_view.rs](../../src/settings_view.rs)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^ssh-logins]: [src/ssh_logins.rs](../../src/ssh_logins.rs), [src/ssh_logins_view.rs](../../src/ssh_logins_view.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^update]: [src/update.rs](../../src/update.rs)
[^lsp]: [src/lsp/servers.rs](../../src/lsp/servers.rs)
