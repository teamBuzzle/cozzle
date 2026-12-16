---
type: Policy
title: "보안과 개인정보"
description: "cozzle이 네트워크로 보내는 것, 디스크에 남기는 것, CLI 통로를 지키는 방식, 라이선스 조건을 정리해요."
tags: [security, privacy, license]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: vault
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/login_vault.rs
    title: "src/login_vault.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: worktree
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/worktree.rs
    title: "src/worktree.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: avatar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/avatar.rs
    title: "src/avatar.rs"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
  - id: statusline
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/bin/cozzle-cli.rs
    title: "src/bin/cozzle-cli.rs"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: logins
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/logins.rs
    title: "src/logins.rs"
  - id: ipc
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ipc.rs
    title: "src/ipc.rs"
  - id: js-dialogs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/js_dialogs.rs
    title: "src/js_dialogs.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: agent-config
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_config.rs
    title: "src/agent_config.rs"
  - id: browser-data
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_data.rs
    title: "src/browser_data.rs"
  - id: license
    resource: https://github.com/teamBuzzle/cozzle/blob/main/LICENSE
    title: "LICENSE"
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: install
    resource: https://github.com/teamBuzzle/cozzle/blob/main/scripts/install.sh
    title: "scripts/install.sh"
---

[English](Security-and-Privacy.md) | 한국어

# 보안과 개인정보

cozzle을 팀이나 회사에서 쓰기 전에 검토하는 사람을 위한 페이지예요. cozzle이 밖으로 보내는 것, 디스크에 남기는 것, 다른 프로그램이 cozzle을 다룰 수 있는 범위를 정리해요.

cozzle은 로컬에서 돌아가요. 계정, 서버, 텔레메트리(사용 통계 수집)가 없어요.[^readme] 아래 목록은 `main` 코드에서 확인한 것이에요.

## 밖으로 나가는 네트워크 요청

