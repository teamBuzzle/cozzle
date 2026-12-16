---
type: Guide
title: "브라우저"
description: "브라우저 탭의 주소 칸, 화면 크기, 로그인 유지, 대화상자, 확장, 페이지 도구(WebMCP), 개발자 도구를 다뤄요."
tags: [browser]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-29T09:00:00Z" }
sources:
  - id: vault
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/login_vault.rs
    title: "src/login_vault.rs"
  - id: webkit-env
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/webkit_env.rs
    title: "src/webkit_env.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: browser-data
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_data.rs
    title: "src/browser_data.rs"
  - id: js-dialogs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/js_dialogs.rs
    title: "src/js_dialogs.rs"
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: agent-guide
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/agent_guide.md
    title: "src/agent_guide.md"
  - id: webmcp
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_webmcp.js
    title: "src/browser_webmcp.js"
  - id: logins
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/logins.rs
    title: "src/logins.rs"
  - id: browser-design
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/browser_design.rs
    title: "src/browser_design.rs"
---

[English](Browser.md) | 한국어

# 브라우저

브라우저 탭은 운영체제 웹뷰 한 장이에요(macOS WKWebView, Windows WebView2, Linux WebKitGTK). 탭 하나가 페이지 하나이고, 나와 에이전트가 같은 화면을 봐요. 여러 페이지는 cozzle 탭으로 나눠 열어요.

## 주소 칸

`⌘L`을 누르거나 주소 칸을 누르면 주소 칸으로 가요. 처음 누르면 주소 전체가 골라져요. 적은 글은 이렇게 바뀌어요.

| 적은 것 | 여는 주소 |
|---|---|
| `http://…`, `https://…` | 그대로 |
| `file:///…`, 또는 `/Users/me/demo.gif`·`~/demo.html` 같은 경로 | 그 로컬 파일. 페이지·그림은 그 파일이 든 폴더의 파일만 읽어요(디스크 맨 위, 맨 위 폴더, 홈 폴더 바로 아래 파일은 그 파일만) |
| `localhost:3000`, `127.0.0.1:8080/a` | 앞에 `http://`를 붙여요 |
| `buzzle.tools`처럼 점이 든 낱말 | 앞에 `https://`를 붙여요 |
| 그 밖(띄어쓰기가 있는 글 등) | 검색 엔진으로 검색. 기본은 Google[^settings] |

Enter를 누르면 포커스가 페이지로 옮겨 가요.

- 주소 칸은 지금 보이는 페이지의 주소예요. 새 페이지를 아직 여는 동안에는 옛 주소가 남고, 열기가 취소되거나 실패해도 옛 주소 그대로예요.

- `file:` 주소는 나나 에이전트가 연 것만 열어요. 로컬 페이지는 같은 폴더(와 그 아래)의 파일 링크를 따라갈 수 있고, 따로 연 파일(디스크 맨 위, 맨 위 폴더, 홈 폴더 바로 아래)은 그 파일 하나만 열어요. 웹 페이지는 `file:` 주소로 옮기거나 새 창으로 열지 못해요. `file:` 밖에서는 `http`·`https`·`about:blank`·`about:srcdoc`로만 이동하고, `data:`는 프레임 안에서만, `blob:`은 프레임 안이나 그 blob과 같은 사이트의 페이지에서만 열어요. 앱 링크나 다른 scheme으로는 이동하지 않아요.
- 새 창을 여는 링크나 스크립트는 같은 워크스페이스의 새 브라우저 탭으로 뒤에서 열려요. 설정에서 운영체제 기본 브라우저로 열게 바꿀 수 있어요.

## 버튼과 키

| 동작 | 버튼 | 키 |
|---|---|---|
| 뒤로·앞으로 | ←·→ | `⌘[`·`⌘]` |
| 새로 고침 | ⟳ | `⌘R` |
| 화면 크기 바꾸기 | 주소 칸 오른쪽 | `⇧⌘M`(다음 크기로) |

페이지가 키보드를 쥐고 있어도 cozzle 단축키는 동작해요. Linux·Windows에서는 페이지가 그 키를 흉내 낼 수 있어, 페이지 안에서는 탭·워크스페이스 옮기기와 주소 칸 고르기만 동작해요.

## 화면 크기 모드

화면 크기 버튼을 누르면 주소 줄 자리에 크기 목록이 펼쳐져요.

| 모드 | CSS 크기 |
|---|---|
| 맞춤 | 탭을 꽉 채움 |
| 모바일 | 390×844 |
| 태블릿 | 820×1180 |
| PC | 1440×900 |
| TV | 1920×1080 |

