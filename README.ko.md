[English](README.md) | **한국어** | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">웹 개발자를 위한 ADE, cozzle</h3>

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/scorecard.svg" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/downloads.svg" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

<p align="center">에이전트가 웹 화면을 고치면, 내가 보고 있는 바로 그 브라우저 탭에서 결과를 스스로 확인해요. 터미널, 브라우저, Git을 창 하나에서 써요. 에이전트는 로그인한 사이트에서도 일해요. 비밀번호는 보지 못해요.</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="에이전트가 페이지에서 넘친 버튼을 표시해 고친 뒤 다시 확인하는 장면, 여러 에이전트의 상태가 나란히 보이는 장면, 권한 요청을 카드에서 허용하는 장면"></p>

<a id="install"></a>
## 설치

**macOS**(Apple 실리콘, Intel). 터미널에서 이 명령을 실행하세요.

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

스크립트가 최신 릴리스를 받아 `SHA256SUMS.txt`로 확인해요. 그다음 `cozzle.app`을 `/Applications`(또는 `~/Applications`)에 넣어요. 새 버전이 나오면 cozzle이 **지금 업데이트**를 보여 줘요. 누르면 같은 방식으로 스스로 업데이트해요.

Homebrew로도 설치할 수 있어요.

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

[Releases](https://github.com/teamBuzzle/cozzle/releases)에서 `.dmg`를 받아도 돼요. 다만 Apple Developer ID 서명이 없어서 처음 열 때 macOS가 막아요. macOS 15부터는 우클릭 → 열기로도 열리지 않아요. `.dmg`로 설치했다면 cozzle을 한 번 열어 본 뒤 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 누르거나, `xattr -dr com.apple.quarantine /Applications/cozzle.app`을 실행하세요. 위 설치 명령과 Homebrew는 내려받은 파일의 격리 표시를 지워요. 그래서 이 단계가 필요 없어요.

**Linux**(x86_64·aarch64, Ubuntu 24.04처럼 glibc 2.39 이상, WebKitGTK 4.1 필요). 같은 명령이 `cozzle`과 `cozzle-cli`를 `~/.local/bin`에, 메뉴 항목을 `~/.local/share/applications`에 넣어요. 업데이트하려면 명령을 다시 실행하거나 업데이트 카드의 **지금 업데이트**를 누르면 두 파일이 제자리에서 바뀌어요. 패키지 관리자로 모든 사용자에게 설치할 수도 있어요. 서명된 cozzle 저장소를 한 번만 추가하세요([방법](docs/wiki/Getting-Started-ko.md#apt-dnf로-설치하기-linux)). 그다음 `sudo apt install cozzle`(Ubuntu 24.04 이상, Debian 13)이나 `sudo dnf install cozzle`(Fedora 44 이상)을 실행하세요. 업데이트도 패키지 관리자로 받아요. 서명 키의 지문은 `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`예요. 2031-12-26까지 쓸 수 있어요.

**Windows**(x86_64). [Releases](https://github.com/teamBuzzle/cozzle/releases)에서 `cozzle-v<버전>-windows-x86_64.zip`을 받아 푼 뒤 `cozzle.exe`를 실행하세요. 코드 서명이 없어서 처음 켤 때 SmartScreen이 경고할 수 있어요(추가 정보 → 실행).

**프롬프트로 설치하기**(macOS·Linux·Windows). Claude Code, Codex, Gemini CLI 같은 코딩 에이전트를 이미 쓴다면 이 프롬프트를 붙여 넣으세요. cozzle을 설치해 달라는 내용이에요. 답은 내 언어로 해요.

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

에이전트가 [에이전트용 설치 안내](docs/AGENT_INSTALL.md)를 따라 설치해요. 받은 파일은 `SHA256SUMS.txt`로 확인해요. 이미 설치한 cozzle을 바꾸기 전에는 먼저 물어요. 끝나면 버전, 설치 위치, 지우는 방법을 알려 줘요. 설치하는 파일은 위와 같아요. 그래서 서명이 없다는 위 안내도 똑같이 적용돼요.

자세한 설치 방법과 문제 해결은 [시작하기](docs/wiki/Getting-Started-ko.md#1-설치하기)에 있어요.

Claude Code, Codex 같은 터미널 에이전트와 함께 써요. ADE는 에이전트 개발 환경(Agentic Development Environment)을 뜻해요. 버즐 팀이 Rust와 [gpui](https://www.gpui.rs/)로 만들어요. 버즐을 만드는 데 매일 써요.

cozzle 앱은 내 컴퓨터에서만 돌아가요. 연결한 에이전트는 각자 제공자의 API와 통신해요.

## 한눈에 보기

- **에이전트 브라우저 포인트: 에이전트가 페이지를 직접 짚어 줘요.** 내가 보고 있는 브라우저 탭의 바로 그 자리에 상자, 화살표, 이름표를 그려요. 따로 부탁하지 않아도 알아서 짚어 줘요.
- **에이전트가 만드는 페이지를 바로 봐요.** 에이전트는 코드를 쓴 뒤 내 앞에 열린 브라우저 탭에서 페이지를 시험해요. 클릭 하나하나가 보여요. 이상한 곳이 있으면 고친 뒤 다시 확인해요.
- **남기기 전에 무엇이 바뀌었는지 확인해요.** Claude Code의 차례마다 파일을 따로 저장해 둬요. 지금 에이전트가 고치는 파일도 보여요. 변경 줄에 댓글을 달아 에이전트에게 돌려보낼 수 있어요.
- **어느 에이전트가 나를 기다리는지 바로 알아요.** 기다리는 탭은 사이드바에서 노랗게 표시돼요. 권한 요청은 카드로 떠요. 터미널을 찾아다니지 않아도 바로 답할 수 있어요.
- **한 가지 일을 여러 에이전트에게 맡긴 뒤 가장 좋은 결과만 남겨요.** 에이전트마다 자기 git worktree가 있어서 서로 부딪히지 않아요. 결과를 나란히 비교해 마음에 드는 것을 병합하세요. 나머지는 닫으면 돼요.
- **하던 곳에서 다시 시작해요.** cozzle을 다시 켜거나 업데이트해도 터미널은 계속 돌아가요. 워크스페이스·탭·브라우저 페이지가 돌아와요. 에이전트는 세션을 이어 가요.
- **코드는 내 컴퓨터를 떠나지 않아요.** 계정도, cozzle 서버도, 텔레메트리도 없어요. 라이선스는 MIT예요.

## 기능

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>에이전트 브라우저 포인트</h3>
      <p>에이전트가 무엇을 말하는지 페이지 위에서 바로 보여 줘요. 내가 보고 있는 브라우저 탭에 상자, 화살표, 이름표를 그려요. 어느 버튼 이야기인지 짐작하지 않아도 돼요.</p>
      <ul>
        <li>버그 설명, 디자인 의견, 검토에 써요. 해당 요소에 바로 표시해요. 한 줄 설명도 붙여요.</li>
        <li>표시 옆에서 바로 답할 수 있어요. 에이전트가 “이 버튼이에요, 저 버튼이에요?”처럼 물어요. 필요 없는 표시는 직접 지울 수 있어요.</li>
        <li>스크롤하면 표시도 같이 움직여요. 클릭은 막지 않아요.</li>
        <li>새로고침하거나 다시 켜도 남아 있어요. 탭이 다른 주소로 가거나 에이전트가 지우면 사라져요.</li>
      </ul>
      <p><a href="docs/wiki/Browser-ko.md#에이전트-브라우저-포인트">더 보기 →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="에이전트가 카드 밖으로 넘친 버튼에 빨간 상자와 이름표를 그린 뒤, 고친 버튼을 초록색으로 다시 표시하는 장면"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>에이전트 여럿을 나란히</h3>
      <p>저장소 우클릭 메뉴에서 설치한 지원 에이전트나 일반 터미널을 각자의 git worktree와 브랜치에서 바로 띄워요. <b>여러 에이전트로 시도…</b>를 고르면 같은 일을 에이전트 네 개까지 한꺼번에 맡길 수 있어요. 일이 끝나면 <b>나란히 비교</b>가 시도마다 한 열씩 변경 내용과 페이지 미리보기를 보여 줘요. <b>이것을 병합하고 나머지 닫기</b>를 누르면 고른 결과만 남아요.</p>
      <ul>
        <li><b>이 파일 가져오기</b>로 다른 시도에서 파일 하나만 가져와요.</li>
        <li><b>병합하고 worktree 닫기</b>는 브랜치를 저장소로 가져온 뒤 정리해요. <b>worktree 닫기</b>는 브랜치를 남겨요. <code>.env</code>처럼 Git이 무시하는 파일이 든 폴더는 휴지통으로 옮겨요.</li>
        <li>충돌이 나면 멈춘 뒤 Git 그래프를 열어요. 커밋하지 않은 작업을 버리기 전에는 꼭 물어요.</li>
        <li>에이전트도 cozzle CLI로 worktree를 만들거나 병합할 수 있어요.</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs-ko.md#에이전트마다-worktree">더 보기 →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="에이전트 셋이 각자의 worktree에서 같은 일을 한 뒤 결과를 열로 나란히 비교하는 장면"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>내장 브라우저</h3>
      <p>브라우저 탭은 운영체제 웹뷰를 써요. 에이전트는 사용자가 보고 있는 바로 그 탭을 다뤄요. 페이지 열기, 클릭, 입력, 콘솔과 네트워크 읽기를 해요. 상자·화살표·이름표를 그려 무엇을 말하는지 보여 주기도 해요. 한 번 로그인하면 다시 켠 뒤에도 모든 탭에서 로그인이 유지돼요. Apple 실리콘 Mac에서는 Chromium을 따로 내려받아 탭을 열 수도 있어요. 로그인은 엔진마다 따로예요.</p>
      <ul>
        <li><b>디자인 모드</b>: 요소를 누른 뒤 바꿀 내용을 적으면 에이전트가 그 요소의 선택자·스타일·스크린샷을 받아요.</li>
        <li>모바일·태블릿·PC·TV 화면 크기, 그리고 사이트가 에이전트용 도구를 내놓으면 쓰는 페이지 도구(WebMCP). 도구가 있으면 주소 칸에 WebMCP 배지가 떠요. 누르면 목록이 나와요.</li>
        <li>사이트가 에이전트용으로 표시한 폼도 페이지 도구가 돼요. 에이전트가 폼을 채우면 내가 확인한 뒤 제출해요. 사이트가 허락한 폼만 에이전트가 바로 제출해요. 사이트의 페이지 도구 설정이 잘못되면 cozzle이 그 문제를 에이전트와 페이지 콘솔에 알려 줘요.</li>
        <li>저장한 로그인은 macOS에서는 키체인에, Linux와 Windows에서는 암호화한 보관함에 있어요. 에이전트는 정확히 그 사이트에서 채우기만 해요. 비밀번호는 보지 못해요. 직접 로그인하거나 가입하면 비밀번호를 저장할지 묻는 막대가 떠요.</li>
        <li>패스키 요청은 사용자만 시작할 수 있어요. 에이전트는 못 해요. macOS에서는 Apple의 패스키 권한이 든 빌드가 필요해요. 지금 릴리스에는 그 권한이 없어요.</li>
        <li>에이전트가 로그인, 인증 코드, 캡차처럼 사용자가 직접 할 일을 부탁하면 브라우저 탭 위에 할 일이 떠요. <b>나중에</b>·<b>다 했어요</b> 버튼도 있어요. 탭 아이콘은 손 모양으로 바뀌어요. 소리 나는 알림도 와요.</li>
        <li>에이전트가 다른 계정으로 확인할 때는 쿠키·저장소를 따로 쓰는 별도 세션(<code>browser open --session qa</code>)으로 사이트를 열어요. 내 로그인은 그대로 남아요. 그 탭에는 쿠키 아이콘이 붙어요. 사이드바에는 <b>로그인 따로</b>와 세션 이름도 보여요.</li>
        <li>로그인 팝업이 그 팝업을 연 페이지 위에 떠요. 흔한 브라우저처럼 결과를 페이지에 돌려줘요. 팝업 위에는 늘 실제 주소가 보여요. 에이전트는 다른 탭처럼 팝업도 다뤄요.</li>
        <li>주소 칸에서 웹 주소와 로컬 파일을 열 수 있어요. 고른 검색 엔진으로 검색도 해요. 내려받은 파일은 다운로드 폴더로 가요.</li>
        <li>사용자가 직접 설치한 확장(macOS 15.4 이상, Windows)과 사용자 스크립트, 웹 인스펙터, 확대·축소, 시작 페이지, macOS에서 인쇄도 돼요. 페이지 대화상자는 그 탭 안의 카드로 떠요. 그래서 다른 탭을 막지 않아요.</li>
      </ul>
      <p><a href="docs/wiki/Browser-ko.md">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="에이전트가 터미널에서 일하며 옆 브라우저 탭의 로컬 페이지를 새로 고치는 장면"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="주소 칸의 WebMCP 배지를 눌러 페이지가 내놓은 도구 두 개(search_flights, book_flight)의 목록을 연 화면"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Git 그래프</h3>
      <p>Git 그래프 탭은 커밋 줄기, 브랜치·태그 이름표, 작성자 사진, 커밋마다 바뀐 파일을 보여 줘요. 백그라운드에서 fetch해요. 그래서 에이전트가 푸시하는 동안에도 늘 최신이에요. 자주 하는 일은 우클릭 한 번이면 돼요. 작업을 잃을 수 있는 동작은 먼저 물어요.</p>
      <ul>
        <li>체크아웃, 브랜치·태그 만들기, cherry-pick, revert, 병합, rebase, reset, squash, 커밋 삭제, 메시지 고치기, 커밋 비교, 코드 호스트에서 열기.</li>
        <li>도구 줄에서 fetch, pull, push, 브랜치 게시, 새 브랜치, stash. stash도 그래프에 보여요.</li>
        <li>충돌 막대에서 <b>현재 쪽 받기</b>, <b>들어오는 쪽 받기</b>, <b>둘 다 받기</b>를 골라요. 답이 분명한 충돌은 알아서 풀어요. 한 번 푼 방식은 다음에 다시 써요.</li>
        <li>로컬 <code>.env</code>처럼 Git이 무시하는 파일이 덮어써질 상황이면 cozzle이 먼저 멈춰요. 어떤 파일인지도 알려 줘요.</li>
        <li>검색, 끌어서 넓이를 바꾸는 열. 좁은 탭에서는 옆으로 스크롤해요.</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph-ko.md">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="브랜치 줄기, 커밋 상세, 우클릭 메뉴가 보이는 Git 그래프 탭"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>파일 편집기</h3>
      <p>트리에서 파일을 열어 에이전트 옆에서 고쳐요. 35개 언어의 구문 강조와 언어 서버가 있어요. 코드 완성, 정의로 가기, 참조 찾기, 이름 바꾸기, 서식 정리를 할 수 있어요. 문제는 줄 안에 바로 보여요. <b>에이전트로 고치기</b>로 에이전트에게 넘길 수 있어요. 줄을 골라 <b>에이전트에게 묻기</b>를 하면 제안된 변경이 차이로 떠요. <b>적용</b>이나 <b>버리기</b>를 고르면 돼요.</p>
      <ul>
        <li>Git 상태가 색으로 보이는 파일 트리에서 만들기, 이름 바꾸기, 옮기기, 복사, 삭제(휴지통으로)를 해요.</li>
        <li>여러 커서와 세로 선택, 구문 단위로 선택 넓히기, 파일·기호로 이동, 뒤로·앞으로, 마지막 커밋과 다른 줄 표시와 <b>변경 되돌리기</b>.</li>
        <li>언어 서버는 설명·시그니처 카드, 구현 찾기, 미리 보고 이름 바꾸기, 저장할 때 서식 정리, 워크스페이스 기호도 줘요. 안내가 뜨면 <b>신뢰</b>, <b>설치</b>, <b>다시 시도</b> 중 하나만 누르면 돼요.</li>
        <li>구석의 문제 수, <code>F8</code>·<code>⇧F8</code>로 문제 사이 이동, 문제 카드나 키보드로 고르는 빠른 수정.</li>
        <li>프로젝트에 설정이 있으면 ESLint·Biome·Ruff가 언어 서버 옆에서 함께 돌아요. 그 문제와 빠른 수정이 같은 자리에 보여요.</li>
        <li>신뢰한 폴더에서 프로젝트에 서식 도구 설정이 있으면 저장할 때 그 도구(Prettier, Biome, Ruff, rustfmt, Go는 gofmt)로 서식을 정리해요.</li>
        <li><b>문제</b> 패널은 열린 파일의 문제를 파일별로 보여요. 누르면 그 자리로 가요. <b>에이전트로 고치기</b>로 에이전트에게 맡길 수도 있어요.</li>
        <li>선택해서 켜는 Vim 키, 그리고 Python과 C·C++·Rust·Swift 디버거.</li>
        <li>커서 줄을 누가, 언제, 어느 커밋에서 바꿨는지 보여 줘요.</li>
        <li>20MB까지 편집할 수 있어요. 50MB까지는 읽기 전용으로 열려요. 입력이 느려질 만한 곳에서는 긴 줄 바꿈과 언어 서버를 꺼요.</li>
        <li>오류는 쉬운 말과 할 일로 알려 줘요. 파일이 디스크에서 바뀌면 <b>디스크에서 다시 읽기</b>나 <b>내 변경 유지</b>를 골라요. 저장에 실패하면 <b>다시 시도</b>를 눌러요. 저장하지 않은 탭은 표시가 붙어요. 닫을 때 먼저 물어요.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor-ko.md">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="파일 편집기가 줄 안에 보여 준 문제를 에이전트로 고치기로 에이전트에게 넘기는 장면"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>이미지와 동영상</h3>
      <p>cozzle 안에서 그림과 동영상을 바로 확인해요. 이미지는 확대·축소와 애니메이션을 지원하는 뷰어로 열려요. 크기, 색상, 카메라, 촬영일, 위치 같은 세부사항도 보여요.</p>
      <ul>
        <li>터미널에 나온 이미지 경로에 포인터를 잠시 두면 옆에 그림이 보여요. ⌘클릭하면 뷰어로 열려요.</li>
        <li>SVG는 그림과 글을 오가며 볼 수 있어요.</li>
        <li>Claude Code에 붙인 그림, Claude Code가 읽은 그림, 모드가 그린 그림도 터미널에 나와요.</li>
        <li>동영상(MP4, MOV, WebM)도 같은 뷰어에서 재생해요. 길이, 코덱, 프레임 속도, 비트레이트도 보여 줘요. 제목, 만든 사람, 키워드, 촬영일을 바꾸거나 위치를 지우는 일은 <code>cozzle media</code> 명령으로 해요.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor-ko.md#이미지-보기">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="터미널에는 스크립트가 저장한 스크린샷 목록이 있어요. 마지막 파일 경로 아래에 쇼핑몰 페이지 미리보기가 떠 있어요. 그 옆 이미지 뷰어에는 해 질 녘 산 그림과 크기, 촬영일, 카메라가 보여요."></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>터미널, 탭, 화면 나누기</h3>
      <p>터미널 탭은 Ghostty 엔진으로 돌아요. 쓰던 Ghostty 글꼴과 색을 그대로 쓸 수 있어요. cozzle을 다시 켜거나 업데이트해도 터미널은 계속 돌아요. 탭 이름은 Claude Code나 <code>npm run dev</code>처럼 그 안에서 도는 것을 따라가요. 화면은 여러 칸으로 나눌 수 있어요. 탭은 칸 사이로 끌어 옮겨요. 프로젝트 여러 개를 워크스페이스로 열어 둘 수도 있어요.</p>
      <ul>
        <li>지나간 출력까지 찾을 수 있어요. 링크는 cozzle 브라우저나 기본 브라우저로 열어요.</li>
        <li>이미지를 붙여넣으면 에이전트가 읽어요. 파일은 붙여넣거나 터미널에 끌어다 놓으면 경로로 들어가요. 여러 줄 붙여넣기는 먼저 물어요.</li>
        <li>복사·붙여넣기·지우기·화면 나누기·같은 폴더에서 새 터미널이 있는 우클릭 메뉴, <code>⌘←</code>·<code>⌥⌫</code> 같은 macOS 줄 편집 키, 글꼴·테마·커서·벨·스크롤·스크롤백 설정.</li>
        <li>프로그램이 도는 탭을 닫을 때는 먼저 물어요. 무언가 돌고 있을 때 끄면 <b>모두 끝내고 종료</b>와 <b>백그라운드에서 계속</b> 중에 골라요.</li>
        <li>탭은 터미널, 브라우저, Git 그래프, 파일 편집기 네 가지예요. 이름 바꾸기, 순서 바꾸기, 복제, 닫기를 할 수 있어요. 탭 아이콘은 그 안에서 도는 것을 보여 줘요. 양쪽 사이드바는 넓이를 바꾸거나 숨길 수 있어요.</li>
        <li><b>하위 워크스페이스</b>로 한 가지 일의 탭을 사이드바에서 이름 하나로 묶어요. 이름을 누르면 그 탭만 보여요. 접어 둘 수도 있어요. 알림도 골라 볼 수 있어요. 에이전트가 연 탭은 그 에이전트의 터미널이 있는 묶음에 들어가요.</li>
        <li><b>탭 ID 복사</b>는 에이전트에게 붙여 넣을 한 줄을 복사해요. 어떤 탭인지와 다루는 명령이 들어 있어요.</li>
        <li>탭을 우클릭하면 그 탭을 맡은 에이전트가 보여요. 그 에이전트로 바로 갈 수 있어요.</li>
        <li>모든 동작을 찾아 실행하는 명령 팔레트, <code>⌘</code>를 누르고 있으면 보이는 단축키 이름표.</li>
      </ul>
      <p><a href="docs/wiki/Terminal-ko.md">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="터미널 탭을 여러 칸으로 나눈 뒤 탭 하나를 새 칸으로 끌어 옮기는 장면"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>에이전트가 바꾼 것 검토하기</h3>
      <p>파일 트리 아래 <b>AI 편집 중</b>에 지금 에이전트가 고치는 파일이 에이전트 이름과 함께 떠요. cozzle은 차례가 시작될 때마다 워크스페이스 파일을 체크포인트로 남겨요. Git 기록과는 따로예요. 그 차례에 무엇이 바뀌었는지 볼 수 있어요. 원하는 차례로 파일을 되돌릴 수도 있어요. 체크포인트는 Claude Code, Gemini CLI, Qwen Code, GitHub Copilot CLI에서 돼요. 변경 사항 패널에서는 변경 줄에 댓글을 달아 그 파일을 마지막에 고친 에이전트에게 보내요.</p>
      <ul>
        <li>저장소마다 스테이지, 스테이지 해제, 버리기, 커밋, 마지막 커밋 고치기, <b>커밋하고 올리기</b>, <b>커밋하고 동기화</b>.</li>
        <li>풀 리퀘스트 카드에 검사, 리뷰 결정, 해결하지 않은 댓글이 보여요. 실패한 로그나 댓글은 에이전트에게 한 번에 보낼 수 있어요.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels-ko.md#체크포인트">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="에이전트 차례가 바꾼 파일을 체크포인트에서 여기로 파일 되돌리기로 원래대로 돌려놓는 장면"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>에이전트가 읽는 설정</h3>
      <p>에이전트 패널에는 컴퓨터나 프로젝트에서 찾은 에이전트마다 탭이 있어요. 에이전트가 읽는 설정을 일을 맡기기 전에 볼 수 있어요.</p>
      <ul>
        <li>지침, 규칙, 스킬, 서브에이전트, 명령, MCP 서버, 훅과 각각이 들어 있는 파일을 보여 줘요.</li>
        <li><b>세션</b>에서 지난 세션을 누르면 이어서 열려요.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels-ko.md#에이전트">더 보기 →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="에이전트 다섯 개의 탭이 있는 에이전트 패널에서 Claude Code가 프로젝트에서 읽는 스킬을 보여 주는 화면"></td>
  </tr>
</table>

### 그 밖에

**에이전트와 알림** ([자세히](docs/wiki/AI-Agents-ko.md))
- cozzle 터미널에서 평소처럼 `claude`나 `codex`를 실행하세요. 브라우저·터미널·편집기 쓰는 법은 cozzle이 에이전트에게 알려 주니 따로 설정할 것이 없어요.
- 에이전트 탭에 브랜치와 **작업 중**, **입력 대기**, **마침** 표시가 붙어요. 탭마다 읽지 않은 알림 수가 붙어요. 알림 맨 위 **확인할 것**에는 답을 기다리는 요청이 모두 모여요.
- 권한 요청, 질문, 계획 승인은 **허용**, **세션 동안 허용**, **거부**나 선택지가 있는 카드로 떠요. **터미널로 이동**을 누르면 물어 온 탭으로 가요. 계획을 허용할 때는 Claude Code가 알아서 진행할지, 수정할 때마다 물을지 고를 수 있어요. 어떤 모드로 진행하는지는 버튼에 적혀 있어요. 카드는 요청을 끝까지 보여 줘요. macOS, Linux, Windows의 시스템 알림에는 **거부** 버튼이 있어요([자세히](docs/wiki/AI-Agents-ko.md#권한과-질문에-앱에서-답하기)).
- 터미널에 에이전트의 물음이 떠 있지 않은 동안에는 카드 버튼이 꺼져요. 이때 **터미널에서 답하세요**가 보여요. 물음이 뜨면 버튼이 다시 켜져요.
- 차례를 마쳤을 때, 요청이 왔을 때, 실패했을 때 시스템 알림이 와요. 알림과 소리는 종류별로 끌 수 있어요([자세히](docs/wiki/Settings-ko.md#일반)). 여러 탭이 같은 Claude Code 세션을 이어 받으면 가장 나중 탭만 알려요. macOS에서는 워크스페이스마다, 탭마다, 또는 하나로 묶어서 보여 줘요.
- 서브에이전트는 자신을 띄운 탭 아래에 상태와 함께 보여요. 일하고 있는 Claude Code 서브에이전트를 누르면 그 에이전트의 터미널로 가요. 거기서 메시지를 보낼 수 있어요. 나머지는 기록이 리더 옆에 열려요([자세히](docs/wiki/AI-Agents-ko.md#서브에이전트)). 차례가 끝난 뒤에도 Claude Code가 돌리는 명령과 모니터도 여기에 보여요. 에이전트 팀의 팀원은 리더 옆 탭으로 열려요. 리더 탭 아래에 모여 보여요. 끝난 팀원은 한 번 눌러 모두 닫아요.
- 백그라운드로 보낸 Claude Code 세션이 상태와 함께 사이드바에 보여요. 누르면 탭으로 열려요. 나를 기다리면 알림이 와요([자세히](docs/wiki/AI-Agents-ko.md#백그라운드-세션-보기)). macOS와 Linux에서 돼요.
- 에이전트는 ID로 어느 탭이든 다뤄요([자세히](docs/wiki/Cozzle-CLI-ko.md#다른-탭에-입력하기)).
  - 터미널 탭: 입력하기, Ctrl+C 같은 키 보내기, 출력 기다리기
  - 편집 탭: 저장하지 않은 글 읽기, 저장하기, 다시 읽기
  - 브라우저 탭: 새로고침
  - 모든 탭: 옮기기
  - 자기가 열지 않은 터미널에 입력하기 전에는 **허용**, **이 탭에서 허용**, **거부** 중에 고르게 해요. **이 탭에서 허용**은 cozzle을 다시 켜도 유지돼요.
- 에이전트가 `cozzle git`과 `cozzle pr`로 커밋, 푸시, 풀 리퀘스트 열기를 해요. 무언가를 바꿀 때마다 **허용**을 먼저 받아요([자세히](docs/wiki/Cozzle-CLI-ko.md)).
- 에이전트는 새 탭을 열기 전에 자기가 다 쓴 탭을 이어서 써요. 내가 열었거나, 보고 있거나, 손댄 탭은 건드리지 않아요([자세히](docs/wiki/Cozzle-CLI-ko.md#다시-쓰는-탭)).
- 에이전트가 `cozzle settings set`으로 설정을 바꿔요. 붙여넣기 확인 끄기처럼 보호를 약하게 하는 변경은 **허용**을 눌러야 적용돼요([자세히](docs/wiki/Cozzle-CLI-ko.md#설정-바꾸기)).
- 에이전트는 내가 쓰는 기능을 그대로 써요. Git 작업, 파일, 풀 리퀘스트, 중단점, 언어 서버, 저장한 로그인까지요. 지우거나 공개하거나 설치하는 일은 내가 **허용**해야 실행돼요([자세히](docs/wiki/Cozzle-CLI-ko.md#그-밖)).
- 상태 줄에 돌고 있는 에이전트의 모델, 남은 컨텍스트, 요금제 한도(5시간, 주간, 모델별 주간, 추가 사용량)가 보여요.
- 에이전트가 일하는 동안 컴퓨터가 잠들지 않아요. 권한 확인 없이 실행은 원할 때만 켜는 스위치예요. 기본은 꺼짐이에요.
- 설정에 규칙을 한 번 적으면 cozzle에서 시작하는 에이전트가 모두 받아요. 모든 워크스페이스에도, 한 워크스페이스에만도 정할 수 있어요.

**풀 리퀘스트와 이슈** ([자세히](docs/wiki/GitHub-ko.md))
- 변경 사항 패널이 로그인해 둔 `gh`로 브랜치의 풀 리퀘스트를 보여 줘요. **PR 만들기**와 **병합**도 할 수 있어요. 병합은 그 자리에서 한 번 더 물어요.
- **이슈**에 열린 이슈가 보여요. **시작**을 누르면 새 worktree의 `#123` 탭에서 그 이슈로 에이전트를 시작해요. 에이전트 한도를 넘는 이슈는 대기열에서 기다려요.
- GitLab(gitlab.com과 자체 설치)은 `glab`으로, Gitea와 Forgejo는 `tea`로 똑같이 돼요. 다만 Gitea와 Forgejo에서는 리뷰 댓글과 로그가 빠져요. Bitbucket은 링크만 돼요. 자체 설치 서버는 `gitHosts` 설정에 적어요. 그 밖의 원격은 일반 git으로 써요.

**원격 폴더와 컨테이너**
- 사이드바에서 워크스페이스를 끌어 순서를 바꿔요. worktree는 저장소와 함께 움직여요.
- worktree를 닫을 때 브랜치에 없는 커밋이 있으면 먼저 물어봐요. 그 커밋은 새 브랜치에 남길 수 있어요.
- **원격 폴더 열기…**로 `user@host:/경로`를 시스템 `ssh`로 열어요. 터미널과 에이전트가 그 호스트에서 돌아요. 다시 켜면 다시 연결돼요. 파일·검색·변경 사항 패널과 파일 편집기, Git 그래프도 같은 연결로 서버에서 동작해요([자세히](docs/wiki/Workspaces-and-Tabs-ko.md#ssh-원격-폴더)).
- **SSH 로그인**(설정 → 터미널)을 저장하면 터미널과 파일 탭에 입력 없이 로그인해요. **테스트**를 누르면 서버에서 셸과 SFTP 중 무엇을 쓸 수 있는지 알려 줘요. 비밀번호와 키 암호 문구는 macOS 키체인이나 암호화된 보관함에만 둬요. 에이전트는 내 허락을 받아야 써요([자세히](docs/wiki/Security-and-Privacy-ko.md#저장한-ssh-로그인)).
- 파일 탭에서는 SFTP로 파일을 주고받아요. 끌어다 놓으면 올라가요. 진행도 보여요. 같은 이름이 있으면 어떻게 할지 골라요.
- **컨테이너에서 새 에이전트**는 Claude Code나 Codex를 워크스페이스 폴더만 보이는 `docker`·`podman` 컨테이너에서 돌려요. 홈 폴더, SSH 키, 다른 저장소는 보이지 않아요. 모든 capability를 빼요. 로그인은 볼륨에 남아요([자세히](docs/wiki/Agent-Containers-ko.md)).
- **컴퓨터 제어**(macOS, Linux의 X11과 Windows는 실험 기능, 기본은 꺼짐)를 켜면 에이전트가 메모나 메일 같은 다른 앱을 써요. 앱마다 직접 허락해요. 무엇을 하는지 막대로 보여 줘요. `⌃⌥Esc`를 누르면 멈춰요. macOS에서는 에이전트가 앱 위에 표시도 그려요. 그 자리에서 질문도 해요([자세히](docs/wiki/Computer-Use-ko.md)).

**검색** ([자세히](docs/wiki/Side-Panels-ko.md#검색))
- 입력하는 대로 워크스페이스 전체를 검색해요. 대소문자 구분, 단어 단위, 정규식, 포함·제외 파일을 고를 수 있어요. 바꾸기는 하나만, 파일 하나만, 전부 가운데 골라요.

**설정, 업데이트, 보고서** ([자세히](docs/wiki/Settings-ko.md))
- 설정마다 모든 프로젝트에 저장할지, 팀과 나눌 수 있는 프로젝트 파일에 저장할지 골라요. 설정은 이름으로 찾을 수 있어요. 모든 단축키 목록도 있어요. macOS에서는 메뉴 막대도 다 갖췄어요.
- 화면 언어는 8개예요. 기본은 시스템 언어를 따라요. 시스템의 "동작 줄이기"가 켜져 있으면 화면 움직임을 꺼요.
- **권한**에서 macOS가 cozzle에 허락한 것을 봐요. **카메라**와 **마이크**는 그것이 필요한 웹사이트를 위해 macOS에 먼저 허락을 구해요.
- **지금 업데이트**는 새 버전을 받아 서명과 체크섬을 확인해요. 그다음 터미널을 살려 둔 채 하던 자리에서 다시 켜요([자세히](docs/wiki/Security-and-Privacy-ko.md#업데이트-서명)).
- cozzle은 켠 뒤와 6시간마다 새 버전을 확인해요. 설정 → 일반의 **자동 확인 시각**에서 하루 중 확인할 시각을 고를 수 있어요. **업데이트 자동 확인**을 끄면 확인하지 않아요.
- cozzle이 비정상 종료되거나 멈추면 보고서를 이 컴퓨터에만 남기고(보내지 않아요) 다음 실행 때 알려 줘요. 이슈에 그 파일을 첨부하면 돼요([자세히](docs/wiki/Feedback-and-Issues-ko.md#충돌과-멈춤-보고서)).

cozzle이 보내는 네트워크 요청은 [보안과 릴리스 검증](#security)에 전부 적었어요.

## 지원하는 에이전트

cozzle 터미널에서 아래 에이전트를 실행하면 cozzle이 알아봐요. 설치와 로그인은 사용자가 직접 해요. 모든 에이전트에서 아래 기능이 돼요.

- 탭에 이름과 **작업 중** 표시가 붙어요.
- 일하는 동안 컴퓨터가 잠들지 않아요.
- 훅·알림·터미널 벨로 사용자를 부르면 **입력 대기**가 떠요.

표에는 그 밖에 cozzle이 에이전트마다 해 주는 것을 적었어요. 에이전트가 문서로 공개한 방법에 따라 달라요.

| 에이전트 | 명령 | 작업 중 / 입력 대기를 아는 방법 | 권한 요청 | 상태 줄 | 다시 켠 뒤 | cozzle 명령 안내 |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | 자체 상태와 훅 | 카드: 허용, 거부, 선택지 | 모델, 컨텍스트, 요금제 한도 | 같은 세션 | 있음 |
| **Codex** | `codex` | 자체 상태와 알림 | 터미널에서 | 모델, 컨텍스트, 한도 | 같은 세션 | 있음 |
| **Gemini CLI** | `gemini` | 훅 | 터미널에서 | 모델, 컨텍스트 | 같은 세션 | 설정에서 확장 설치 시 |
| **Qwen Code** | `qwen` | 자체 상태와 훅 | 카드: 허용, 거부 | 컨텍스트 | 같은 세션 | 실행할 때 짧은 안내와 스킬 |
| **GitHub Copilot CLI** | `copilot` | 훅 | 카드: 허용, 거부(기본 모드) | — | 같은 세션 | 실행할 때 cozzle 스킬 |
| **OpenCode** | `opencode` | 플러그인(1.x) | 카드: 허용, 거부 | 모델, 컨텍스트 | 같은 세션 | — |
| **Goose** | `goose` | 자체 상태와 벨 | 터미널에서 | — | 최근 세션 | 실행할 때 짧은 안내 |
| **Amp** | `amp` | 출력과 벨 | 터미널에서 | — | 최근 세션 | — |
| **Aider** | `aider` | 출력과 벨 | 터미널에서 | — | 최근 세션 | — |
| **Cursor CLI** | `cursor-agent` | 출력, 그리고 켜 두면 알림 | 터미널에서 | — | 최근 세션 | — |
| **Kiro CLI** | `kiro-cli` | 출력, 그리고 켜 두면 알림 | 터미널에서 | — | 최근 세션 | — |
| **Crush** | `crush` | 출력, 그리고 켜 두면 알림 | 터미널에서 | — | 최근 세션 | — |

사이드바의 서브에이전트는 Claude Code, Codex, Gemini CLI, Qwen Code, GitHub Copilot CLI, OpenCode에서 보여요. cozzle은 실행할 때 자기 파일로만 훅을 넘겨요. 사용자의 에이전트 설정이나 저장소는 고치지 않아요. 에이전트마다 어떻게 연결하는지는 [에이전트별 지원 수준](docs/wiki/AI-Agents-ko.md#에이전트별-지원-수준)에 있어요.

## 에이전트용 cozzle CLI

`cozzle`은 cozzle 터미널 안에서 탭, 브라우저, 파일, worktree, 알림 같은 앱 기능을 다루는 명령이에요. cozzle 터미널에서 `claude`나 `codex`를 시작하면 에이전트가 이 명령과 안내서를 자동으로 받아요. 예를 들어 `cozzle browser open http://localhost:3000`은 사용자가 보는 브라우저 탭에서 페이지를 열어요.

모든 명령은 위키의 [Cozzle 명령](docs/wiki/Cozzle-CLI-ko.md) 문서에 있어요.

## 단축키

| 동작 | macOS |
|---|---|
| 명령 팔레트 | `⇧⌘P` |
| 새 터미널 / 브라우저 / Git 그래프 탭 | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 새 터미널로 오른쪽 / 아래 나누기 | `⌘D` / `⇧⌘D` |
| 다음 / 이전 탭 | `⇧⌘]` / `⇧⌘[` |
| 탭 1–10 / 워크스페이스 1–10으로 이동 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 파일 / 변경 사항 / 검색 / 에이전트 | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 에이전트에게 묻기(편집기에서) | `⇧⌘I` |
| 설정 | `⌘,` |

모든 단축키와 Linux·Windows의 키는 위키의 [단축키](docs/wiki/Keyboard-Shortcuts-ko.md)에 있어요.

<a id="security"></a>
<a id="enterprise"></a>
## 보안과 릴리스 검증

**로컬 우선.** cozzle은 사용자 컴퓨터 안에서만 돌아가요. cozzle 계정도 cozzle 서버도 없어요. 코드·파일·터미널 출력·프롬프트를 어디에도 올리지 않아요. 에이전트가 자기 제공자에게 보내는 내용은 사용자와 그 도구 사이의 일이에요. cozzle은 그것을 중계하거나 기록하지 않아요.

**텔레메트리 없음.** 소스에 분석·사용 추적·충돌 보고 코드가 없어요. 밖으로 나가는 요청은 아래에 전부 적었어요. 직접 확인할 수 있어요.

<a id="network-access"></a>
**네트워크 접근 전체 목록.** 사용자가(또는 에이전트가) 브라우저 탭에서 여는 페이지 말고는 이 요청만 해요.

| 언제 | 요청 | 보내는 것 |
|---|---|---|
| Git 그래프 탭이 커밋 작성자를 보여 줄 때 | Gravatar(`gravatar.com/avatar/<md5>`) 프로필 이미지. `users.noreply.github.com` 주소는 GitHub(`avatars.githubusercontent.com`, `github.com`). 저장소 `origin`이 github.com이면 먼저 `GET https://api.github.com/repos/<소유자>/<저장소>/commits`로 작성자의 GitHub 프로필 이미지를 찾아요 | Gravatar: 작성자 이메일의 MD5 해시뿐이에요. GitHub noreply: 주소에 이미 공개된 사용자 번호나 로그인. GitHub API: 저장소 이름과 커밋 해시. 이메일과 로그인 토큰은 보내지 않아요. 받은 이미지는 `~/.cache/cozzle/avatars-v2`에 캐시해요. "이미지 없음" 답은 하루 동안 기억해요. 네트워크 오류는 기억하지 않아요. |
| 브라우저 주소 칸에 주소가 아닌 글을 입력할 때 | 설정 → 브라우저 → 검색 엔진에서 고른 곳으로 검색: Google(기본), Bing, DuckDuckGo, 네이버, 다음, 네이트, Yahoo! JAPAN, Baidu, Qwant, WEB.DE, UOL | 입력한 글만 |
| cozzle이 새 버전을 확인할 때. 켠 지 10초 뒤, 그 뒤 6시간마다, 메뉴에서 "업데이트 확인…"을 누를 때 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **지금 업데이트**를 누르면 `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com`에서 릴리스 zip과 `SHA256SUMS.txt`를 받아요. 소스로 빌드한 앱에서는 **설치하기**를 누르면 보이는 터미널 탭에서 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`를 실행해요. 이 명령은 `raw.githubusercontent.com`에서 스크립트를 받은 뒤 위의 릴리스 파일을 받아요. | 없어요. 로그인 정보 없이 `User-Agent: cozzle/<버전>` 헤더만 붙어요. 자동 확인은 설정 → 일반 → "업데이트 자동 확인"을 끄거나 `~/.config/cozzle/settings.json`에 `"updateCheck": false`를 적으면 멈춰요. 워크스페이스 설정 파일로는 켜거나 끌 수 없어요. 정해진 시각에만 확인하려면 설정 → 일반 → "자동 확인 시각"에서 시각을 고르세요(`"updateHour": 3`). |

**Claude 사용량은 네트워크 없이 얻어요.** cozzle은 Claude Code 로그인 토큰도 키체인도 읽지 않아요. 사용량 API도 부르지 않아요. 모델, 컨텍스트, 요금제 한도는 사용자 컴퓨터에서 Claude Code 상태 줄이 알려 주는 값이에요. Codex 사용량은 Codex 세션 기록에서 읽어요. ([동작 방식](docs/wiki/Security-and-Privacy-ko.md#claude-사용량을-얻는-방식))

**CLI는 이 컴퓨터 안에서만 돼요.** 다른 컴퓨터에서는 앱에 닿을 수 없어요. `cozzle` 명령은 cozzle이 연 터미널만 받는 무작위 토큰을 써요. 토큰이 없는 요청은 거절해요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#cozzle-cli-통로))

**휴대폰 원격 조작은 일부러 넣지 않았어요.** 휴대폰이나 다른 네트워크에서 에이전트를 조작하는 모바일 앱, 중계 서버, 기기 연결 기능이 없어요. 그런 기능을 넣으려면 코드와 인증 정보가 있는 터미널에 입력할 수 있는 클라우드 중계나 열린 포트가 필요하기 때문이에요. 모든 조작은 cozzle이 실행 중인 컴퓨터에서만 해요.

**업데이트는 서명돼 있어요.** 릴리스마다 체크섬 파일을 팀의 자체 키로 서명해요. 서명이나 체크섬이 맞지 않는 업데이트는 설치하지 않아요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#업데이트-서명))

**디스크에 남는 것.** 설정, 복원 상태, 그리고 로그인이 유지되도록 브라우저 쿠키와 사이트 데이터를 남겨요. Claude·Codex 토큰과 키는 저장하지 않아요. 설정 → 브라우저 → 고급 → 사이트 데이터 → **지우기…**로 브라우저 데이터를 지워요. ([파일 전체 목록](docs/wiki/Security-and-Privacy-ko.md#디스크에-남는-것))

**cozzle은 저장한 비밀번호를 에이전트에게 주지 않아요.** macOS에서는 비밀번호를 키체인에 둬요. 키체인 항목은 저장한 앱에 묶여요. Linux와 Windows의 비밀번호 저장소는 같은 사용자로 도는 프로그램이면 읽을 수 있어요. 그래서 cozzle은 마스터 비밀번호로 여는 자체 암호화 보관함에 로그인을 둬요.

에이전트는 정확히 그 사이트에서 채우기만 해요. 비밀번호를 돌려받지 않아요. 패스키 요청은 사용자만 시작할 수 있어요. 내가 허용한 확장이나 사용자 스크립트는 그것이 실행되는 페이지에 채운 내용을 읽을 수 있어요. 에이전트가 추가해 달라고 해서 허용한 것도 마찬가지예요. ([자세히](docs/wiki/Browser-ko.md#저장한-로그인))

**에이전트 권한은 사용자가 정해요.** 권한 확인 생략은 기본으로 꺼져 있어요. 설정에서 사용자만 켤 수 있어요. 프로젝트에 딸려 온 설정 파일은 끌 수만 있어요. 켤 수는 없어요. ([자세히](docs/wiki/AI-Agents-ko.md#권한-확인-없이-실행))

에이전트가 권한 확인 없이 도는 동안에는 요청마다 다르게 다뤄요. ([자세히](docs/wiki/AI-Agents-ko.md#그-모드에서는-cozzle-카드-건너뛰기))

| 요청 | cozzle이 하는 일 |
| --- | --- |
| 에이전트가 자기 셸로 이미 할 수 있는 파일·Git·PR 작업 | 다시 묻지 않아요. 하나하나 알림에 남겨요 |
| 그 상태에서도 Claude Code가 묻는 요청 | 대부분 바로 허용해요 |
| 질문, 계획 승인, 파일을 지우는 명령 | 내 답을 기다려요 |
| 작업 폴더 안만 지우는 것이 확실한 명령 | 바로 허용해요. 휴지통을 거치지 않아서 커밋하지 않은 파일은 되돌릴 수 없어요. 어디까지 허용할지는 설정에서 골라요 |
| 설정·저장된 로그인·브라우저 데이터 | 계속 물어요 |

**에이전트가 읽은 내용은 데이터로 다뤄요.** 웹 페이지, 파일, 터미널 출력, 다른 에이전트의 출력에는 에이전트를 조종하려고 쓴 글이 들어 있을 수 있어요. cozzle의 안내서는 에이전트에게 사용자의 지시만 따르라고 알려 줘요. 읽은 내용에서 나온 요청은 실행 전에 물으라고 해요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#에이전트가-읽는-내용))

**에이전트가 에이전트를 띄우는 데 한도가 있어요.** 요청 하나로 에이전트는 4개까지, 저장소 하나에 이렇게 만든 worktree는 8개까지예요. 에이전트가 다른 에이전트를 띄울 때마다 알림이 와요. 맡긴 일은 데이터로 넘겨요. 명령으로 실행하지 않아요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#일을-주어-띄운-에이전트))

**에이전트로 고치기와 에이전트에게 묻기는 눌렀을 때만 코드를 보내요.** 한 번만 답하는 실행은 파일을 읽기만 해요. 명령을 돌리거나 파일을 바꾸지 못해요. 기본 3분이 지나면 멈춰요. 제안된 변경은 **적용**을 눌러야 반영돼요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#에이전트로-고치기와-에이전트에게-묻기))

**프로젝트 파일은 코드를 실행하지 못해요.** 저장소에 딸려 온 설정 파일은 겉모습과 편의 설정만 바꿀 수 있어요. 언어 서버는 사용자가 신뢰한 폴더에서만 켜져요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#워크스페이스-설정-파일))

**보수적인 Git 동작.** Git 그래프는 hard reset, 강제 푸시, 브랜치·태그 삭제 전에 꼭 물어요. 강제 푸시는 아직 받아 오지 않은 원격 커밋을 덮어쓰지 않는 안전한 방식만 써요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#git-그래프))

**누구나 살펴볼 수 있는 오픈 소스, 업무에 쓰기 쉬운 라이선스.** cozzle은 [MIT 라이선스](LICENSE)로 공개한 Rust 코드베이스 하나예요. 누구나 직접 읽거나 빌드하거나 감사할 수 있어요. 회사는 사내용이나 상업용으로 사용·수정·재배포할 수 있어요. 비용·가입·사용자 수 제한은 없어요. 회사 코드를 공개할 의무도 생기지 않아요. 지킬 조건은 사본에 저작권·라이선스 고지를 남기는 것뿐이에요. 보증 없이 있는 그대로 제공돼요. GPL 전용 의존성은 없어요. ([자세히](docs/wiki/Security-and-Privacy-ko.md#라이선스))

## cozzle을 검사하는 방법

- **푸시와 풀 리퀘스트마다** macOS, Linux, Windows에서 빌드와 테스트를 돌려요. 경고를 오류로 다루는 Clippy도 돌려요.
- **의존성**은 crates.io에서만 받아요. cargo-deny로 RustSec 보안 권고 데이터베이스와 MIT에 맞는 라이선스 허용 목록에 비춰 검사해요. Dependabot이 매주 업데이트를 제안해요.
- **정적 분석**은 CodeQL로 해요. OpenSSF Scorecard가 저장소의 보안 관행을 매주 평가해요(위 배지).
- **속성 테스트와 퍼징**으로 바깥 데이터를 읽는 파서(Git 출력, 서버 응답, 원격 URL, 스니펫)에 무작위 입력을 넣어요. 잘못된 입력에 앱이 죽는 문제를 릴리스 전에 잡아내요. 퍼징은 `main`으로 가는 풀 리퀘스트마다, 그리고 매주 한 번 돌아가요.
- **릴리스**는 릴리스 워크플로가 만들어요. 서명된 체크섬, Sigstore 서명, SLSA 빌드 레벨 3 출처 증명, CycloneDX SBOM이 붙어요.

자세히: [신뢰성과 공급망](docs/wiki/Reliability-and-Supply-Chain-ko.md).

## 조직에서 쓰기

- **IT가 정하는 설정.** MDM으로 배포하는 macOS 구성 프로필, Windows 레지스트리, Linux 파일로 정해요([자세히](docs/wiki/For-Organizations-ko.md)). 그 줄에는 **조직에서 관리함**이 붙어요. 사용자는 바꿀 수 없어요.
  - 끄기: 권한 확인 생략, 확장, 사용자 스크립트, 저장된 로그인, 업데이트 확인, 에이전트로 고치기·에이전트에게 묻기, 원격 폴더, 디자인 모드, 에이전트 컨테이너, 에이전트가 다른 탭에 입력하기
  - 켠 채로 고정하기: **에이전트가 로그인 정보를 쓸 때 묻기**
  - 정하기: 연동할 에이전트, 한 번에 띄울 에이전트 수, 에이전트를 컨테이너에서만 돌리기, 업데이트를 자동으로 확인할 시각
- **확인할 수 있는 다운로드.** 모든 릴리스 파일에 GitHub 빌드 증명(`gh attestation verify <파일> -R teamBuzzle/cozzle`)과 서명된 체크섬이 붙어요. 운영체제 코드 서명이 없어도 보안팀이 승인할 근거가 돼요([자세히](docs/wiki/Security-and-Privacy-ko.md#업데이트-서명)).
- **로컬 감사 기록.** 에이전트가 한 일(명령, 연 페이지, 권한 답, 로그인 채우기, worktree 병합)을 이 컴퓨터의 파일에 한 줄씩 남겨요. 비밀번호와 입력한 글은 남기지 않아요. 정책으로 늘 켜 둘 수 있어요. 파일 위치도 정할 수 있어요.
- **회사 프록시 뒤에서도 동작.** 터미널은 프록시와 인증서 설정을 그대로 받아요. cozzle의 업데이트 확인은 시스템 프록시를 따라요.

설정 방법과 예시 파일은 [조직에서 쓰기](docs/wiki/For-Organizations-ko.md)에, 보안 설문용 정리는 [기업 보안 검토](docs/wiki/Enterprise-and-Security-Review-ko.md)에 있어요.

## 소스에서 빌드

최신 안정 Rust 툴체인(edition 2024)이 필요해요.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # target/release/cozzle과 target/release/cozzle-cli를 만듦
./target/release/cozzle <폴더> [<폴더> ...]   # 폴더를 워크스페이스로 엶. 인자가 없으면 지난 세션 복원
```

macOS에서는 `scripts/bundle-dev.sh release`가 개발용 `cozzle.app`을 만들어 열어요. 필요한 것과 자세한 내용은 위키의 [시작하기](docs/wiki/Getting-Started-ko.md#직접-빌드하기)에 있어요.

## 지원 플랫폼

- **macOS**가 주력 플랫폼이에요. 팀이 macOS에서 개발해요. 매일 쓰는 곳도 macOS예요.
- **Linux**(x86_64, aarch64)와 **Windows**(x86_64)도 1급 지원이에요. `main`에 올라오는 커밋, 풀 리퀘스트, 그리고 매주 CI에서 빌드·테스트해요. 터미널, 에이전트, Git, 파일, 브라우저, **지금 업데이트**(제자리 교체, 서명 확인), 잠자기 막기, 알림, 로그인 저장이 macOS와 똑같이 돼요.
- **macOS와 Windows에서만 되는 것:** 브라우저 확장. **macOS에서만 되는 것:** 메뉴 막대, 확장의 툴바 팝업 열기. Windows에서 다시 켜도 터미널이 살아 있으려면 Windows 10 버전 1803 이상이어야 해요.
- 에이전트 통합에는 zsh, bash, sh 중 하나가 필요해요. 화면은 한국어, 영어, 일본어, 중국어(간체), 스페인어, 포르투갈어(브라질), 독일어, 프랑스어로 볼 수 있어요. 설정 → 일반 → 언어에서 골라요.

전체 표: [지원 플랫폼](docs/wiki/Platform-Support-ko.md).

## 기여와 의견

cozzle은 버즐 팀이 만들어요. 누구의 풀 리퀘스트든 환영해요. 큰 변경은 먼저 이슈로 방향을 맞춘 뒤 [풀 리퀘스트 절차](CONTRIBUTING.md#pull-requests)를 따라 주세요. 버그, 기능 요청, 질문이 있으면 [이슈를 열어](https://github.com/teamBuzzle/cozzle/issues/new/choose) 주세요. 어느 나라 말로 써도 괜찮아요. 사용법은 [위키](https://github.com/teamBuzzle/cozzle/wiki)에 있어요.

cozzle은 터미널, 로그인된 브라우저, 인증 정보 바로 옆에서 돌아가요. 그래서 팀원이 외부 풀 리퀘스트의 모든 줄을 검토해요. 병합도 팀원만 해요. 이렇게 하면 모든 변경을 배포 전에 확인할 수 있어요. 개인정보 약속도 계속 확인할 수 있어요. MIT 라이선스라 누구나 코드를 검토하거나 포크해 바꿀 수 있어요. [자세히](CONTRIBUTING.md#why-cozzle-works-this-way)

버즐 팀은 2022년 2월부터 버즐을 쉬지 않고 만들어 운영해 왔어요. cozzle은 그 일에 매일 쓰는 도구예요. 팀이 cozzle에 기대어 일해요. 그래서 계속 유지돼요. 서명된 릴리스를 자주 내요. 의존성과 상위 변화는 매주 확인해요. 라이선스도 열려 있어요. 조직이 언제든 직접 빌드해 서명할 수 있어요. [자세히](SECURITY.md#who-maintains-cozzle-and-for-how-long)

보안 문제는 공개 이슈가 아니라 [비공개 보안 권고](https://github.com/teamBuzzle/cozzle/security/advisories/new)로 알려 주세요. [SECURITY.md](SECURITY.md)와 [CONTRIBUTING.md](CONTRIBUTING.md)도 참고하세요.

프로젝트 문서(영어): [거버넌스](GOVERNANCE.md), [행동 강령](CODE_OF_CONDUCT.md), [로드맵](ROADMAP.md), [아키텍처](docs/ARCHITECTURE.md), [보증 사례](docs/ASSURANCE_CASE.md).

## 라이선스

MIT. [LICENSE](LICENSE)를 보세요. cozzle에 든 오픈소스의 라이선스는 내려받은 파일 안의 `THIRD-PARTY-NOTICES.txt`에 있어요.

Claude Code, Codex 등 제품 이름은 각 소유자의 상표예요. cozzle은 이들과 제휴 관계가 아니에요.
