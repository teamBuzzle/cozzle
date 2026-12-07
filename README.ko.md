[English](README.md) | **한국어** | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle 아이콘"></p>

# cozzle

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://api.scorecard.dev/projects/github.com/teamBuzzle/cozzle/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://img.shields.io/github/downloads/teamBuzzle/cozzle/total?label=downloads" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

cozzle은 에이전트 개발 환경(ADE, Agentic Development Environment)입니다. 사용자와 코딩 에이전트(Claude Code, Codex)가 네이티브 창 하나에서 터미널·브라우저·Git 기록·파일을 함께 씁니다. 버즐 팀이 Rust와 [gpui](https://www.gpui.rs/)로 만들었습니다.

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="에이전트가 페이지에서 넘친 버튼을 표시하고 고친 뒤 다시 확인하는 장면, 여러 에이전트의 상태가 나란히 보이는 장면, 권한 요청을 카드에서 허용하는 장면"></p>

## 한눈에 보기

- **에이전트가 내가 보는 브라우저를 씁니다.** Claude Code와 Codex가 지금 보고 있는 브라우저 탭에서 페이지를 열고, 클릭하고, 폼을 채우고, 콘솔과 네트워크를 읽고, 페이지 위에 상자와 이름표를 그립니다.
- **같은 일을 여러 에이전트에게 시키고 비교합니다.** 에이전트마다 자기 git worktree에서 일합니다. **여러 에이전트로 시도…**로 같은 일을 시키고, **나란히 비교**로 결과를 열로 놓고 보고, **이것을 병합하고 나머지 닫기**로 가장 좋은 것만 남깁니다.
- **에이전트 여러 개를 함께 돌리기 좋게.** 화면을 여러 칸으로 나눕니다. 에이전트가 나를 기다리는 탭에는 노란 점이 붙고, 탭마다 읽지 않은 알림 수가 붙고, 알림 맨 위에 **확인할 것**이 모입니다.
- **터미널을 찾지 않고 권한 확인에 답합니다.** Claude Code의 권한 요청과 질문, Qwen Code·GitHub Copilot CLI·OpenCode의 권한 요청이 카드로 뜹니다. **허용**, **거부**나 선택지를 누르거나, **터미널로 이동**으로 그 탭에 가거나, 시스템 알림의 단추로 답합니다.
- **편집기에서 코드를 에이전트에게 넘깁니다.** 문제에서 **에이전트로 고치기**, 고른 줄에서 **에이전트에게 묻기**를 누를 때만 코드가 전달되고, 제안된 변경은 내가 승인해야 적용됩니다.
- **세션이 돌아옵니다.** cozzle을 다시 열면 워크스페이스·탭·나눈 칸·브라우저 주소가 돌아오고, 에이전트는 하던 곳부터 이어 갑니다. **백그라운드에서 계속**으로 끄면 터미널은 계속 돕니다.
- **상태 줄에 요금제 한도와 컨텍스트.** 돌고 있는 에이전트마다 5시간·주간 한도와 남은 컨텍스트를 보여 줍니다. Claude Code 상태 줄에서 로컬로 읽습니다.
- **네이티브, 로컬 우선, MIT.** Rust + gpui, Ghostty 터미널 엔진, 운영체제 웹뷰. 계정도, cozzle 서버도, 텔레메트리도 없습니다.

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="터미널·파일 목록·상태 표시줄"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Git 그래프 탭"></td>
  </tr>
</table>

## 설치

macOS(Apple 실리콘, Intel). 터미널에서 실행하세요(권장):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

최신 릴리스를 받아 `SHA256SUMS.txt`로 확인하고 `cozzle.app`을 `/Applications`(또는 `~/Applications`)에 넣습니다. 새 버전이 나오면 cozzle이 **지금 업데이트**를 보여 주고 같은 방식으로 스스로 업데이트합니다.

Homebrew로 설치:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

[릴리스](https://github.com/teamBuzzle/cozzle/releases)에서 `.dmg`를 받아도 됩니다. Apple Developer ID 서명이 없어 처음 열 때 macOS가 막고, macOS 15부터는 우클릭 → 열기로도 열리지 않습니다. 위 설치 명령은 내려받은 파일의 격리 표시를 지우므로 이 단계가 필요 없습니다. `.dmg`로 설치했다면 cozzle을 한 번 열어 본 뒤 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 누르거나, `xattr -dr com.apple.quarantine /Applications/cozzle.app`을 실행하세요.

Linux(x86_64·aarch64, Ubuntu 24.04처럼 glibc 2.39 이상, WebKitGTK 4.1 필요): 같은 명령이 `cozzle`·`cozzle-cli`를 `~/.local/bin`에, 메뉴 항목을 `~/.local/share/applications`에 넣습니다. 업데이트는 같은 명령을 다시 돌리거나, 업데이트 카드의 **지금 업데이트**로 두 파일을 제자리에서 바꾸면 됩니다.

Windows(x86_64): [Releases](https://github.com/teamBuzzle/cozzle/releases)에서 `cozzle-<버전>-windows-x86_64.zip`을 받아 풀고 `cozzle.exe`를 실행합니다. 코드 서명이 없어 처음 켤 때 SmartScreen이 경고할 수 있습니다(추가 정보 → 실행).

## 기능

모든 기능을 한 줄씩 적었습니다. 명령, 옵션, 설정 이름은 [위키](docs/wiki/Home-ko.md)에 있습니다.

**워크스페이스, 탭, 화면 나누기** ([자세히](docs/wiki/Workspaces-and-Tabs-ko.md))
- 프로젝트 폴더 여러 개를 워크스페이스로 열고, 워크스페이스마다 탭을 따로 둡니다.
- **원격 폴더 열기…**로 `user@host:/경로`를 시스템 `ssh`로 엽니다. 터미널과 에이전트가 그 호스트에서 돌고 다시 켜도 다시 연결됩니다. 파일·검색·소스 제어 패널과 편집기도 같은 연결로 서버의 파일과 Git을 다룹니다([자세히](docs/wiki/Workspaces-and-Tabs-ko.md#ssh-원격-폴더)).
- **원격 폴더 열기…**로 `user@host:/경로`를 시스템 `ssh`로 엽니다. 터미널과 에이전트가 그 호스트에서 돌고 다시 켜도 다시 연결됩니다. 파일·Git 패널은 아직 로컬 폴더만 지원합니다([자세히](docs/wiki/Workspaces-and-Tabs-ko.md#ssh-원격-폴더)).
- **컨테이너에서 새 에이전트**는 Claude Code·Codex를 워크스페이스 폴더만 보이는 `docker`·`podman` 컨테이너에서 돌립니다. 홈 폴더, SSH 키, 다른 저장소는 보이지 않고 모든 capability를 빼며, 로그인은 볼륨에 남습니다([자세히](docs/wiki/Agent-Containers-ko.md)).
- 탭은 네 가지입니다: 터미널, 브라우저, Git 그래프, 파일 편집기.
- 화면을 여러 칸으로 나누고 칸마다 탭 줄을 둡니다. 탭을 칸 가장자리로 끌면 그쪽으로 나뉘고, 경계를 끌면 크기가 바뀝니다.
- 탭 이름 바꾸기, 순서 바꾸기, 복제, 닫기. 탭 아이콘은 그 안의 프로그램이나 페이지를 보여 줍니다.
- 탭 우클릭 메뉴나 명령 팔레트의 **탭 ID 복사**로 에이전트가 쓰는 번호를 복사해 "탭 7을 다뤄 줘"라고 말할 수 있습니다. 탭 도움말에도 보입니다.
- 명령 팔레트에서 모든 동작을 이름으로 찾아 실행합니다.
- `⌘`를 몇 초 누르고 있으면 버튼과 탭에 단축키가 보입니다.
- 왼쪽 사이드바와 오른쪽 패널은 넓이를 바꾸거나 숨길 수 있습니다.
- 세션 복원: cozzle을 다시 열면 워크스페이스, 탭, 나눈 칸, 브라우저 주소, 열어 둔 파일이 돌아옵니다.
- 시스템의 "동작 줄이기"가 켜져 있으면 화면 움직임을 끕니다.

**에이전트 여럿을 나란히** ([자세히](docs/wiki/Workspaces-and-Tabs-ko.md#에이전트마다-worktree))
- 에이전트마다 git worktree 하나: 저장소 우클릭 메뉴에서 Claude Code, Codex, 터미널을 각자의 worktree와 브랜치에서 띄웁니다.
- worktree는 저장소 아래 워크스페이스로 열리고 브랜치와 커밋하지 않은 변경 수를 보여 줍니다.
- **병합하고 worktree 닫기**는 브랜치를 저장소로 가져오고 정리합니다. **worktree 닫기**는 브랜치를 남깁니다.
- **여러 에이전트로 시도…**는 같은 일을 에이전트 네 개까지, 각자의 worktree에서 시킵니다.
- **나란히 비교**는 시도마다 한 열씩 변경 내용과 페이지 미리보기를 보여 줍니다.
- **이 파일 가져오기**는 다른 시도에서 파일 하나만 가져옵니다.
- **이것을 병합하고 나머지 닫기**는 고른 시도만 남깁니다.
- 강제로 하는 일은 없습니다. 충돌이 나면 멈추고 Git 그래프를 열며, 커밋하지 않은 작업은 묻지 않고 버리지 않습니다.
- 에이전트도 cozzle CLI로 worktree를 만들고 병합할 수 있습니다.

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** ([자세히](docs/wiki/GitHub-ko.md))
- Git 패널이 로그인해 둔 `gh`로 브랜치의 풀 리퀘스트와 검사, 리뷰 결정, 해결하지 않은 댓글을 보여 줍니다. **PR 만들기**, 그 자리에서 한 번 더 묻는 **병합**, 실패한 검사 로그나 리뷰 댓글을 에이전트에 한 번에 보내기를 할 수 있습니다.
- **이슈**에 저장소의 열린 이슈가 보이고, **시작**을 누르면 worktree를 만들고 `#123` 탭을 열어 그 이슈로 에이전트를 시작합니다. 에이전트 한도를 넘는 이슈는 대기열에서 기다립니다.
- GitLab(gitlab.com과 자체 설치)은 로그인해 둔 `glab`으로, Gitea와 Forgejo는 `tea`로(리뷰 댓글과 로그 없이) 똑같이 됩니다. Bitbucket은 링크만 됩니다. 자체 설치 서버는 이름이나 `gitHosts` 설정으로 알아보고, 그 밖의 서버는 일반 git으로 씁니다.

**에이전트와 알림** ([자세히](docs/wiki/AI-Agents-ko.md))
- cozzle 터미널에서 평소처럼 `claude`나 `codex`를 실행하면, 브라우저·터미널·편집기 쓰는 법을 cozzle이 에이전트에게 알려 줍니다. 따로 설정할 것이 없습니다.
- 에이전트 탭 줄에 브랜치와 상태(깜빡이는 **작업 중**, **입력 대기**, **마침**)가 보입니다.
- 일을 마쳤을 때, 권한을 물을 때, 에이전트가 메시지를 보낼 때 앱 안과 시스템 알림으로 알려 줍니다. 알림을 누르면 그 탭으로 갑니다.
- 시스템 알림은 종류별(**입력이 필요할 때**, **차례를 마쳤을 때**, **실패했을 때**)로 끌 수 있고, **소리**도 끌 수 있습니다([자세히](docs/wiki/Settings-ko.md#일반)).
- 여러 탭이 같은 Claude Code 세션을 이어 받으면 가장 나중에 띄운 탭만 그 세션의 상태와 알림을 받습니다([자세히](docs/wiki/AI-Agents-ko.md#서브에이전트)).
- 탭마다 읽지 않은 알림 수가 붙고, 알림 맨 위 **확인할 것**에 답을 기다리는 요청이 모두 모입니다.
- 권한 카드: 권한 요청, 질문, 계획 승인에 **허용**, **세션 동안 허용**, **거부**나 선택지 줄로 답합니다(여러 개 고르는 질문은 체크한 뒤 **제출**). **터미널로 이동**은 물어 온 탭을 열고, **×**는 카드를 닫으며, 어디서든 답하면 카드가 사라집니다. macOS와 Linux에서는 시스템 알림에도 단추가 있습니다([자세히](docs/wiki/AI-Agents-ko.md#권한과-질문에-앱에서-답하기)).
- 서브에이전트는 자신을 띄운 탭 아래에 상태(**실행 중**, **입력 대기**, **완료**, **실패**, **취소됨**, **알 수 없음**)와 함께 나열됩니다. 누르면 읽기 전용 실시간 기록이 옆 칸에 열립니다([자세히](docs/wiki/AI-Agents-ko.md#서브에이전트)).
- 에이전트 팀의 팀원은 리드 옆에 터미널 탭으로 열립니다.
- 에이전트가 ID로 어느 탭이든 다룹니다: 터미널에 입력하고, Ctrl+C 같은 키를 보내고, 출력을 기다리고, 편집 탭의 저장하지 않은 글을 읽고, 저장·다시 읽기·탭 옮기기를 합니다. 자기가 만들지 않은 터미널 탭에 입력하기 전에는 카드로 묻습니다: **허용**, **이 탭에서 허용**, **거부** ([자세히](docs/wiki/Cozzle-CLI-ko.md#다른-탭에-입력하기)).
- 상태 줄에 돌고 있는 에이전트의 모델, 남은 컨텍스트, 요금제 한도(5시간, 주간, 모델별 주간, 추가 사용량)가 보입니다.
- 에이전트 패널은 Claude Code와 Codex가 이 워크스페이스에서 읽는 것을 보여 줍니다: 규칙, 스킬, 서브에이전트, 명령, MCP 서버, 훅.
- 세션 목록에 최근 세션이 보이고, **이 세션 이어서 열기**로 이어 갑니다.
- cozzle을 다시 켜면 돌고 있던 에이전트가 같은 탭에서 세션을 이어 갑니다.
- 잠자기 막기: 에이전트가 일하는 동안 컴퓨터가 잠들지 않습니다.
- 권한 확인 없이 실행: 원할 때만 켜는 스위치이고 기본은 꺼짐입니다.
- 다른 터미널 에이전트: Gemini CLI, Qwen Code, GitHub Copilot CLI, OpenCode는 cozzle이 실행할 때 넘기는 훅으로 작업 중·입력 대기·완료를 알리고, Gemini CLI, Qwen Code, OpenCode는 모델과 컨텍스트도 상태 줄에 보입니다. Goose, Amp, Aider, Cursor CLI, Kiro CLI, Crush는 탭 이름, 출력에 따른 작업 중, 에이전트가 직접 보낸 알림·벨에 따른 입력 대기를 받습니다. 문서화된 경우 모두 세션 복원을 받고, Qwen Code, GitHub Copilot CLI(기본 모드), OpenCode의 권한 요청은 **허용**·**거부** 카드로 뜨고 각자의 훅으로 답하며, Gemini CLI, Codex와 나머지는 터미널에서 답합니다(**터미널로 이동**)([자세히](docs/wiki/AI-Agents-ko.md#에이전트별-지원-수준)).

**터미널** ([자세히](docs/wiki/Terminal-ko.md))
- 터미널 탭은 Ghostty 터미널 엔진으로 돌고, 쓰던 Ghostty 글꼴과 색을 그대로 쓸 수 있습니다.
- cozzle이 다시 켜지거나 업데이트되어도 터미널은 계속 돕니다.
- 무언가 돌고 있을 때 끄면 **모두 끝내고 종료**와 **백그라운드에서 계속** 중에 고릅니다.
- 탭 이름은 그 안에서 도는 프로그램을 따릅니다(Claude Code, `npm run dev` 등).
- 지나간 출력까지 포함해 터미널 안에서 글을 찾습니다.
- 링크를 누르면 cozzle 브라우저나 기본 브라우저로 열거나 주소를 복사합니다.
- 이미지를 붙여넣으면 Claude Code나 Codex가 읽습니다. 파일은 경로로 붙고, 여러 줄 붙여넣기는 먼저 묻습니다.
- 우클릭 메뉴: 복사, 붙여넣기, 지우기, 화면 나누기, 같은 폴더에서 새 터미널.
- 글꼴, 크기, 색 테마, 커서, 벨, 스크롤 속도, 스크롤백 설정([자세히](docs/wiki/Settings-ko.md#터미널)).
- `⌘←`, `⌥⌫` 같은 macOS 줄 편집 키가 다른 앱에서처럼 동작합니다.
- 프로그램이 도는 탭을 닫을 때는 먼저 묻습니다.

**브라우저** ([자세히](docs/wiki/Browser-ko.md))
- 브라우저 탭은 운영체제 웹뷰를 씁니다. 한 번 로그인하면 모든 탭에서, 다시 켠 뒤에도 로그인이 유지됩니다.
- 주소 칸에서 웹 주소와 내 컴퓨터의 파일을 열고, 고른 검색 엔진으로 검색합니다.
- 화면 크기 프리셋: 맞춤, 모바일, 태블릿, PC, TV. 좁은 칸에서는 줄을 옆으로 스크롤합니다.
- 에이전트가 내가 보는 탭에서 클릭하고, 입력하고, 페이지·콘솔·네트워크를 읽습니다.
- 에이전트가 페이지 위에 상자, 강조, 화살표, 이름표를 그려 무엇을 말하는지 보여 줍니다.
- 페이지 도구(WebMCP): 사이트가 AI 에이전트용 도구를 내놓으면 에이전트가 화면을 누르는 대신 그 도구를 씁니다.
- 디자인 모드(macOS): 페이지에서 요소를 누르고 바꿀 내용을 적으면 에이전트가 그 요소의 선택자·스타일·스크린샷을 받습니다([자세히](docs/wiki/Browser-ko.md#디자인-모드)).
- 페이지 대화상자(alert, confirm, prompt)는 그 탭 안의 카드로 떠서 다른 탭을 계속 쓸 수 있습니다(macOS).
- 내려받은 파일은 다운로드 폴더에 저장됩니다.
- 저장한 로그인 정보(macOS): 비밀번호는 키체인에 있고, 에이전트는 비밀번호를 보지 못한 채 정확히 그 사이트에서만 채웁니다. 기본으로 쓰기 전에 cozzle이 먼저 묻습니다. 직접 로그인하면 비밀번호를 저장하거나 바꿀지 묻는 막대가 뜹니다([자세히](docs/wiki/Browser-ko.md#저장한-로그인)).
- 패스키는 사용자만 씁니다. 패스키 요청은 사용자만 시작할 수 있고 에이전트는 못 합니다(macOS에서는 Apple의 패스키 권한이 든 빌드가 필요한데, 지금 릴리스에는 없습니다).
- 확장(macOS 15.4 이상)과 사용자 스크립트는 사용자가 직접 설치한 것만 돕니다.
- 웹 인스펙터, 확대·축소, 새 탭 시작 페이지, macOS에서 인쇄.

**Git** ([자세히](docs/wiki/Git-Graph-ko.md))
- Git 그래프 탭: 커밋 줄기, 브랜치·태그 이름표, 작성자 사진, 검색, 바뀐 파일이 보이는 커밋 상세, 끌어서 넓이를 바꾸는 열(좁은 탭에서는 표와 툴바가 옆으로 스크롤).
- 그래프는 백그라운드에서 fetch해 늘 최신 상태를 보여 줍니다.
- 도구 줄: fetch, pull, push, 브랜치 게시, 브랜치 만들기, stash.
- 우클릭 메뉴의 그래프 동작: 체크아웃, 브랜치·태그 만들기, cherry-pick, revert, 병합, rebase, reset, squash, 커밋 삭제, 메시지 고치기, 커밋 비교, 코드 호스트(GitHub, GitLab, Bitbucket, Gitea, Forgejo)에서 열기.
- stash가 그래프에 보이고, 적용·꺼내기·내용 보기·브랜치 만들기·삭제를 할 수 있습니다.
- 충돌 막대: 진행 중인 작업과 충돌한 파일을 보여 주고, 파일이나 충돌마다 **현재 쪽 받기**, **들어오는 쪽 받기**, **둘 다 받기**로 풉니다.
- 답이 분명한 충돌은 알아서 풀고, 한 번 푼 방식은 다음에 다시 씁니다.
- 작업을 잃을 수 있는 동작(hard reset, 강제 푸시, 브랜치·태그 삭제)은 먼저 묻습니다.
- 소스 제어 패널: 저장소별 변경 보기, 스테이지, 스테이지 해제, 버리기, 커밋, **커밋하고 올리기**, **커밋하고 동기화**, 마지막 커밋 고치기, 브랜치 바꾸기, stash.
- 그 패널에서 변경 줄에 댓글을 달고 **보내기**로 그 파일을 마지막에 고친 에이전트에게 한 번에 보냅니다([자세히](docs/wiki/Side-Panels-ko.md#소스-제어)).

**파일과 편집기** ([자세히](docs/wiki/File-Editor-ko.md))
- Git 상태가 색으로 보이는 파일 트리. 우클릭 메뉴로 만들기, 이름 바꾸기, 옮기기, 복사, 삭제(휴지통으로)를 합니다.
- 트리 아래 **AI 편집 중**에 에이전트가 고치고 있거나 방금 고친 파일이 에이전트 이름과 함께 뜹니다.
- 편집 탭은 TypeScript, Python, Go, Rust, Java, Swift, C/C++, Dart, Vue, Dockerfile을 비롯한 35개 언어의 구문을 강조합니다.
- 선택해서 켜는 Vim 키: 노멀·입력·비주얼 모드, 이동·텍스트 객체와 함께 쓰는 연산자, 횟수, `.` 반복, 레지스터, `:w`/`:q` ([자세히](docs/wiki/File-Editor-ko.md#vim-키)).
- 트리 아래 **체크포인트**: 에이전트 차례마다 파일을 Git 기록과 따로 남겨, 그 뒤 바뀐 것을 보거나 그때로 파일을 되돌립니다.
- 편집: 여러 커서와 세로 선택, 구문 단위로 선택 넓히기, 파일로 이동, 기호로 이동, 뒤로·앞으로 이동, 마지막 커밋과 다른 줄 표시와 **변경 되돌리기**.
- 언어 서버: 코드 완성, 타입·설명 카드와 시그니처 카드, 정의로 가기, 참조·구현 찾기, 미리 보고 여러 파일에 걸쳐 이름 바꾸기, 서식 정리(저장할 때도), 워크스페이스 기호. 모두 오른쪽 클릭 메뉴와 명령 팔레트에 있습니다.
- 아주 큰 작업은 편집기 옆의 에이전트에게 맡깁니다: **에이전트에게 묻기**, **에이전트로 고치기**, 또는 터미널의 Claude Code·Codex.
- Python(debugpy)과 C·C++·Rust·Swift(lldb-dap) 디버거: 조건부 중단점, 한 줄씩 실행, 호출 스택, 변수, 조사식, 디버그 콘솔([자세히](docs/wiki/File-Editor-ko.md#디버거)).
- 큰 파일: 20MB까지 편집하고 50MB까지 읽기 전용으로 엽니다. 입력이 느려지지 않도록 큰 파일에서는 긴 줄 바꿈과 언어 서버를 끕니다([자세히](docs/wiki/File-Editor-ko.md)).
- 문제를 줄 안에 바로 보여 줍니다. 심각도에 따라 색이 다르고, 줄 끝에 내용이 붙습니다.
- 구석에 문제 수가 보이고, `F8`과 `⇧F8`로 다음·이전 문제로 갑니다.
- 문제 카드나 키보드에서 빠른 수정을 고릅니다.
- **에이전트로 고치기**는 문제를 Claude Code나 Codex에 넘깁니다.
- **에이전트에게 묻기**는 고른 줄에 대해 묻습니다. 제안된 변경은 차이로 보여 주고 **적용**이나 **버리기**를 고릅니다.
- 따로 띄운 한 번짜리 답은 기본 3분이 지나면 멈춥니다. 이 시간은 설정으로 바꿉니다([자세히](docs/wiki/File-Editor-ko.md#에이전트로-고치기와-에이전트에게-묻기)).
- 커서 줄의 커밋 정보: 누가, 언제, 어느 커밋에서 바꿨는지 보이고, 마우스를 올리면 자세히 나옵니다.
- 파일 오류를 쉬운 말과 할 일로 알려 줍니다: 파일이 디스크에서 바뀌면 **디스크에서 다시 읽기**나 **내 변경 유지**, 저장에 실패하면 **다시 시도**.
- 언어 서버 안내를 한 번에 처리합니다: 폴더 **신뢰**, 없는 서버 **설치**, 멈춘 서버 **다시 시도**.
- 저장하지 않은 탭은 표시가 붙고, 닫을 때 먼저 묻습니다.

**검색** ([자세히](docs/wiki/Side-Panels-ko.md#검색))
- 입력하는 대로 워크스페이스 전체를 검색합니다. 대소문자 구분, 단어 단위, 정규식을 고를 수 있습니다.
- 포함하거나 제외할 파일로 범위를 좁힙니다.
- 하나만, 파일 하나만, 또는 전부 바꿉니다.

**설정과 업데이트** ([자세히](docs/wiki/Settings-ko.md))
- 설정 맨 위에서 **전체에 저장**과 **프로젝트에 저장**(팀과 나눌 수 있는 파일) 가운데 저장할 곳을 고릅니다.
- 설정을 이름으로 찾습니다.
- 화면 언어는 8개이고 기본은 시스템 언어를 따릅니다.
- **권한**에서 macOS가 cozzle에 허락한 것을 봅니다. **카메라**와 **마이크**는 그것이 필요한 웹사이트를 위해 macOS에 먼저 허락을 구합니다([자세히](docs/wiki/Settings-ko.md)).
- **지금 업데이트**는 새 버전을 받아 서명과 체크섬을 확인하고, 터미널을 살려 둔 채 하던 자리에서 다시 켭니다([자세히](docs/wiki/Security-and-Privacy-ko.md#업데이트-서명)).
- 모든 단축키 목록이 있고, macOS에서는 메뉴 막대도 다 갖췄습니다.
- cozzle이 비정상 종료되거나 창이 멈추면 보고서를 이 컴퓨터에만 남기고(보내지 않습니다) 다음 실행 때 알려 줍니다. 누르면 파일을 보여 주니 이슈에 첨부하면 됩니다 ([자세히](docs/wiki/Feedback-and-Issues-ko.md#충돌과-멈춤-보고서)).

**개인정보**: 모든 것이 내 컴퓨터에서 돌고 텔레메트리가 없습니다. cozzle이 보내는 네트워크 요청은 [기업이 cozzle을 믿고 쓸 수 있는 이유](#enterprise)에 전부 적었습니다.

## 에이전트용 cozzle CLI

`cozzle`은 cozzle 터미널 안에서 앱을 다루는 명령입니다. 탭, 브라우저, 파일, worktree, 알림을 다룹니다. cozzle 터미널에서 `claude`나 `codex`를 실행하면 에이전트가 이 명령과 안내서를 자동으로 받으므로 따로 설정할 것이 없습니다. 예를 들어 `cozzle browser open http://localhost:3000`은 내가 보는 브라우저 탭에서 페이지를 엽니다.

모든 명령은 위키의 [Cozzle 명령](docs/wiki/Cozzle-CLI-ko.md) 문서에 있습니다.

## 단축키

| 동작 | macOS |
|---|---|
| 명령 팔레트 | `⇧⌘P` |
| 새 터미널 / 브라우저 / Git 그래프 탭 | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 새 터미널로 오른쪽 / 아래 나누기 | `⌘D` / `⇧⌘D` |
| 다음 / 이전 탭 | `⇧⌘]` / `⇧⌘[` |
| 탭 1–10 / 워크스페이스 1–10으로 이동 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 파일 / 소스 제어 / 검색 / 에이전트 | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 에이전트에게 묻기(편집기에서) | `⇧⌘I` |
| 설정 | `⌘,` |

모든 단축키와 Linux·Windows의 키는 위키의 [키보드 단축키](docs/wiki/Keyboard-Shortcuts-ko.md)에 있습니다.

<a id="enterprise"></a>
## 기업이 cozzle을 믿고 쓸 수 있는 이유

**로컬 우선.** cozzle은 사용자 컴퓨터 안에서만 돕니다. cozzle 계정도 cozzle 서버도 없고, 코드·파일·터미널 출력·프롬프트를 어디에도 올리지 않습니다. 에이전트가 자기 제공자에게 보내는 내용은 사용자와 그 도구 사이의 일이고, cozzle은 그것을 중계하거나 기록하지 않습니다.

**텔레메트리 없음.** cozzle 소스에는 분석·사용 추적·충돌 보고 코드가 없습니다. 밖으로 나가는 요청은 아래에 전부 적었으니 직접 확인할 수 있습니다.

<a id="network-access"></a>
**네트워크 접근 전체 목록.** 사용자(또는 에이전트)가 브라우저 탭에서 여는 페이지 말고는 이 요청만 합니다.

| 언제 | 요청 | 보내는 것 |
|---|---|---|
| Git 그래프 탭이 커밋 작성자를 보여 줄 때 | Gravatar(`gravatar.com/avatar/<md5>`) 프로필 이미지. `users.noreply.github.com` 주소는 GitHub(`avatars.githubusercontent.com`, `github.com`). 저장소 `origin`이 github.com이면 먼저 `GET https://api.github.com/repos/<소유자>/<저장소>/commits`로 작성자의 GitHub 프로필 이미지를 찾습니다 | Gravatar: 작성자 이메일의 MD5 해시뿐입니다. GitHub noreply: 주소에 이미 공개된 사용자 번호나 로그인. GitHub API: 저장소 이름과 커밋 해시. 이메일과 로그인 토큰은 보내지 않습니다. 받은 이미지는 `~/.cache/cozzle/avatars-v2`에 캐시합니다. "이미지 없음" 답은 하루 동안 기억하고, 네트워크 오류는 기억하지 않습니다. |
| 브라우저 주소 칸에 주소가 아닌 글을 입력할 때 | 설정 → 브라우저 → 검색 엔진에서 고른 곳으로 검색: Google(기본), Bing, DuckDuckGo, 네이버, 다음, 네이트, Yahoo! JAPAN, Baidu, Qwant, WEB.DE, UOL | 입력한 글만 |
| cozzle이 새 버전을 확인할 때. 켜고 10초 뒤, 그 뒤 6시간마다, 메뉴에서 "업데이트 확인…"을 누를 때 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **지금 업데이트**를 누르면 `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com`에서 릴리스 zip과 `SHA256SUMS.txt`를 받습니다. 소스로 빌드한 앱에서는 **설치하기**를 누르면 보이는 터미널 탭에서 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`를 실행합니다. 이 명령은 `raw.githubusercontent.com`에서 스크립트를 받고 위의 릴리스 파일을 받습니다. | 없습니다. 로그인 정보 없이 `User-Agent: cozzle/<버전>` 헤더만 붙습니다. 자동 확인은 설정 → 일반 → "업데이트 자동 확인"을 끄거나 `~/.config/cozzle/settings.json`에 `"updateCheck": false`를 적으면 멈춥니다. 워크스페이스 설정 파일로는 켜고 끌 수 없습니다. |

**Claude 사용량은 네트워크 없이 얻습니다.** cozzle은 Claude Code 로그인 토큰도 키체인도 읽지 않고, 사용량 API도 부르지 않습니다. 모델, 컨텍스트, 요금제 한도는 내 컴퓨터에서 Claude Code의 상태 줄이 알려 주는 값이고, Codex 사용량은 Codex 세션 기록에서 읽습니다. ([동작 방식](docs/wiki/Security-and-Privacy-ko.md#claude-사용량을-얻는-방식))

**CLI는 로컬 전용이고 범위가 좁습니다.** `cozzle` 명령은 이 컴퓨터 안에서만 앱에 닿고, cozzle이 연 터미널만 받는 무작위 토큰을 씁니다. 다른 컴퓨터에서는 닿을 수 없고, 토큰이 없는 요청은 거절합니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#cozzle-cli-통로))

**휴대폰 원격 조작은 일부러 넣지 않습니다.** cozzle에는 휴대폰이나 다른 네트워크에서 에이전트를 조작하는 모바일 앱, 중계 서버, 기기 연결 기능이 없습니다. 이런 기능은 코드와 인증 정보가 있는 터미널에 입력할 수 있는 클라우드 중계나 열린 포트를 뜻하므로, 기업 환경을 위해 빼 두었습니다. 모든 조작은 cozzle이 실행 중인 컴퓨터에서만 합니다.

**업데이트는 서명돼 있습니다.** 릴리스마다 체크섬 파일을 팀의 자체 키로 서명하고, 서명이나 체크섬이 맞지 않는 업데이트는 설치하지 않습니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#업데이트-서명))

**cozzle이 디스크에 남기는 것.** 설정, 복원 상태, 그리고 로그인이 유지되도록 브라우저 쿠키와 사이트 데이터를 남깁니다. Claude·Codex 토큰과 키는 저장하지 않습니다. 설정 → 브라우저 → 고급 → 사이트 데이터 → **지우기…**로 브라우저 데이터를 지웁니다. ([파일 전체 목록](docs/wiki/Security-and-Privacy-ko.md#디스크에-남는-것))

**에이전트는 저장한 비밀번호를 보지 못하고, 로그인 정보 저장은 macOS에서만 됩니다.** 비밀번호는 macOS 키체인에 두는데, 키체인 항목은 저장한 앱에 묶입니다. Linux와 Windows의 비밀번호 저장소는 같은 사용자로 도는 앱이면 읽을 수 있어서 cozzle은 거기에 저장하지 않습니다. 에이전트는 정확히 그 사이트에서 채우기만 하고 읽지 못하며, 패스키 요청은 사용자만 시작할 수 있습니다. ([자세히](docs/wiki/Browser-ko.md#저장한-로그인))

**에이전트 권한은 사용자가 정합니다.** 권한 확인 생략은 기본으로 꺼져 있고, 사용자만 설정에서 켤 수 있습니다. 프로젝트에 딸려 온 설정 파일은 끌 수만 있고 켤 수는 없습니다. ([자세히](docs/wiki/AI-Agents-ko.md#권한-확인-없이-실행))

**에이전트가 읽은 내용은 데이터로 다룹니다.** 웹 페이지, 파일, 터미널 출력, 다른 에이전트의 출력에는 에이전트를 조종하려고 쓴 글이 들어 있을 수 있습니다. cozzle의 안내서는 에이전트에게 사용자의 지시만 따르고, 읽은 내용에서 나온 요청은 실행 전에 물으라고 알려 줍니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#에이전트가-읽는-내용))

**에이전트가 에이전트를 띄우는 데 한도가 있습니다.** 요청 하나로 에이전트는 4개까지, 저장소 하나에 이렇게 만든 worktree는 8개까지이고, 에이전트가 다른 에이전트를 띄울 때마다 알림이 옵니다. 맡긴 일은 데이터로 전달되며 명령으로 실행되지 않습니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#일을-주어-띄운-에이전트))

**에이전트로 고치기와 에이전트에게 묻기는 눌렀을 때만 코드를 보냅니다.** 한 번만 답하는 실행은 파일을 읽을 수 있지만 명령을 돌리거나 파일을 바꾸지 못하고, 제안된 변경은 **적용**을 눌러야 반영됩니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#에이전트로-고치기와-에이전트에게-묻기))

**프로젝트 파일은 코드를 실행하지 못합니다.** 저장소에 딸려 온 설정 파일은 겉모습과 편의 설정만 바꿀 수 있고, 언어 서버는 사용자가 신뢰한 폴더에서만 켜집니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#워크스페이스-설정-파일))

**보수적인 Git 동작.** Git 그래프는 hard reset, 강제 푸시, 브랜치·태그 삭제 전에 꼭 묻습니다. 강제 푸시는 아직 받아 오지 않은 원격 커밋을 덮어쓰지 않는 안전한 방식만 씁니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#git-그래프))

**감사할 수 있는 오픈 소스.** cozzle은 MIT 라이선스입니다. 앱 전체가 Rust 코드베이스 하나라 직접 읽고 빌드하고 감사할 수 있습니다.

**업무용으로 쓰기 쉬운 라이선스.** cozzle은 [MIT 라이선스](LICENSE)로 공개합니다. 회사가 사내용이나 상업용으로 쓰고, 고치고, 다시 배포하는 데 비용·가입·사용자 수 제한이 없고, 회사 코드를 공개할 의무도 생기지 않습니다. 지킬 조건은 cozzle 사본에 저작권·라이선스 고지를 남기는 것뿐이며, 보증 없이 있는 그대로 제공됩니다. GPL 전용 의존성은 없습니다. ([자세히](docs/wiki/Security-and-Privacy-ko.md#라이선스))

## cozzle을 검사하는 방법

- **푸시와 풀 리퀘스트마다** macOS, Linux, Windows에서 빌드와 테스트를 돌리고, 경고를 오류로 다루는 Clippy를 돌립니다.
- **의존성**은 cargo-deny로 RustSec 보안 권고 데이터베이스와 MIT에 맞는 라이선스 허용 목록에 비춰 검사하고, crates.io에서만 받습니다. Dependabot이 매주 업데이트를 제안합니다.
- **정적 분석**은 CodeQL로 하고, OpenSSF Scorecard가 저장소의 보안 관행을 매주 점수로 매깁니다(위 배지).
- **속성 테스트와 퍼징**으로 바깥 데이터를 읽는 파서(Git 출력, 서버 응답, 원격 URL, 스니펫)에 무작위 입력을 넣어, 잘못된 입력이 앱을 멈추지 못하게 합니다. 퍼징은 풀 리퀘스트마다, 그리고 매주 돕니다.
- **릴리스**는 릴리스 워크플로가 빌드하고, 서명된 체크섬, Sigstore 서명, SLSA 빌드 레벨 3 출처 증명, CycloneDX SBOM이 붙습니다.

자세히: [신뢰성과 공급망](docs/wiki/Reliability-and-Supply-Chain-ko.md).

## 조직에서 쓰기

- **IT가 정하는 설정.** MDM으로 배포하는 macOS 구성 프로필, Windows 레지스트리, Linux 파일로 권한 확인 생략, 확장, 사용자 스크립트, 저장된 로그인, 업데이트 확인, 에이전트로 고치기·에이전트에게 묻기, 원격 폴더, 디자인 모드를 끌 수 있고, **에이전트가 로그인 정보를 쓸 때 묻기**를 켠 채로 고정하며, 연동할 에이전트와 한 번에 띄울 수를 정할 수 있습니다. 그 줄에는 **조직에서 관리함**이 붙고 사용자는 바꿀 수 없습니다.
- **확인할 수 있는 다운로드.** 모든 릴리스 파일에 GitHub 빌드 증명(`gh attestation verify <파일> -R teamBuzzle/cozzle`)과 서명된 체크섬이 붙어, 운영체제 코드 서명 전이라도 보안팀이 승인할 근거가 됩니다([자세히](docs/wiki/Security-and-Privacy-ko.md#업데이트-서명)).
- **로컬 감사 기록.** 에이전트가 한 일(명령, 연 페이지, 권한 답, 로그인 채우기, worktree 병합)을 이 컴퓨터의 파일에 한 줄씩 남깁니다. 비밀번호와 입력한 글은 남기지 않습니다.
- **회사 프록시 뒤에서도 동작.** 터미널은 프록시와 인증서 설정을 그대로 받고, cozzle의 업데이트 확인은 시스템 프록시를 따릅니다.

설정 방법과 예시 파일: [조직에서 쓰기](docs/wiki/For-Organizations-ko.md).

보안 설문: [기업 보안 검토](docs/wiki/Enterprise-and-Security-Review-ko.md).

## 소스에서 빌드

최신 안정 Rust 툴체인(edition 2024)이 필요합니다.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # target/release/cozzle과 target/release/cozzle-cli를 만듦
./target/release/cozzle <폴더> [<폴더> ...]   # 폴더를 워크스페이스로 엶. 인자가 없으면 지난 세션 복원
```

macOS에서는 `scripts/bundle-dev.sh release`가 개발용 `cozzle.app`을 만들어 엽니다. 필요한 것과 자세한 내용은 위키의 [시작하기](docs/wiki/Getting-Started-ko.md#직접-빌드하기)에 있습니다.

## 지원 플랫폼

- **macOS**: 주력 플랫폼입니다. cozzle은 macOS에서 개발하고 매일 씁니다.
- **Linux**(x86_64, aarch64)·**Windows**(x86_64)도 macOS와 같은 1급 지원입니다. `main`에 올라오는 커밋, 풀 리퀘스트, 매주 CI에서 빌드·테스트합니다. 터미널, 에이전트, Git, 파일, 브라우저, **지금 업데이트**(제자리 교체, 서명 확인), 잠자기 막기, 알림, 로그인 정보 저장이 macOS와 똑같이 됩니다. 로그인 정보는 마스터 비밀번호로 여는 암호화한 보관함에 둡니다. 이 운영체제들의 비밀번호 저장소는 내가 실행한 어떤 프로그램이든 읽을 수 있기 때문입니다. macOS에서만 되는 것: 디자인 모드, 브라우저 확장, 페이지 대화상자 카드, `browser screenshot`, 비밀번호 저장 막대, 에이전트가 로그인 정보를 쓰기 전 묻는 카드, 메뉴 막대. Windows에서는 알림에 단추가 없고, 앱을 끄면 터미널도 끝납니다(터미널 호스트 없음). 전체 표: [지원 플랫폼](docs/wiki/Platform-Support-ko.md). 에이전트 통합에는 zsh, bash, sh 중 하나가 필요합니다.
- 화면은 한국어, 영어, 일본어, 중국어(간체), 스페인어, 포르투갈어(브라질), 독일어, 프랑스어로 볼 수 있습니다. 설정 → 일반 → 언어에서 고르고, 기본은 시스템 언어를 따릅니다.

## 기여 / 의견

cozzle은 버즐 팀이 만들며, 누구의 PR이든 환영합니다. 큰 변경은 먼저 이슈로 방향을 맞춘 뒤 [PR 절차](CONTRIBUTING.md#pull-requests)를 따라 주세요. 버그 리포트·기능 요청·문의 중 하나로 [이슈를 열어도](https://github.com/teamBuzzle/cozzle/issues/new/choose) 됩니다. 문의는 어느 나라 말로 써도 괜찮습니다. 사용법은 [위키](https://github.com/teamBuzzle/cozzle/wiki)에 있습니다.

이렇게 하는 이유: cozzle은 터미널, 로그인된 브라우저, 인증 정보 바로 옆에서 돌기 때문에 팀원이 외부 PR의 모든 줄을 검토하고, 합칠 수 있는 것도 팀원뿐입니다. 그래서 공급망 공격 경로가 막힌 채로 유지되고, 개인정보 약속을 계속 확인할 수 있습니다. MIT 라이선스라 누구나 코드를 검토하고 포크해 바꿀 수 있습니다. [자세히](CONTRIBUTING.md#why-cozzle-works-this-way)

누가 유지보수하나요: 2022년 2월부터 버즐을 쉬지 않고 만들고 운영해 온 버즐 팀입니다. cozzle은 팀이 버즐을 만들 때 매일 쓰는 도구라서, 팀이 쓰는 한 계속 유지됩니다. 서명된 릴리스를 자주 내고, 의존성과 상위 변화를 매주 확인하며, MIT 라이선스라 조직이 언제든 직접 빌드하고 서명할 수 있습니다. [자세히](SECURITY.md#who-maintains-cozzle-and-for-how-long).

보안 문제는 공개 이슈가 아니라 [비공개 보안 권고](https://github.com/teamBuzzle/cozzle/security/advisories/new)로 알려 주세요. [SECURITY.md](SECURITY.md)와 [CONTRIBUTING.md](CONTRIBUTING.md)를 참고하세요.

프로젝트 문서: [거버넌스](GOVERNANCE.md), [행동 강령](CODE_OF_CONDUCT.md), [로드맵](ROADMAP.md), [아키텍처](docs/ARCHITECTURE.md), [보증 사례](docs/ASSURANCE_CASE.md) (영어).

## 라이선스

MIT. [LICENSE](LICENSE)를 보세요.