탭보다 큰 크기는 비율을 지키며 줄여 가운데 보여요. 키우지는 않아요. 새 탭의 기본 크기는 설정에서 고르고, 에이전트는 `cozzle browser device mobile`처럼 바꿔요. 보고 있지 않은 탭에서도 페이지가 바로 그 크기가 되어, 페이지 너비와 스크린샷이 기기 크기와 같아요.

## 로그인 유지

브라우저 탭은 쿠키·localStorage·IndexedDB를 함께 써요. cozzle을 껐다 켜도 남으므로, 한 번 로그인하면 다음에도 로그인되어 있어요.[^browser-data] [별도 세션](#별도-세션) 탭은 따로 가져요.

- macOS는 웹뷰 기본 저장소가 디스크에 남아요. 만료 시각이 없는 세션 쿠키는 웹뷰가 앱 종료 때 버리므로, cozzle이 `~/.config/cozzle/browser-session-cookies.plist`(본인만 읽기, 600)에 적어 두었다가 다음 실행의 첫 탭 전에 되돌려요.
- Windows·Linux는 사용자 데이터 폴더 아래 cozzle 폴더를 웹뷰 데이터 폴더로 써요.
- 모두 지우려면 [설정](Settings-ko.md#브라우저) → 브라우저 → **고급** → **사이트 데이터**에서 **지우기…**를 누르고 **모두 지우기**로 한 번 더 확인하세요. 모든 사이트의 로그인이 풀려요. [별도 세션](#별도-세션)의 로그인도 풀려요.

에이전트는 내가 로그인해 둔 세션으로 페이지를 써요. 에이전트 안내에는 비밀번호를 묻거나 대신 입력하지 말고, 사용자에게 로그인을 부탁하라고 적혀 있어요.[^agent-guide]

### 별도 세션

에이전트가 다른 계정(QA·테스트 계정)으로 확인할 때는 사이트를 별도 세션으로 열어요: `cozzle browser open <url> --session qa`. 거기서 로그인해도 내 탭의 로그인은 풀리지 않아요.

- 세션 탭은 쿠키·localStorage·IndexedDB를 같은 세션 탭끼리만 함께 써요. 같은 사이트를 연 두 탭이 서로 다른 계정으로 로그인할 수 있어요.
- 이런 탭은 탭 줄에 쿠키 아이콘이 붙어요. 왼쪽 사이드바에는 **로그인 따로 · qa**처럼 세션 이름을 담은 꼬리표도 보여요. 마우스를 올리면 이름과 뜻이 보여요.
- 세션은 다른 탭처럼 다시 켜도 남아요. 저장한 로그인과 패스키도 다른 탭처럼 사이트별로 써요.
- 세션 이름은 영문 소문자·숫자·`-`·`_` 1~32자예요. 대문자는 받지 않아요. 그래서 `QA`와 `qa`가 한 폴더를 같이 쓰는 두 세션이 될 수 없어요.
- 세션 탭에서 뜬 팝업은 같은 세션으로 열려요. **나란히 비교**가 worktree마다 여는 브라우저 탭도 원래 탭의 세션으로 열려요.
- 설정의 **지우기…**는 기본 세션과 함께 별도 세션도 모두 지워요.
- 세션 데이터를 지우려면 그 탭들을 닫고 `cozzle browser session delete <이름>`을 실행해요. 그 뒤에 그 세션으로 연 탭은 앱을 다시 켜지 않아도 로그아웃된 채로 시작해요.
- macOS는 별도 세션에 macOS 14 이상이 필요해요. 더 낮은 버전에서는 명령이 실패하고 아무것도 바뀌지 않아요. Windows·Linux는 세션마다 웹뷰 데이터 폴더를 따로 써요.

에이전트 안내에는 테스트 계정은 별도 세션에서 쓰고, 기본 세션의 계정은 절대 바꾸지 말라고 적혀 있어요.[^agent-guide]

### 저장한 로그인

설정 → 브라우저 → **로그인 정보**에 사이트별 아이디·비밀번호를 둬요. macOS에서는 비밀번호가 macOS 키체인에만 있어요. Linux와 Windows에서는 cozzle의 암호화한 보관함에 있어요.[^logins][^vault]

1. 처음에는 마스터 비밀번호(8자 이상)를 정하고 **보관함 만들기**를 눌러요. 잊으면 되찾을 수 없어요. 처음부터 다시 하려면 `~/.config/cozzle/logins.vault`를 지우세요.
2. 켤 때마다 마스터 비밀번호를 넣고 **열기**를 눌러요. 그 전에는 목록이 보이지 않고, 아무것도 채우지 않으며, 에이전트의 채우기·저장은 로그인 정보가 잠겨 있다고 답해요.
3. **잠그기**로 다시 닫아요. 채우기·저장 없이 15분이 지나거나 컴퓨터가 잠자기에서 깨어나도 cozzle이 잠가요.

그곳에서 운영체제 비밀번호 저장소를 쓰지 않는 까닭은 [보안과 개인정보](Security-and-Privacy-ko.md#linux와-windows의-로그인-정보)에 있어요.

- 에이전트는 `cozzle browser login --submit`으로 저장한 로그인을 채워요. 탭의 사이트(scheme·host·port)가 저장한 사이트와 정확히 같을 때만 채우고, 에이전트는 비밀번호를 보지 못해요. 채운 뒤에는 그 페이지를 떠날 때까지 `snapshot`(칸 값은 숨김)·`text`·`wait`·`ask`·`click`·`hover`·`scroll`·`draw`·`press`·`type`·`select`·`check`·`uncheck`·`drag`·`upload`·`fill`·`perf`만 돌고, 대상은 CSS 선택자가 아니라 ref나 `text:`만 받아요. `eval`·`html`·`storage`·`console`·`network`·`tools`·`call`·`screenshot`을 비롯한 나머지는 막아요. 아이디를 먼저 받는 폼이면 아이디를 넣고 다음 화면으로 넘겨 비밀번호까지 한 번에 채워요.
- 사이트·아이디·비밀번호를 에이전트에게 주고 로그인하거나 저장해 달라고 하면, 에이전트가 `cozzle browser login save`로 저장해요. 에이전트는 새 로그인만 더할 수 있고, 있는 로그인을 고치거나 지우거나 읽지 못해요. 그런 일은 설정에서 직접 하세요.
- 채울 때와 저장할 때마다 알림에 남아요. 저장하면 "에이전트가 로그인을 저장했어요: <사이트> · <아이디>"가 뜨고, 누르면 로그인 정보 목록이 열려요.
- **에이전트가 로그인 정보를 쓸 때 묻기**를 켜면(기본값), 에이전트가 계정을 채우거나 저장하기 전에 브라우저 탭에서 물어요. 계정마다 cozzle을 끌 때까지 한 번이에요. 모든 운영체제에서 페이지 위에 카드로 묻고, **허용**은 마우스로 눌러야만 돼요. 페이지가 키 입력을 꾸며 허락할 수 없어요. 단추는 그 카드에 보이는 요청에만 답하고, 카드가 새 요청으로 바뀐 뒤 0.5초 동안은 **허용**을 받지 않아요. 같은 요청이 이미 기다리고 있으면 새 요청은 거절해요.
- `https` 페이지에서 직접 로그인하면 탭 위에 **<사이트> 비밀번호를 저장할까요?** 막대가 뜨고 **저장**·**나중에**·**이 사이트는 안 함**을 골라요. 그 아이디가 다른 비밀번호로 저장돼 있으면 **<아이디> 비밀번호를 바꿀까요?**를 묻고, 그 사이트에 다른 계정만 있으면 이 계정을 더할지 물어요. 사이트는 채우기와 같이 origin이 정확히 같아야 해요. 저장하면 키체인(Linux와 Windows는 보관함)에 들어가고 알림에 남아요. 저장하지 못하면 막대가 남아 까닭을 보여 줘요. **이 사이트는 안 함**은 `~/.config/cozzle/logins-never.json`에 두고, 로그인 정보의 **저장 안 하는 사이트** 목록에서 뺄 수 있어요.[^logins]
  - 입력한 비밀번호는 페이지 스크립트와 에이전트가 닿지 못하는 따로 떨어진 스크립트 세계에서 읽고, 답하거나 탭이 다른 곳으로 가거나 닫힐 때까지만 메모리에 둬요. 에이전트·기록·알림에는 가지 않아요.
  - 에이전트가 그 페이지에서 누르기·입력·채우기·키 누르기를 했거나 `eval`·`tools`·`call`을 돌렸으면, 또 사용자 스크립트나 확장이 그 페이지에 들어가면 막대를 띄우지 않아요. 스크립트가 칸에 넣은 비밀번호는 치지 않고, 직접 입력하거나 붙여 넣은 것만 세요.
  - 비밀번호는 페이지 스크립트가 닿지 못하는 따로 떨어진 스크립트 세계에서 읽어요. Linux는 WebKitGTK 스크립트 세계, Windows는 DevTools 격리 세계예요.

### 패스키

패스키(WebAuthn)는 macOS 13.3 이상에서 Apple의 웹 브라우저용 패스키 엔타이틀먼트가 든 빌드에서만 돼요. 그런 빌드에서는 iCloud 키체인·암호 관리자의 패스키, 휴대폰의 패스키(QR 코드 찍기), USB 보안 키를 써요. Apple은 이 엔타이틀먼트를 Developer ID로 서명한 앱에만 내줘요. 지금 cozzle 릴리스는 Developer ID 없이 서명하고, 직접 빌드한 앱에도 이 엔타이틀먼트가 없어요. 이런 빌드에서는 사이트의 패스키 요청이 바로 실패하고, 주소 칸 아래에 패스키를 쓸 수 없다는 안내와 **외부 브라우저로 열기**(기본 브라우저에서 그 페이지를 열어요), 닫기 단추가 떠요.

패스키 요청은 나만 시작할 수 있어요. 내가 페이지를 누르거나 입력한 뒤에만 요청을 들여보내고, 에이전트가 그 페이지를 누르거나 입력했거나 스크립트를 돌렸으면 막아요. 사이트가 콘솔에 찍은 패스키 응답도 에이전트에게 넘기지 않아요.[^agent-guide]

## 에이전트가 도움을 청할 때

나만 할 수 있는 단계가 있어요. 에이전트에게 저장한 로그인이 없는 계정으로 로그인하기, 인증 코드나 패스키, 캡차, 승인 같은 것이에요. 이때 에이전트는 `cozzle browser ask`를 쓰고, 브라우저 탭이 무엇을 해야 하는지 알려 줘요.

- 탭의 페이지 위에 차분한 줄이 떠요. 첫 줄에는 요청의 첫 문장이 굵게 보여요. 둘째 줄에는 에이전트 이름과 나머지 요청이 한 줄로 접혀 있고, 길면 **더 보기**와 **접기**로 펼치고 접어요. 단추는 **나중에**와 **다 했어요**예요. 키보드를 가져가지 않으니 입력하던 곳에서 계속 칠 수 있어요.
- 탭 줄과 왼쪽 사이드바에서 그 탭의 아이콘이 손 모양으로 바뀌고, 요청이 툴팁으로 보여요. 사이드바에는 **확인 필요**도 붙어요.
- **<에이전트 이름>의 요청**이라는 제목으로 소리 나는 시스템 알림과 앱 안 알림이 와요. 알림을 누르면 그 탭이 열려요. 이미 그 탭을 보고 있으면 줄과 앱 안 알림만 떠요.

페이지에서 그 단계를 하세요. 에이전트가 기다리는 모습이 페이지에 나타나면(예: 로그인 폼이 사라지면) 줄이 저절로 사라지고, 아니면 **다 했어요**를 누르세요. 지금 할 수 없거나 하지 않으려면 **나중에**를 누르면 에이전트가 그 단계 없이 진행해요. 탭을 닫아도 **나중에**와 같아요. 10분 동안 답이 없으면 줄이 사라지고 에이전트에게 시간이 다 됐다고 알려요.[^agent-guide]

에이전트가 요청을 직접 끝내거나(채팅에서 다 했다고 알려 준 뒤 등) 기다리던 명령이 멈춰도 줄이 사라져요. 조건 없는 요청은 이런 경우에만 끝나요. 요청할 때 이미 참인 조건은 거절하므로, 내가 하기 전에 줄이 닫히지 않아요. 에이전트가 기다리는 동안 cozzle이 다시 켜지면 복원된 탭에 요청이 다시 떠요.

## JavaScript 대화상자

페이지의 `alert`·`confirm`·`prompt`는 그 탭의 주소 줄 아래 카드로 떠요. 페이지가 답을 기다리는 동안에도 다른 탭·칸은 그대로 쓸 수 있어요. 카드 첫 줄에 띄운 사이트의 origin 전체(`https://example.com:8443` 등)가 보여요. `Enter`는 **확인**, `Esc`는 **취소**이고, prompt 카드에는 글 칸이 있어요.[^js-dialogs]

- 같은 origin이 두 번째 대화상자를 띄우면 카드에 **이 페이지의 대화상자 더 보지 않기**가 보여요. 누르면 그 대화상자를 기본값으로 닫고, 이번 실행 동안 그 origin의 대화상자는 기본값으로 넘겨요.
- 탭을 닫으면 떠 있던 대화상자는 기본값으로 넘겨요.
- 보고 있지 않은 탭의 대화상자는 띄우지 않고 기본값으로 넘겨요. 기본값은 alert 무시, confirm `false`, prompt `null`이에요.
- Windows에서는 WebView2 기본 대화상자를 끄고 같은 카드를 띄워요. `beforeunload` 확인은 바로 받아들여요.
- Linux에서는 WebKitGTK가 어느 프레임·문서가 띄웠는지 알려 주지 않아요. 카드에는 다 불러온 페이지의 사이트가 보이고, 그 페이지에 프레임이 있으면 "이 페이지"로 보여요. 다른 페이지로 넘어가는 중에 뜬 대화상자는 카드 없이 기본 답으로 닫히고 기록에 남아요. 페이지를 떠날지 묻는 대화상자(`beforeunload`)는 엔진이 띄워요.

## 확장과 사용자 스크립트

[설정](Settings-ko.md#확장) → **확장**에서 설치하고, 켜고 끄고, 지워요. 내가 직접 고른 것만 들어가며, 에이전트용 설치 명령은 없어요.[^extensions]

| 종류 | 설치 | 적용 |
|---|---|---|
| 확장 | **확장 설치** → 확장 폴더, `.zip`, `.crx` 고르기 | 모든 브라우저 탭. macOS 15.4 이상과 Windows. **열기**(툴바 팝업)는 macOS만. Windows에서는 시작할 때 정책이 확장을 끄면 그 실행 내내 꺼지고, 나중에 끄면 올려 둔 확장을 바로 내려요. 브라우저 프로필이 무엇을 돌리는지 cozzle이 확인하기 전에는 어느 페이지에도 채우거나 저장을 묻지 않아요 |
| 사용자 스크립트 | **스크립트 설치** → `.user.js` 고르기 | `// ==UserScript==` 머리의 `@match`가 맞고 `@exclude`·`@exclude-match`에 걸리지 않는 페이지. 문서를 다 읽은 뒤(DOMContentLoaded) 넣고, 그사이 페이지가 같은 사이트 안에서 주소를 바꿨어도 넣어요. 모든 운영체제 |

- 툴바 동작이 있는 확장은 **열기** 버튼으로 팝업을 띄워요.
- 같은 이름의 확장을 다시 설치하면 새 것으로 바뀌어요.
- 켜고 끈 것은 페이지를 새로 고치면 적용돼요.
- 설치본은 `~/.config/cozzle/extensions/`, `~/.config/cozzle/userscripts/`에 두고, 꺼 둔 목록은 `~/.config/cozzle/extensions.json`에 적어요.

에이전트는 `cozzle browser extensions`로 목록만 봐요. 페이지가 예상과 다르게 보이면 켜 둔 확장부터 확인하세요.

## 개발자 도구

- 웹 검사기: `cozzle browser devtools`로 열어요.
- 에이전트는 `cozzle browser console`(console 출력과 JS 오류, 최근 500건), `network`(fetch·XHR, 최근 300건), `storage`, `cookies`, `perf`, `eval`로 페이지를 살펴요. [cozzle 명령](Cozzle-CLI-ko.md#개발자-도구)

## 페이지 도구 (WebMCP)

어떤 웹사이트는 W3C Web Machine Learning Community Group의 표준 초안인 WebMCP로 AI 에이전트용 도구를 내놓아요. cozzle은 https·localhost 페이지마다 `document.modelContext`(2026-11-24 초안)를 넣어 두므로, 이런 사이트는 cozzle 탭에서도 도구를 등록해요. 에이전트는 페이지를 하나하나 누르는 대신 그 도구를 써요.[^webmcp]

```sh
cozzle browser tools                                   # 지금 페이지의 도구
cozzle browser call search_flights '{"from":"ICN","to":"NRT"}'
```

- 페이지에 도구가 하나라도 있으면 주소 칸 맨 앞에 렌치 아이콘과 함께 **WebMCP** 배지가 나타나요. 좁은 칸에서는 아이콘만 보여요. 마우스를 올리면 도구가 몇 개인지 알려 줘요.
- 배지를 누르면 도구마다 이름, 제목이나 설명, 페이지가 밝힌 **읽기 전용**·**중요 작업** 표시를 볼 수 있어요. 보기만 하는 목록이에요. `Esc`를 누르거나 다른 곳을 누르면 닫혀요. Windows에서는 목록이 열려 있는 동안 페이지가 가려져요.
- 배지는 페이지를 따라가요. 페이지가 도구를 더하거나 빼면 바뀌고, 다른 페이지가 나타나면 사라져요. 사이트가 안전하거나 검증됐다는 뜻은 아니에요.
- 도구는 사이트의 단추를 누른 것처럼 페이지 안에서 돌아가요. cozzle은 먼저 입력이 도구 스키마에 맞는지 봐요.
- `toolname`·`tooldescription` 속성이 있는 폼도 도구예요. 폼의 칸이 도구의 입력이 되고, 칸 설명은 `toolparamdescription`, 칸의 레이블, `aria-description` 순서로 가져와요. 에이전트가 부르면 칸을 채우고 제출 단추에 포커스를 둬요. 내용을 확인하고 제출은 내가 해요. `toolautosubmit`이 있는 폼만 호출이 바로 제출해요.
- 페이지의 도구 스키마에 문제가 있으면 cozzle이 브라우저 점검 도구처럼 알려 줘요. `toolname`이나 `tooldescription`이 없는 폼, `name`이나 설명이 없는 칸, 잘못된 `pattern`, JSON 객체가 아닌 `registerTool` 스키마가 해당돼요. 에이전트는 `cozzle browser tools`의 `warnings`로 보고, 같은 내용이 페이지 콘솔(개발자 도구와 `cozzle browser console`)에 한 번씩 남아요.
- 페이지와 같은 origin의 문서·프레임 도구만 보여요. 다른 사이트 프레임의 도구는 보이지 않아요.
- 도구가 사용자 입력을 기다리면 cozzle이 알림(**페이지 도구가 기다려요**)을 보내고, 에이전트는 10분까지 기다려요.
- 호출은 `cozzle browser console`에 `[webmcp] call ...`로 남아요.
- 도구 호출은 클릭과 같은 규칙을 따라요. 에이전트가 부른 페이지의 패스키 요청은 내가 직접 누르거나 칠 때까지 막히고, 저장한 로그인을 채운 페이지에서는 `tools`·`call`이 막혀요.
- 도구 이름·설명·결과는 웹사이트가 준 값이에요. cozzle은 에이전트에게 믿지 않는 데이터라고 표시해 넘겨요.

## 에이전트 브라우저 포인트

에이전트가 문제 자리를 화면에 직접 표시하는 기능이에요. 그림은 클릭을 막지 않고 스크롤을 따라가요. 이름표는 길면 줄을 바꿔 글자를 다 보여 주고, 화면 안에서 서로 가리지 않게 자리를 잡아요. 보고 있지 않은 탭에 그린 그림은 그 탭을 열 때 나타나요. 새로 고침해도, cozzle을 다시 켜도 남고, 탭이 다른 주소로 가면 지워져요.

따로 부탁하지 않아도 돼요. 화면에 보이는 것(버그, 고친 곳, 클릭할 곳, 비교할 두 곳, 디자인 의견)을 설명할 때는 에이전트가 알아서 짧은 이름표로 짚고, 글로도 설명해요. 보고 있는 탭은 그대로 두고, 이야기가 끝나면 그림을 지워요.

```sh
cozzle browser snapshot                       # 요소 목록과 ref(e1, e2 …)
cozzle browser draw box e12 --label "여백이 겹침"
cozzle browser draw highlight ".price" --color '#FF2D55'
cozzle browser draw arrow 100 100 300 220 --label "여기"
cozzle browser draw clear
```

모양: `box`, `highlight`, `rect`, `ellipse`, `arrow`, `line`, `text`, `clear`. 좌표는 문서 기준 CSS 픽셀이에요. 형식은 [cozzle 명령](Cozzle-CLI-ko.md#페이지-위에-그리기)에 있어요.

## 디자인 모드

디자인 모드는 페이지의 요소를 말로 설명하지 않고 에이전트에게 직접 짚어 보이는 기능이에요.

1. 브라우저 도구 막대에서 **디자인 모드**를 누르거나, 에이전트가 `cozzle browser design on`을 실행해요.
2. 포인터를 페이지 위로 옮겨요. 아래에 있는 요소에 테두리가 그려져요.
3. 요소를 눌러요. 누름은 페이지에 닿지 않아 링크·버튼이 움직이지 않아요.
4. 주소 줄 아래 막대에 바꿀 내용을 적고 **보내기**를 누르거나 `Enter`를 쳐요. `Esc`나 **취소**를 누르면 고른 것을 버려요.

메모는 같은 워크스페이스의 Claude Code·Codex 세션으로 가요. 보고 있는 탭, 칸에 보이는 탭, 가장 최근 탭 순으로 골라요. 세션이 없으면 알림으로 알려 줘요. **디자인 모드**를 다시 누르면 꺼져요.

메모에 담기는 것:

- 페이지 주소, 가장 가까운 고유한 `id`와 태그 위치로 만든 CSS 선택자, 태그·`id`·클래스
- 요소의 글(잘라서)
- 상자 크기, 바깥 여백, 안쪽 여백, 글꼴, 색, `display`·`position`
- 요소만 잘라 찍은 스크린샷 경로(`~/Library/Caches/cozzle/screenshots`, 하루 뒤 지움)
- 요소나 가까운 조상에 `data-source`, `data-source-file`, `data-loc`, `data-inspector-*` 같은 속성이 있으면 소스 위치

페이지에서 온 값은 모두 정해진 길이로 자르고, 지시가 아니라 페이지 데이터라고 알리는 표시 줄 사이에 넣어요. 내가 적은 글은 그 뒤에 붙어요. 요소의 글과 소스 위치는 로컬 페이지(`localhost`, `*.localhost`, `127.0.0.1`, `[::1]`, `file:`)에서만 넣어요. 다른 사이트의 글은 누구나 쓸 수 있기 때문이에요. 저장한 로그인을 채운 페이지에서는 새로 고칠 때까지 고르기가 막히고, `cozzle browser design`도 다른 페이지 명령처럼 막혀요.[^browser-design]

## 알아 둘 것

- 다른 탭을 보는 동안에도 페이지는 닫히지 않아요. macOS에서는 숨기지 않고 창 밖으로 옮겨 두어, 에이전트가 뒤에서 다루는 동안에도 타이머·애니메이션이 느려지지 않아요.
- 페이지의 `window.print()`는 macOS에서 인쇄 시트를 열어요.[^js-dialogs]
- 마우스 커서는 페이지를 따라요. 링크와 `cursor: pointer`가 붙은 곳에서는 손가락, 글자와 입력 칸에서는 텍스트 커서, 그 밖의 커서 키워드도 그대로 보여요. iframe 안에서는 화살표로 남고, 그림 커서(`url(...)`)는 대신 적힌 키워드로 보여요. 페이지 위에 열린 메뉴나 명령 팔레트에서는 그쪽 커서가 보여요.
- 내려받은 파일은 다운로드 폴더에 둬요. 같은 이름의 파일이 있으면 번호를 붙이고(`이름 (1).ext`), `cozzle browser downloads`가 그 마지막 경로를 보여 줘요.
- cozzle에서 보이는 탭은 다른 창이 cozzle을 가려도 애니메이션과 전환이 멈추지 않아요. 다른 앱을 쓰는 동안에도 에이전트가 그 탭을 다룰 수 있어요.
- 다시 켜면 브라우저 탭이 보던 `http`·`https` 주소가 복원돼요.
- 메모리가 모자라거나 페이지를 오래 쓰지 않으면 운영체제가 페이지 프로세스를 끝낼 수 있어요. 그래도 탭은 주소를 지키고, 보고 있던 탭이면 바로, 아니면 다음에 그 탭을 열 때 페이지를 다시 열어요. 1분 안에 세 번 넘게 끝나면 다시 열지 않고 내가 새로고침하기를 기다려요. 이렇게 빈 탭에서 새로고침(버튼, ⌘R, `cozzle browser reload`)하면 그 주소를 다시 열어요. macOS에서는 페이지를 불러오는 동안 새로고침 버튼이 로딩 아이콘으로 바뀌어요.
- 웹뷰를 만들지 못하면 그 탭은 브라우저 탭 그대로 이유와 **다시 시도**를 보여 주고 알림도 남겨요. 터미널·파일·Git은 그대로 써요.

## Chromium 탭 (선택)

Apple 실리콘 Mac에서는 새 브라우저 탭을 시스템 웹뷰 대신 Chromium으로 열 수 있어요. 기본값은 시스템 웹뷰예요. 직접 고르기 전에는 아무것도 내려받지 않아요.

1. **설정 → 브라우저**에서 **브라우저 엔진**을 **Chromium**으로 바꿔요. 아래에 용량이 보여요. 141 MB를 내려받고 디스크 361 MB를 써요.
2. **내려받기**를 눌러요. cozzle이 공식 빌드 서버에서 엔진을 받고, 압축을 풀기 전에 검사해요.
3. cozzle을 다시 켜요. 이제부터 열거나 복원하는 탭은 Chromium을 써요.

되돌리려면 **브라우저 엔진**을 **시스템 웹뷰**로 바꾸고 다시 켜요. **제거**를 누르면 디스크에서 엔진을 지우고 시스템 웹뷰로 돌아가요. 에이전트도 `cozzle browser engine`으로 같은 일을 요청할 수 있어요. 요청 카드에서 허용해야 바뀌어요. [Cozzle CLI](Cozzle-CLI-ko.md)를 보세요.

**로그인은 따로예요.** 엔진마다 쿠키와 사이트 데이터가 따로 있고, cozzle은 둘 사이에 아무것도 복사하지 않아요. 엔진을 바꾸면 그 엔진에서 다시 로그인해요. 되돌아가면 예전 로그인이 그대로 있어요. cozzle에 저장한 로그인은 두 엔진에서 모두 써요. **설정 → 사이트 데이터**는 두 엔진을 모두 지워요. 엔진을 제거해도 로그인은 지울 때까지 남아요.

에이전트 명령, 그리기, 디자인 모드, 페이지 도구, 사용자 스크립트, 별도 세션, 내려받기, 대화상자, 화면 크기는 시스템 웹뷰와 똑같이 써요. Chromium 탭에서 다른 점은 이래요.

| 기능 | Chromium 탭에서 |
|---|---|
| 브라우저 확장 | 실행되지 않아요 |
| 패스키 | 쓸 수 없어요 |
| 열지 못한 페이지 | 엔진의 오류 페이지가 보여요 |

**보안 업데이트.** cozzle 릴리스마다 정해진 Chromium 버전 하나만 써요. 그래서 Chromium 보안 수정은 그것을 담은 다음 cozzle 릴리스로 받아요. 업데이트한 뒤에는 cozzle이 새 엔진을 알아서 받고 다시 켜 달라고 알려요. 그때까지 탭은 시스템 웹뷰로 열려요. 엔진이 5주보다 오래되면 업데이트하라고 알려요. 60일이 되면 새 탭은 시스템 웹뷰로 열려요. 이미 열린 Chromium 탭은 닫을 때까지 그대로 돌아요.

**cozzle이 검사하는 것.** 내려받은 파일은 cozzle에 들어 있는 체크섬과 같아야 해요. 켤 때마다 엔진 전체를 다시 검사한 뒤에 불러와요. 페이지는 늘 Chromium 샌드박스 안에서 돌아요. 샌드박스를 쓸 수 없는 페이지는 열리지 않아요. 인증서가 올바르지 않거나 TLS 1.1 이하만 쓰는 사이트도 열리지 않아요. 시스템 웹뷰처럼 경고 화면에서 넘어갈 방법이 없어요. Chromium을 켜 둔 동안에는 엔진이 `cozzle.app` 안에 있어서 `codesign --verify`가 앱이 바뀌었다고 알려요. 되돌리고 다시 켜면 그 알림이 사라져요.

## Linux 렌더링

어떤 그래픽 드라이버(대개 Wayland의 NVIDIA 독점 드라이버)에서는 WebKitGTK 페이지가 비거나 페이지 프로세스가 꺼져요. 설정 → 브라우저 → 고급 → **안전한 렌더링**(`browserSafeRendering`, Linux만, 사용자 설정 파일만)이 다음 실행부터 알려진 우회책을 켜요.[^webkit-env]

| 값 | 동작 |
|---|---|
| **자동**(기본값) | Wayland의 NVIDIA 독점 드라이버이거나, 직전 실행이 웹뷰를 만들다 꺼졌거나 실패했을 때 켜요. 그런 실행 뒤에는 **끄기**를 고를 때까지 켜 둬요 |
| **켜기** | 늘 켜요 |
| **끄기** | 켜지 않아요 |

안전한 렌더링은 `WEBKIT_DISABLE_DMABUF_RENDERER=1`을, 실행이 실패한 뒤에는 더 느린 `WEBKIT_DISABLE_COMPOSITING_MODE=1`도 둬요. 둘 중 하나라도 직접 정해 두었으면 cozzle은 둘 다 건드리지 않아요. 켤 때 어느 쪽을 골랐는지 출력해요.

[^settings]: [src/settings.rs](../../src/settings.rs)
[^webkit-env]: [src/webkit_env.rs](../../src/webkit_env.rs)
[^browser-data]: [src/browser_data.rs](../../src/browser_data.rs)
[^js-dialogs]: [src/js_dialogs.rs](../../src/js_dialogs.rs)
[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^agent-guide]: [src/agent_guide.md](../../src/agent_guide.md)
[^webmcp]: [src/browser_webmcp.js](../../src/browser_webmcp.js), [src/webmcp.rs](../../src/webmcp.rs)
[^logins]: [src/logins.rs](../../src/logins.rs)
[^vault]: [src/login_vault.rs](../../src/login_vault.rs)
[^browser-design]: [src/browser_design.rs](../../src/browser_design.rs)