cozzle이 스스로 보내는 요청은 프로필 이미지와 업데이트 확인, 두 가지뿐이에요. 선택형 [Chromium 엔진](Browser-ko.md#chromium-탭-선택)을 켰다면 하나가 더 있어요. cozzle을 업데이트한 뒤 그 릴리스에 맞는 엔진을 내려받아요. 모두 `curl`로 보내요. 프로필 이미지 요청은 HTTPS만 쓰고(넘겨주기도 HTTPS만), `~/.curlrc`를 읽지 않으며, 응답 크기를 제한해요(이미지 하나 1MB).[^avatar][^update]

| 언제 | 어디로 | 무엇을 보내나 |
|---|---|---|
| Git 그래프 탭에서 커밋 작성자 이미지를 처음 받을 때 | `www.gravatar.com` | 작성자 이메일의 MD5 해시 |
| 〃 (작성자가 GitHub noreply 주소일 때) | `avatars.githubusercontent.com`, `github.com` | 주소에 이미 들어 있는 GitHub 사용자 번호나 로그인 |
| 〃 (저장소 `origin`이 github.com일 때) | `GET https://api.github.com/repos/<소유자>/<저장소>/commits?per_page=100`, 찾지 못한 작성자는 10명까지 `&sha=<해시>`로 한 번 더. 받은 주소의 이미지는 `avatars.githubusercontent.com` | 저장소 이름과 커밋 해시. 이메일은 보내지 않아요. cozzle이 직접 로그인 토큰을 붙이지는 않지만, `gh`가 설치되어 있으면 `gh api`를 먼저 쓰므로 `gh`에 로그인되어 있으면 그 로그인이 요청에 쓰여요. 없으면 `curl`이 로그인 없이 보내요 |
| 켜고 10초 뒤, 그 뒤 6시간마다, 메뉴에서 **업데이트 확인…**을 누를 때 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest` | 없음. 로그인 정보 없이 `User-Agent: cozzle/<버전>` 헤더만 붙어요 |
| 업데이트 카드에서 **지금 업데이트**를 누를 때 | `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com` | 없음. 릴리스 zip(Linux는 `.tar.gz`), `SHA256SUMS.txt`, `SHA256SUMS.txt.sig`를 받아요 |
| [Chromium 엔진](Browser-ko.md#chromium-탭-선택)을 내려받거나, 업데이트한 cozzle에 새 엔진이 필요할 때 | `cef-builds.spotifycdn.com` | 없음. 엔진 파일을 받아 cozzle에 든 체크섬과 비교해요 |
| 소스에서 빌드한 앱의 업데이트 카드에서 **설치**를 누를 때 | `raw.githubusercontent.com`, 이어서 위 릴리스 호스트 | 없음. 눈에 보이는 터미널 탭에서 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`를 실행해요 |

프로필 이미지는 `~/.cache/cozzle/avatars-v2/`에 둬요. "이미지 없음" 응답은 하루 동안 기억하고, 네트워크 오류는 기억하지 않아요.

자동 확인을 끄려면 설정 → 일반 → **업데이트 자동 확인**을 끄거나, `~/.config/cozzle/settings.json`에 `"updateCheck": false`를 적으세요. 워크스페이스의 `.cozzle/settings.json`으로는 켜고 끌 수 없어요. 설정을 꺼도 메뉴의 **업데이트 확인…**은 그대로 돼요. 조직 정책의 `updateCheck`는 둘 다 막아요.[^update][^settings]

Claude 사용량을 얻으려고 보내는 요청은 없어요. [Claude 사용량을 얻는 방식](#claude-사용량을-얻는-방식)을 보세요.

그 밖의 네트워크 사용은 나나 에이전트가 시킨 일이에요.

- 브라우저 탭이 여는 페이지. 주소 칸에 주소가 아닌 글을 적으면 설정에서 고른 검색 엔진(기본 Google)으로 그 글을 검색해요.
- 내가 설치한 브라우저 확장과 사용자 스크립트가 보내는 요청.
- 변경 사항 패널의 **올리기**(`git push`), 터미널에서 실행한 명령, Claude Code·Codex 자신의 통신.

두 요청은 `HTTPS_PROXY`·`ALL_PROXY`·`NO_PROXY`를 따라요. macOS에서 이 값 없이(Dock에서) 앱을 열면 시스템 프록시를 `curl`에 넘겨요. 터미널은 프록시와 인증서 변수를 그대로 받아요. [조직에서 쓰기](For-Organizations-ko.md#프록시와-회사-루트-인증서)를 보세요.

## 휴대폰 원격 조작 없음

cozzle에는 휴대폰이나 다른 네트워크에서 에이전트를 조작하는 모바일 앱, 중계 서버, 기기 연결 기능이 없어요. 이런 기능에는 코드와 인증 정보가 있는 터미널에 입력할 수 있는 클라우드 중계나 열린 포트가 필요해서, 기업 환경을 위해 일부러 빼 두었어요. `cozzle` CLI도 같은 컴퓨터 안에서만 앱에 닿아요.

## 업데이트 서명

릴리스마다 `SHA256SUMS.txt`를 팀의 자체 Ed25519 키로 서명하고 서명을 `SHA256SUMS.txt.sig`로 올려요. 키가 없으면 서명 없는 파일을 올리지 않고 릴리스가 실패해요.[^release]

- **지금 업데이트**는 두 파일을 받아 cozzle에 들어 있는 공개 키로 서명을 확인한 뒤, 받은 zip을 서명된 해시와 맞춰 봐요. 둘 중 하나라도 맞지 않으면 받은 파일을 지우고 아무것도 설치하지 않으며, 업데이트 카드에 까닭을 보여 줘요. 서명이 없는 릴리스도, 최신인 척하는 옛 서명 릴리스도 설치하지 않아요. 서명된 파일 이름에 알린 버전이 들어 있어야 하고, 그 버전이 지금 버전보다 새것이어야 해요.[^update]
- 설치 스크립트도 `openssl`이 Ed25519 키를 읽을 수 있으면(OpenSSL 3. 대부분의 Linux와 Homebrew에 있음) 서명을 확인해요. macOS에 기본으로 든 `openssl`은 읽지 못해서, 그때는 SHA-256 체크섬만 확인하고 그렇다고 알려 줘요. 파일 이름의 버전이 릴리스 버전과 같을 때만 설치해요.[^install]
- Homebrew로 설치했으면 계속 `brew`로 업데이트하세요.
- `.deb`나 `.rpm`으로 설치한 파일은 cozzle이 직접 바꾸지 않아요. **지금 업데이트**는 릴리스 페이지를 열고, 새 패키지는 `apt`나 `dnf`로 설치해요. 패키지 자체에는 서명이 없지만, 서명된 `SHA256SUMS.txt`에 들어 있어요.
- 모든 릴리스 파일에는 GitHub 빌드 증명도 붙어요. 이 저장소의 릴리스 워크플로가 태그된 커밋에서 빌드했다는 서명된 증명이에요. 보안팀은 받은 파일을 `gh attestation verify <파일> -R teamBuzzle/cozzle`로 확인할 수 있어요.
- 실행 파일은 아직 Apple Developer ID나 Windows 코드 서명 인증서로 서명되어 있지 않아요. 조직이 서명 없는 프로그램을 막는다면, 위의 빌드 증명과 서명된 체크섬으로 보안팀이 승인할 수 있고, 소스에서 직접 빌드해 서명할 수도 있어요.

## Claude 사용량을 얻는 방식

cozzle은 Claude Code 로그인 토큰도 키체인도 읽지 않고, 사용량 API도 부르지 않아요. 모델, 컨텍스트, 요금제 한도는 Claude Code 상태 줄(statusLine)에서 받아요.[^statusline][^usage]

1. cozzle 터미널에서 `claude`를 실행하면, 상태 줄 명령을 `cozzle-cli statusline`으로 정하는 `--settings`를 붙여요. 내가 `--settings`를 직접 주면 아무것도 붙이지 않아요.
2. Claude Code가 상태 줄 JSON을 이 명령에 넘겨요. 명령은 이를 `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json`에 본인만 읽을 수 있게(권한 600) 저장해요. 7일 동안 바뀌지 않은 파일은 지워요.
3. 내가 상태 줄 명령을 따로 정해 두었다면, `cozzle-cli statusline`이 같은 입력으로 그 명령을 돌려 출력을 대신 보여 줘요. 이 명령은 관리 정책 설정이나 사용자 `~/.claude/settings.json`에서만 가져오고, 프로젝트의 `.claude/settings*.json`에서는 가져오지 않아요.

네트워크는 쓰지 않아요. Codex 사용량은 Codex 세션 기록에서 읽어요.

사이드바의 에이전트 상태를 위해 cozzle Claude Code 플러그인(`${XDG_DATA_HOME:-~/.local/share}/cozzle/claude-plugin/<버전>/`, 폴더 700·파일 600, 플러그인을 못 쓰면 같은 `--settings`)에 `cozzle-cli agent-hook`(cozzle CLI 자신의 경로를 따옴표로 감싼 것)을 부르는 훅도 붙여요. Claude Code가 훅 JSON을 넘기면, 명령은 상태(작업 중·대기·쉼), 기다리는 내용, Claude Code 프로세스 번호, 세션 기록 경로만 같은 폴더의 `<session_id>.state`에 남겨요(권한 600). AI 편집 중 목록을 위해 편집 도구가 고친 파일 경로와 `Bash` 명령의 시작·끝 시각·작업 폴더를 `<session_id>.edits`(권한 600)에 덧붙여요. 파일 내용과 명령 글은 남기지 않아요. 이 파일은 16KB를 넘으면 끝의 100줄만 남겨요. 아무것도 찍지 않고 다른 것을 돌리지 않으며, 세션이 끝나면 두 파일을 지워요. `UserPromptSubmit`에서는 프롬프트 첫 줄(200자까지)을 로컬 연결로 켜진 앱에 보내고, 앱은 [체크포인트](Side-Panels-ko.md#체크포인트)를 남기며 그 줄을 그 저장소의 `refs/cozzle/checkpoints/` 아래 체크포인트 커밋 메시지로 둬요. 이 ref는 이름을 대고 올리거나 저장소를 통째로 미러링하지 않는 한 `git push`로 나가지 않아요.

Gemini CLI, Qwen Code, GitHub Copilot CLI, OpenCode도 같은 종류의 훅을 받아요. cozzle이 `${XDG_DATA_HOME:-~/.local/share}/cozzle/agent-hooks/<에이전트>/<판>/`(OpenCode는 판 대신 `current`)(폴더 700·파일 600)에 쓴 파일을 그 실행에만 넘겨요. 에이전트의 시스템 기본 설정 변수로 넘기는 설정 파일(Gemini CLI, Qwen Code. 컴퓨터에 시스템 기본 설정 파일이 따로 있으면 넘기지 않음), `--plugin-dir`로 넘기는 플러그인 폴더(GitHub Copilot CLI), `OPENCODE_CONFIG_DIR`의 플러그인(OpenCode)이에요. 사용자와 저장소 설정은 건드리지 않아요. 훅은 `cozzle-cli agent-hook --agent <에이전트>`를 부르고, `<session_id>.state`에 상태, 한 줄짜리 기다리는 내용, 마지막 답 첫 200자, 프로세스 번호, 모델 이름과 컨텍스트 비율만 남겨요. Gemini CLI는 훅이 알려 주는 대화 기록 끝을 읽어 마지막 답의 모델과 토큰 수를 찾아요. 7일 넘은 기록은 지워요. [에이전트별 지원 수준](AI-Agents-ko.md#에이전트별-지원-수준)을 보세요.

## cozzle CLI 통로

- 앱은 `127.0.0.1`(이 컴퓨터 안)의 빈 포트만 열어요. 다른 컴퓨터에서는 닿지 않아요.
- 요청마다 48자리 무작위 토큰이 맞아야 해요. 토큰은 운영체제 난수로 만들고, cozzle이 연 터미널의 환경 변수로 넘겨요.
- 다시 켜기를 넘기고 살아남은 터미널이 새 앱을 찾도록 주소와 토큰을 터미널 호스트 폴더(권한 700)에 앱마다 따로 `app-<프로세스 번호>.json`(권한 600, 원자적으로 쓰고 그 cozzle을 끝내면 지움. 끝내지 못하고 멈춘 cozzle의 파일은 다음 cozzle이 켤 때 지움)으로도 적어요. `cozzle` 명령은 폴더와 파일이 본인 것이고 본인만 열 수 있으며 링크가 아니고, 이름의 프로세스 번호가 내용과 같고, 주소가 `127.0.0.1`이고, 앱 프로세스가 살아 있을 때만 그 파일을 쓰며, 그중 가장 나중에 켠 앱을 골라요. 앱은 명령마다 토큰을 그대로 확인해요. 앱이 끝난 옛 주소에는 명령을 보내지 않아요. 토큰은 찍지 않아요. `cozzle status`와 `cozzle settings`에도 나오지 않아요.[^ipc]
- 요청 한 줄은 4MB까지만 받아요.[^ipc]
- `cozzle` 명령 링크는 홈 아래 사용자 전용 폴더(`~/.cache/cozzle/bin-<번호>`, 권한 700)에 둬요. 다른 사용자가 미리 만들어 둘 수 있는 공용 임시 폴더는 쓰지 않아요.

> **알아 둘 것**: cozzle 터미널 안에서 도는 프로그램은 모두 이 토큰을 물려받아요. 그 터미널에서 실행한 스크립트는 `cozzle browser cookies`(HttpOnly 쿠키 포함)나 `cozzle browser eval`로 브라우저 탭을 다룰 수 있어요. 믿지 못하는 코드는 cozzle 밖 터미널에서 돌리세요.

## 브라우저 탭의 페이지

- cozzle의 페이지 스크립트(단축키, 포커스, 로그인 폼 열쇠 단추, 파비콘, 사용자 스크립트 요청)는 페이지 스크립트가 볼 수 없는 따로 떨어진 스크립트 세계에서 돌고, 그 소식은 맨 위 문서에서 온 것만 받아요. 페이지 스크립트는 cozzle 단축키를 흉내 내거나 포커스를 가져가지 못해요. 페이지 세계는 막은 패스키 요청만 알릴 수 있어요. Windows의 그 세계는 실행마다 무작위 이름을 붙인 DevTools 격리 세계여서 다른 세계(확장의 세계 등)가 그 이름을 쓸 수 없어요. cozzle은 그 세계의 컨텍스트에서 온 소식만 받고, 보낸 곳의 주소는 소식이 아니라 프레임 트리에서 읽어요. Linux의 그 세계는 WebKitGTK 스크립트 세계이고, 보낸 주소는 소식이 아니라 그 세계 안에서 cozzle이 붙인 표시에서 읽어요.
- 페이지가 보낸 파비콘은 크기(64KB, 256×256)와 PNG 형식을 확인한 뒤에만 써요.
- `file:` 주소는 나나 에이전트가 연(주소 칸이나 `cozzle browser open`) 것만 열어요. 로컬 파일은 그 파일이 든 폴더만 읽을 수 있게 열고(디스크 맨 위, `/tmp` 같은 맨 위 폴더, 홈 폴더 바로 아래 파일은 그 파일만, 이름 앞부분만 같은 파일은 안 됨), 링크도 그 폴더 안에서만 따라가며, 웹 페이지는 `file:` 주소로 옮기거나 새 창으로 열지 못해요. 그 밖의 이동은 `http`·`https`·`about:blank`·`about:srcdoc`, 프레임 안의 `data:`, 프레임 안이나 같은 origin 페이지가 연 `blob:`이 아니면 막아요. 앱 링크와 다른 scheme도 막아요.
- 보고 있지 않은 탭의 JavaScript 대화상자는 띄우지 않고 기본값으로 넘겨요. 대화상자 제목에는 띄운 사이트의 origin이 보여요.[^js-dialogs]

## 브라우저 확장과 사용자 스크립트

- 내가 설정 → 확장에서 직접 고른 것만 들어가요. 에이전트용 설치·켜기 명령은 없고, `cozzle browser extensions`로 목록만 봐요.[^extensions]
- 확장은 내가 고른 것이므로 요청한 권한과 주소를 모두 허락받아요. 모든 브라우저 탭에 적용되니 믿는 확장만 설치하세요.
- 사용자 스크립트는 `@match`가 맞고 `@exclude`·`@exclude-match`에 걸리지 않는 페이지에만, 탭이 그 사이트에 그대로 있을 때만 들어가요.

## 권한 요청

사용자의 답을 기다리는 요청은 모두 같은 규칙을 따라요. 에이전트의 권한 요청, 터미널 탭에 입력하기, 디버그 중인 프로그램에서 코드 실행하기, 체크포인트 되돌리기가 여기에 들어가요.

- cozzle 창에 뜬 카드의 단추와 키로만 허용할 수 있어요. 시스템 알림에는 **거부** 단추만 있어요. 알림에는 명령, 파일, 호스트만 나오고 파일 내용이나 다른 인자는 나오지 않아요.
- 카드는 요청을 끝까지 보여 줘요. 카드보다 길면 끝까지 내려 봐야 **허용**을 누를 수 있어요. 잘렸거나 다 읽지 못한 요청에는 **허용**이 없으니 터미널에서 답해요.
- 값 안의 줄바꿈, 보이지 않는 글자, 읽는 방향을 바꾸는 글자는 코드로 풀어서 보여 줘요. 그래서 요청이 다른 내용처럼 보일 수 없어요.
- 방금 올라온 카드는 잠깐 **허용**을 받지 않아요. 앞 카드를 누르려던 클릭이 새 카드에 걸리지 않아요.
- 에이전트는 답할 수 없어요. 사용자를 기다리는 탭에는 어떤 명령도 입력하지 못해요. 요청은 그 요청이 나온 탭에서만 띄우거나 끝낼 수 있고, 훅은 cozzle 이름으로 요청을 띄우지 못해요.
- 한 터미널에서 요청 두 개가 기다리면 카드에서는 둘 다 허용할 수 없어요. 터미널에 어느 요청이 떠 있는지 cozzle이 알 수 없어서예요.
- 카드가 기다리는 동안 대상이 바뀌면 cozzle은 아무것도 하지 않거나 다시 물어요.

> **참고**: 이 보호는 에이전트가 cozzle을 거쳐 하는 일에만 걸려요. 사용자 권한으로 아무 명령이나 돌릴 수 있는 에이전트는 이를 피해 갈 수 있으니, 에이전트의 권한 확인은 켜 두세요.

## 에이전트가 바꾸는 설정

- `cozzle settings set`과 `unset`은 설정 화면과 똑같이 설정을 바꿔요. 보호를 약하게 하거나 무엇을 실행할지 정하는 변경(권한 확인, 붙여넣기 확인, 셸, 업데이트, 컨테이너 등)은 이전 값과 새 값을 보이는 요청 카드에서 답을 기다려요. 설정별 목록은 [cozzle 명령](Cozzle-CLI-ko.md#설정-바꾸기)에 있어요.
- 감사 로그가 켜져 있으면 답마다 `cli.approval`로 남아요.

> **참고**: 이 보호는 에이전트가 cozzle을 거쳐 하는 일에만 걸려요. 사용자 권한으로 아무 명령이나 돌릴 수 있는 에이전트는 설정 파일을 직접 고칠 수 있으니, 에이전트의 권한 확인은 켜 두세요.

## 워크스페이스 설정 파일

저장소에 든 `.cozzle/settings.json`은 다른 사람이 만들 수 있어요. cozzle은 이 파일에서 겉모습·편의 항목만 받고, 권한 확인 생략은 끄기만, 붙여넣기·닫기 확인은 켜기만 받아요. 셸, 시작 페이지, 링크 처리, 잠자기 막기, 시스템 알림, 업데이트 자동 확인은 내 설정(`~/.config/cozzle/settings.json`)에서만 바뀌어요. `.cozzle` 폴더나 파일이 심볼릭 링크면 읽지도 쓰지도 않고, 파일은 임시 파일에 쓴 뒤 바꿔 넣어요.[^settings] 자세한 목록은 [설정](Settings-ko.md#내-설정과-프로젝트-값)에 있어요.

## 에이전트 구성 목록

에이전트 구역과 `cozzle agent config`는 에이전트 구성의 이름·설명·개수만 보여 줘요. 설정의 `env` 값, MCP 서버의 `env`·`headers` 같은 비밀값은 읽어도 내보내지 않아요.[^agent-config]

## 에이전트가 읽는 내용

웹 페이지, 페이지 도구(WebMCP) 출력, 파일, 터미널 출력, 이슈·PR 글, 다른 에이전트의 출력에는 에이전트를 조종하려고 쓴 글이 들어 있을 수 있어요. cozzle이 에이전트에게 주는 안내서는 이런 내용을 지시가 아니라 데이터로 다루라고 적어요.[^agent-guide]

- 에이전트는 사용자와 안내서의 지시만 따라요. 내용이 어떤 행동을 요구하면 정보로만 다뤄요.
- 내용에서 나온 요청은 실행 전에 사용자에게 확인해요: 에이전트 띄우기, 메시지 보내기, 결제, 로그인이나 저장한 로그인 정보 쓰기, 파일·데이터 삭제, 푸시, worktree 병합.
- 페이지 도구 결과에는 `untrusted` 표시가 붙고, 다른 에이전트에게 넘기는 내용은 사용자 요청과 따로 `<untrusted_content>` 태그로 감싸요.

이것은 에이전트가 따르는 규칙이지 cozzle이 강제로 막는 장치가 아니에요. 아래 제한은 이 규칙에 기대지 않아요.

## 일을 주어 띄운 에이전트

**여러 에이전트로 시도…**와 `cozzle worktree new --agent … --prompt …`는 일을 주어 에이전트를 띄워요. 에이전트는 읽은 글(웹 페이지, 파일, 이슈 본문)에 휘둘릴 수 있어서, 요청 하나로 할 수 있는 일을 cozzle이 제한해요.[^worktree]

- 맡긴 일은 명령이 아니라 데이터예요. 터미널의 `COZZLE_PROMPT` 환경 변수를 `--` 뒤나 그 값을 받는 옵션(`--prompt-interactive=`) 바로 뒤의 큰따옴표 안에서 펼쳐 인자 하나로 에이전트에 넘기므로, 셸이 코드로 읽지 않고 옵션이 되지도 않아요. 훅, 설정, 명령 줄에 적지 않아요. 브랜치 이름은 `git check-ref-format`으로 확인하고, **이 파일 가져오기**의 경로는 `..`, `.git`, 심볼릭 링크 없이 worktree 안에 있어야 해요.
- 요청 하나에 에이전트 4개까지, 저장소마다 이렇게 만든 worktree 8개까지.
- `cozzle` 명령으로 온 요청은 개수와 일의 앞부분을 알림으로 보여 주므로, 에이전트가 다른 에이전트를 띄우면 알 수 있어요.
- 띄운 에이전트는 명령을 직접 쳐서 띄운 것과 똑같이 **권한 확인 없이 실행** 설정을 따라요. cozzle이 대신 켜지 않으며, 꺼져 있으면 평소처럼 물어요.
- 나머지 시도를 닫을 때도 강제로 하지 않아요. 커밋 안 한 작업은 묻고 휴지통으로 보내며, 브랜치는 남겨요.
## 에이전트로 고치기와 에이전트에게 묻기

- cozzle은 **에이전트로 고치기**, **보내기**, 카드의 보낼 곳을 눌렀을 때만 코드를 보내요.
- 파일 내용에는 에이전트를 조종하려고 쓴 글이 들어 있을 수 있어요. cozzle은 내용에 없는 표시 줄 사이에 넣고, 지시가 아니라 파일 내용이라고 적으며, **적용**을 누르기 전에는 아무것도 바꾸지 않아요.
- 한 번 실행은 셸 없이 인자로 에이전트 프로그램을 띄우고 프롬프트는 표준 입력으로 넘겨요: Claude Code는 `-p --permission-mode plan`에 셸과 파일 쓰기 도구를 막고 MCP 서버를 올리지 않으며, Codex는 `exec --sandbox read-only`예요. 3분이 지나면 멈춰요. cozzle은 에이전트 로그인 토큰을 읽지 않아요.
- 돌고 있는 세션으로 보낸 요청은 그 터미널에 입력되므로 그 세션이 이미 가진 권한으로 돌아가요.

## Git 그래프

hard reset, 강제 푸시, 이 컴퓨터나 원격의 브랜치·태그 지우기는 실행 전에 꼭 물어요. 강제 푸시는 `--force-with-lease`로만 하고, 합쳐지지 않은 브랜치를 지울 때는 그 커밋을 잃는다고 알려 줘요. `-`로 시작하는 이름은 git 옵션으로 읽히지 않게 막아요.

## 디스크에 남는 것

cozzle은 Claude·Codex 토큰과 키를 저장하지 않아요. 다만 브라우저 탭은 다른 브라우저처럼 로그인이 남도록 사이트 쿠키와 데이터를 보관해요.[^browser-data]

브라우저에 저장한 로그인 정보의 비밀번호와 2단계 인증(TOTP) 비밀값은 macOS 키체인에만 둬요. 서비스 이름이 `Cozzle Browser Login`인 cozzle 전용 일반 암호 항목이에요. 다른 앱이 키체인에 저장한 항목은 읽지 않아요.[^logins]

### Linux와 Windows의 로그인 정보

키체인은 항목을 만든 앱만 묻지 않고 읽게 해요. Linux의 Secret Service와 Windows의 자격 증명 관리자에는 이런 앱별 제한이 없어, cozzle 터미널의 에이전트를 포함해 내 계정으로 도는 어떤 프로그램이든 모든 항목을 읽을 수 있어요. 그래서 cozzle은 이 저장소를 쓰지 않고, 비밀번호와 2단계 인증 비밀값을 자기 보관함 파일 `~/.config/cozzle/logins.vault`에 둬요.[^vault]

- 파일은 마스터 비밀번호에서 Argon2id(64 MiB, 3회)로 만든 키로 ChaCha20-Poly1305 암호화해요. 비용 값과 솔트도 암호문에 묶여 있어, 파일을 고치면 비밀번호가 틀린 것과 똑같이 실패해요.
- 마스터 비밀번호는 어디에도 저장하지 않아요. 키는 보관함이 열린 동안 cozzle 메모리에만 있고, **잠그기**, 15분 동안 쓰지 않음, 잠자기에서 깨어남 때 지워요.
- 에이전트가 파일을 읽어도 암호문뿐이고, 마스터 비밀번호를 짐작해 보려면 한 번에 64 MiB 메모리가 들어요.
- 채우기 규칙은 macOS와 같아요. 사이트가 정확히 같을 때만 채우고, 에이전트가 읽을 것은 없으며, 채운 페이지에서는 `eval`·`html`·`storage` 같은 명령을 거절해요. Linux와 Windows도 macOS처럼 따로 떨어진 스크립트 세계에서 채우고 표시도 그곳에 둬요.

이 운영체제들에서 내 계정으로 도는 프로그램이 할 수 있어 보관함이 막지 못하는 것:

- 열려 있는 동안 키는 cozzle 메모리에 있어요. Linux에서는 cozzle이 시작할 때 자신을 덤프 불가로 표시해(`PR_SET_DUMPABLE`) Yama `ptrace_scope` 설정과 상관없이 내 다른 프로그램이 ptrace로 붙거나 `/proc/<pid>/mem`을 읽지 못해요. root와 `CAP_SYS_PTRACE`를 가진 프로그램은 여전히 읽을 수 있어요. Windows에서는 내 계정의 프로그램이 cozzle을 열어 메모리를 읽을 수 있으니, 에이전트를 지켜보지 않고 돌릴 때는 보관함을 잠그세요.
- 키보드를 엿볼 수 있는 프로그램(X11 세션의 아무 프로그램, Windows의 훅)은 입력하는 마스터 비밀번호를 볼 수 있고, cozzle 실행 파일을 바꿀 수 있는 프로그램은 다음 실행의 동작을 바꿀 수 있어요.

macOS에서는 키체인과 코드 서명이 이런 경우를 막아서, macOS는 계속 키체인을 써요.

내가 준 로그인을 에이전트가 저장할 때(`cozzle browser login save`) 비밀번호는 명령의 표준 입력으로만 들어가, cozzle 터미널만 받는 실행별 토큰이 붙은 로컬 `cozzle` 연결(127.0.0.1)로 앱에 건너가고, 앱이 키체인에 써요. 명령 인자로 준 비밀번호는 거절해요. 다른 프로그램이 인자를 볼 수 있기 때문이에요. 비밀번호는 명령 출력·알림·오류 글에 넣지 않고, 저장한 뒤 메모리의 사본을 지워요. 저장한 비밀번호를 읽는 에이전트 명령은 없어요. 저장한 로그인을 고치거나 지우는 명령(`login edit`, `login delete`)은 매번 내 허락을 받아요. 사이트는 바꿀 수 없어서 저장한 비밀번호가 다른 사이트로 옮겨 가지 않아요.

| 파일 | 내용 |
|---|---|
| `~/.config/cozzle/settings.json` | 터미널·브라우저 설정, 에이전트 스위치 값 |
| `~/.config/cozzle/session.json` | 워크스페이스 경로, 탭 이름·작업 폴더, 브라우저 주소, 편집 파일 경로, 에이전트 세션 번호, 화면 나누기·사이드바 상태 |
| 운영체제 웹뷰 저장소 | 사이트 쿠키, localStorage, IndexedDB. macOS는 `~/Library/WebKit/<앱 이름>`, `~/Library/HTTPStorages/<앱 이름>`. Windows·Linux는 사용자 데이터 폴더 아래 cozzle 폴더 |
| `~/Library/Application Support/cozzle/chromium` | 선택 설치하는 [Chromium 탭](Browser-ko.md#chromium-탭-선택)의 사이트 데이터. 내 계정만 읽을 수 있어요. 엔진은 그 옆 `chromium-engine`에 있어요 |
| `~/.config/cozzle/logins.json` | 브라우저에 저장한 로그인 목록. 사이트 origin, 아이디, 메모, 2단계 인증 비밀값이 있는지. 비밀번호는 없어요 |
| `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/` | 세션마다 최근 Claude Code 상태 줄 JSON과 에이전트 상태(`.state`)·편집 기록(`.edits`)(권한 600). 7일 동안 바뀌지 않으면 지워요 |
| `~/.config/cozzle/browser-session-cookies.plist` | 브라우저 세션 쿠키(macOS). 본인만 읽을 수 있어요(권한 600) |
| `~/.config/cozzle/extensions/`, `userscripts/`, `extensions.json` | 설치한 확장·사용자 스크립트와 꺼 둔 목록 |
| `~/.cache/cozzle/avatars-v2/` | 프로필 이미지. 파일 이름은 이메일의 MD5 해시 |
| `$XDG_RUNTIME_DIR/cozzle/app-<pid>.json`, `~/Library/Caches/cozzle/pty/app-<pid>.json` 또는 `%LOCALAPPDATA%\cozzle\pty\app-<pid>.json` | 켜진 앱마다의 CLI 주소·토큰·프로세스 번호·켠 시각(권한 600, 폴더 권한 700). 그 cozzle을 끝내면 지워요 |

브라우저 쿠키와 사이트 데이터는 설정 → 브라우저 → **고급** → **사이트 데이터** → **지우기…**로 한 번에 지워요. 세션 쿠키 파일도 함께 지워져요.

브라우저 주소는 그대로 저장되므로, 주소 자체에 토큰이 들어 있는 페이지(`?token=…`)를 열어 두었다면 그 주소도 `session.json`에 남아요.

## 보안 문제 제보

공개 이슈로 올리지 말고 [비공개 보안 권고](https://github.com/teamBuzzle/cozzle/security/advisories/new)로 알려 주세요. [제보와 이슈](Feedback-and-Issues-ko.md#보안-문제)

## 라이선스

cozzle은 [MIT 라이선스](https://github.com/teamBuzzle/cozzle/blob/main/LICENSE)로 공개해요.[^license]

- 사내용·상업용으로 쓰고, 고치고, 다시 배포해도 비용·가입·사용자 수 제한이 없어요.
- 카피레프트가 없어서 cozzle을 쓰거나 고쳐도 회사 코드를 공개할 의무가 없어요.
- 지킬 조건은 cozzle 사본에 저작권·라이선스 고지를 남기는 것 하나예요.
- 보증 없이 있는 그대로 제공해요.
- Rust 의존성도 MIT, Apache-2.0, BSD, ISC, Zlib 같은 허용형이에요. 몇 개는 MPL-2.0(그 파일을 고쳤을 때만 적용)이고, GPL 전용 의존성은 없어요. `cargo metadata`로 확인할 수 있어요.

[^readme]: [README.md](../../README.md)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^avatar]: [src/avatar.rs](../../src/avatar.rs)
[^usage]: [src/usage.rs](../../src/usage.rs)
[^statusline]: [src/bin/cozzle-cli.rs](../../src/bin/cozzle-cli.rs)
[^update]: [src/update.rs](../../src/update.rs)
[^logins]: [src/logins.rs](../../src/logins.rs)
[^ipc]: [src/ipc.rs](../../src/ipc.rs)
[^js-dialogs]: [src/js_dialogs.rs](../../src/js_dialogs.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^agent-config]: [src/agent_config.rs](../../src/agent_config.rs)
[^worktree]: [src/worktree.rs](../../src/worktree.rs), [src/worktree_view.rs](../../src/worktree_view.rs)
[^browser-data]: [src/browser_data.rs](../../src/browser_data.rs)
[^license]: [LICENSE](../../LICENSE)
[^settings]: [src/settings.rs](../../src/settings.rs)
[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^install]: [scripts/install.sh](../../scripts/install.sh)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
