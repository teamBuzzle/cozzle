[English](README.md) | **한국어** | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | [Português (Brasil)](README.pt-BR.md)

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="cozzle 아이콘"></p>

# cozzle

cozzle은 에이전트 개발 환경(ADE, Agentic Development Environment)입니다. 사용자와 코딩 에이전트(Claude Code, Codex)가 네이티브 창 하나에서 터미널·브라우저·Git 기록·파일을 함께 씁니다. 버즐 팀이 Rust와 [gpui](https://www.gpui.rs/)로 만들었습니다.

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="에이전트가 페이지에서 넘친 버튼을 표시하고, 고치고, 다시 확인하는 장면"></p>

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

Linux(x86_64·aarch64, Ubuntu 24.04처럼 glibc 2.39 이상, WebKitGTK 4.1 필요): 같은 명령이 `cozzle`·`cozzle-cli`를 `~/.local/bin`에, 메뉴 항목을 `~/.local/share/applications`에 넣습니다. 업데이트는 같은 명령을 다시 돌리면 되고, Linux의 업데이트 카드는 새 `.tar.gz`를 받는 **내려받기** 단추를 보여 줍니다.

Windows(x86_64): [Releases](https://github.com/teamBuzzle/cozzle/releases)에서 `cozzle-<버전>-windows-x86_64.zip`을 받아 풀고 `cozzle.exe`를 실행합니다. 코드 서명이 없어 처음 켤 때 SmartScreen이 경고할 수 있습니다(추가 정보 → 실행).

## 기능

**워크스페이스와 탭**
- 프로젝트 폴더 여러 개를 워크스페이스로 엽니다. 워크스페이스마다 터미널·브라우저·Git 그래프·파일 편집 탭을 따로 둡니다.
- 왼쪽 사이드바에는 워크스페이스와 탭 목록이, 오른쪽 패널에는 파일·소스 제어·검색·에이전트(Claude Code·Codex 구성과 세션)·알림·설정이 있습니다.
- 탭 아이콘은 브라우저 탭이면 사이트 파비콘, 터미널 탭이면 지금 돌고 있는 프로그램을 보여 줍니다.
- 명령 팔레트(`⇧⌘P`)에서 모든 동작을 이름으로 찾아 실행합니다.

**터미널**
- 터미널 탭은 Ghostty 터미널 엔진(`gpui-cn`)으로 돕니다.
- 글자 크기를 바꿀 수 있고, macOS 줄 편집 키(`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`)를 셸이 알아듣는 키로 바꿔 보냅니다.

**내장 브라우저**
- 브라우저 탭은 운영체제 웹뷰(macOS는 WKWebView)를 씁니다.
- 화면 크기 프리셋: 맞춤, 모바일 390×844, 태블릿 820×1180, PC 1440×900, TV 1920×1080.
- 웹 검사기, 그리고 에이전트가 읽을 수 있는 콘솔·네트워크·저장소·쿠키·성능 정보.
- 에이전트가 페이지 위에 상자·강조·화살표·이름표를 그려 무엇을 말하는지 보여 줍니다. 그림은 클릭을 막지 않고 스크롤을 따라갑니다.

**Git**
- Git 그래프 탭: 커밋 줄기, 브랜치·태그 열, 검색, 커밋 상세, 브랜치·태그·커밋으로 전환, 브랜치 만들기. 되돌리기 어려운 동작(hard reset, 강제 푸시, 브랜치·태그 삭제)은 실행 전에 묻습니다.
- 소스 제어 패널: 변경 사항 확인, 전체 커밋(`⌘↩`), 푸시.
- 그래프의 작성자 프로필 이미지(무엇을 보내는지는 [네트워크 접근](#network-access) 참고).

**파일과 검색**
- 파일 아이콘이 붙은 파일 트리. 숨김 파일은 흐리게 보입니다.
- 편집 탭은 Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown, Bash 구문을 강조합니다. `⌘S`로 저장하고, 저장하지 않은 탭을 닫으면 한 번 더 닫아야 변경을 버립니다. 2MB가 넘는 파일과 바이너리 파일은 열지 않습니다.
- 검색 패널은 워크스페이스 전체에서 `git grep`을 돌립니다(추적·미추적 파일 모두).

**Claude Code·Codex 통합**
- cozzle 터미널(zsh, bash, sh)에서 `claude`나 `codex`를 실행하면 cozzle CLI 안내를 에이전트에게 넘깁니다(Claude Code는 짧은 안내와 `--plugin-dir`로 주는 `cozzle` 스킬 플러그인, Codex는 짧은 `developer_instructions`와 설정에서 깔 수 있는 스킬). 그래서 에이전트가 브라우저·터미널·편집기를 직접 다룰 수 있다는 걸 압니다. `claude mcp`, `codex login` 같은 하위 명령은 건드리지 않습니다.
- 상태 줄에 돌고 있는 에이전트의 모델, 남은 컨텍스트, 남은 요금제 한도(5시간·주간)를 보여 줍니다.
- 에이전트 패널의 구성 탭에서 이 워크스페이스의 Claude Code·Codex 구성(CLAUDE.md·AGENTS.md·스킬·규칙·명령·에이전트·MCP·플러그인)을, 세션 탭에서 최근 세션을 보고 이어서 엽니다.
- 세션 복원: cozzle을 껐다 켜면 워크스페이스·탭·브라우저 주소가 돌아오고, 돌던 에이전트 세션은 `--resume`으로 이어집니다.
- 잠자기 방지: 에이전트가 도는 동안 컴퓨터가 잠들지 않게 합니다(macOS `caffeinate`, Linux `systemd-inhibit`). 끌 수 있습니다.
- 권한 확인 생략: Claude Code는 `--permission-mode bypassPermissions`, Codex는 `--dangerously-bypass-approvals-and-sandbox`로 띄우는 토글입니다. **기본값은 꺼짐**이고 설정에서 켤 수 있습니다. 터미널에서 직접 입력한 실행에만 붙습니다([기업이 cozzle을 믿고 쓸 수 있는 이유](#enterprise) 참고).

## 에이전트용 cozzle CLI

cozzle 터미널 안에서는 `cozzle` 명령으로 앱을 다룹니다. 에이전트는 전체 안내([`src/agent_guide.md`](src/agent_guide.md))를 자동으로 받고, `cozzle guide`로 직접 볼 수도 있습니다.

```sh
cozzle browser open http://localhost:3000   # 함께 보는 브라우저 탭에서 열고 로드까지 기다림
cozzle browser snapshot                     # 클릭할 수 있는 요소와 ref(e1, e2, ...)
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "버튼이 넘침"
cozzle browser console                      # 콘솔 출력과 JS 오류
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # 편집 탭에 파일을 열어 보여 줌
cozzle notify "완료" "테스트 통과"
```

출력은 토큰을 아끼는 JSON 표기인 [TOON](https://github.com/toon-format/toon)입니다. 오류는 stderr와 종료 코드 1로 알립니다. 예를 들어 `cozzle tab list`는 이렇게 찍힙니다.

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## 단축키

| 동작 | macOS |
|---|---|
| 명령 팔레트 | `⇧⌘P` |
| 새 터미널 / 브라우저 / Git 그래프 탭 | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| 탭 닫기 / 복제 / 이름 바꾸기 | `⌘W` / `⇧⌘D` / `F2` |
| 다음 / 이전 탭 | `⇧⌘]` / `⇧⌘[` (`⌃⇥` / `⌃⇧⇥`도 가능) |
| 1–10번째 탭 / 워크스페이스 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| 새 워크스페이스 / 닫기 | `⌘N` / `⇧⌘W` |
| 왼쪽 사이드바 / 오른쪽 패널 접기·펴기 | `⌘B` / `⌥⌘B` |
| 파일 / 소스 제어 / 검색 / 에이전트 | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| 알림 / 모두 지우기 | `⇧⌘N` / `⌥⌘K` |
| 설정 | `⌘,` |
| 커밋 / 푸시 | `⌘↩` / `⌥⌘P` |
| 브라우저: 주소 칸 / 새로 고침 / 뒤로 / 앞으로 | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| 브라우저: 화면 크기 바꾸기 | `⇧⌘M` |
| 파일 저장 | `⌘S` |

Linux와 Windows에서는 `⌘`가 `Ctrl`이 되고, 글자 키에는 수정 키가 하나 더 붙어 `Ctrl+W`, `Ctrl+L` 같은 셸 키를 그대로 쓸 수 있습니다. 정확한 키는 설정 패널에 나옵니다.

<a id="enterprise"></a>
## 기업이 cozzle을 믿고 쓸 수 있는 이유

**로컬 우선.** cozzle은 사용자 컴퓨터 안에서만 돕니다. cozzle 계정도 cozzle 서버도 없고, 코드·파일·터미널 출력·프롬프트를 어디에도 올리지 않습니다. 에이전트가 자기 제공자에게 보내는 내용은 사용자와 그 도구 사이의 일이고, cozzle은 그것을 중계하거나 기록하지 않습니다.

**텔레메트리 없음.** cozzle 소스에는 분석·사용 추적·충돌 보고 코드가 없습니다. 밖으로 나가는 요청은 아래에 전부 적었으니 직접 확인할 수 있습니다.

<a id="network-access"></a>
**네트워크 접근 전체 목록.** 사용자(또는 에이전트)가 브라우저 탭에서 여는 페이지 말고는 이 요청만 합니다.

| 언제 | 요청 | 보내는 것 |
|---|---|---|
| Git 그래프 탭이 커밋 작성자를 보여 줄 때 | Gravatar(`gravatar.com/avatar/<md5>`) 프로필 이미지. `users.noreply.github.com` 주소는 GitHub(`avatars.githubusercontent.com`, `github.com`). 저장소 `origin`이 github.com이면 먼저 `GET https://api.github.com/repos/<소유자>/<저장소>/commits`로 작성자의 GitHub 프로필 이미지를 찾습니다 | Gravatar: 작성자 이메일의 MD5 해시뿐입니다. GitHub noreply: 주소에 이미 공개된 사용자 번호나 로그인. GitHub API: 저장소 이름과 커밋 해시. 이메일과 로그인 토큰은 보내지 않습니다. 받은 이미지는 `~/.cache/cozzle/avatars`에 캐시합니다. "이미지 없음" 답은 하루 동안 기억하고, 네트워크 오류는 기억하지 않습니다. |
| 브라우저 주소 칸에 주소가 아닌 글을 입력할 때 | 설정 → 브라우저 → 검색 엔진에서 고른 곳으로 검색: Google(기본), Bing, DuckDuckGo, 네이버, 다음, 네이트, Yahoo! JAPAN, Baidu, Qwant, WEB.DE, UOL | 입력한 글만 |
| cozzle이 새 버전을 확인할 때. 켜고 10초 뒤, 그 뒤 6시간마다, 메뉴에서 "업데이트 확인…"을 누를 때 | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **지금 업데이트**를 누르면 `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com`에서 릴리스 zip과 `SHA256SUMS.txt`를 받습니다. 소스로 빌드한 앱에서는 **설치하기**를 누르면 보이는 터미널 탭에서 `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh`를 실행합니다. 이 명령은 `raw.githubusercontent.com`에서 스크립트를 받고 위의 릴리스 파일을 받습니다. | 없습니다. 로그인 정보 없이 `User-Agent: cozzle/<버전>` 헤더만 붙습니다. 자동 확인은 설정 → 일반 → "업데이트 자동 확인"을 끄거나 `~/.config/cozzle/settings.json`에 `"updateCheck": false`를 적으면 멈춥니다. 워크스페이스 설정 파일로는 켜고 끌 수 없습니다. |

**Claude 사용량은 네트워크 없이 얻습니다.** cozzle은 Claude Code 로그인 토큰도 키체인도 읽지 않고, 사용량 API도 부르지 않습니다. cozzle 터미널에서 `claude`를 실행하면 상태 줄 명령을 `cozzle-cli statusline`으로 정하는 `--settings`를 붙입니다. 이 명령은 Claude Code가 넘긴 상태 줄 JSON(모델, 컨텍스트, 요금제 한도)을 `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json`에 저장합니다(권한 0600, 7일 지난 파일은 지움). 그다음 사용자의 상태 줄 명령을 돌리는데, 관리 정책이나 사용자 `~/.claude/settings.json`에 정한 것만 쓰고 프로젝트의 `.claude/settings*.json`에 든 것은 돌리지 않습니다. Codex 사용량은 Codex 세션 기록에서 읽습니다.

**CLI는 로컬 전용이고 범위가 좁습니다.** cozzle은 켜질 때 `127.0.0.1`의 빈 포트 하나에서만 받고, 운영체제 난수로 48자 토큰을 만듭니다. 주소와 토큰은 cozzle이 연 터미널에만 환경 변수로 넘깁니다. 토큰이 맞지 않는 요청은 거절하고, 요청 크기에도 상한이 있습니다. `cozzle` 링크는 공용 임시 폴더가 아니라 권한 `0700`인 사용자 전용 폴더에 둡니다.

**cozzle이 디스크에 남기는 것.** 설정과 복원 상태는 `~/.config/cozzle/`(`settings.json`, `session.json`, 설치한 확장·사용자 스크립트)에 둡니다. Claude·Codex 토큰과 키는 쓰지 않습니다. 브라우저에 저장한 로그인은 사이트·아이디·메모만 `~/.config/cozzle/logins.json`에 두고, 비밀번호와 2단계 인증 비밀값은 macOS 키체인에만 cozzle 전용 항목(서비스 이름 `Cozzle Browser Login`)으로 넣습니다. 브라우저 탭은 일반 브라우저처럼 로그인이 유지되도록 사이트 쿠키와 데이터를 남깁니다. 운영체제 웹뷰 저장소와, 세션 쿠키만 따로 담는 `~/.config/cozzle/browser-session-cookies.plist`(본인만 읽을 수 있는 권한 600)입니다. 설정 → 브라우저 → 고급 → 사이트 데이터 → "지우기…"로 둘 다 지울 수 있습니다. 프로필 이미지는 `~/.cache/cozzle/avatars`에 캐시합니다.

**에이전트 권한은 사용자가 정합니다.** 권한 확인 생략은 기본으로 꺼져 있습니다. 승인을 건너뛰려면 설정에서 스위치를 켜거나 `~/.config/cozzle/settings.json`에 `"bypassPermissions": true`를 넣으세요. 다음에 시작하는 Claude Code·Codex부터, 터미널에서 직접 입력한 실행에만 적용됩니다(에이전트가 돌린 `claude -p`·`codex exec`에는 붙지 않음). 사용자가 직접 넘긴 옵션이 늘 우선합니다.

**보수적인 Git 동작.** Git 그래프는 hard reset, 강제 푸시, 브랜치·태그 삭제 전에 꼭 묻습니다. 강제 푸시는 `--force-with-lease`로만 하고, 합쳐지지 않은 브랜치를 지울 때는 그 커밋을 잃는다고 알립니다. `-`로 시작하는 브랜치·태그·입력 이름은 거절해 Git이 옵션으로 읽지 못하게 합니다.

**감사할 수 있는 오픈 소스.** cozzle은 MIT 라이선스입니다. 앱 전체가 Rust 코드베이스 하나라 직접 읽고 빌드하고 감사할 수 있습니다.

**업무용으로 쓰기 쉬운 라이선스.** cozzle은 [MIT 라이선스](LICENSE)로 공개합니다. 회사가 사내용이나 상업용으로 쓰고, 고치고, 다시 배포하는 데 비용·가입·사용자 수 제한이 없습니다. 카피레프트가 없어서 cozzle을 쓰거나 팀에 맞게 고쳐도 회사 코드를 공개할 의무가 생기지 않습니다. 지킬 조건은 cozzle 사본에 저작권·라이선스 고지를 남기는 것 하나입니다. 다른 MIT 소프트웨어처럼 보증 없이 있는 그대로 제공합니다. 함께 쓰는 Rust 의존성도 MIT, Apache-2.0, BSD, ISC, Zlib 같은 허용형 라이선스입니다. 몇 개는 MPL-2.0인데 그 파일을 고쳤을 때만 적용되며, GPL 전용 의존성은 없습니다. `cargo metadata`로 직접 확인할 수 있습니다.

## 소스에서 빌드

최신 안정 Rust 툴체인(edition 2024)이 필요합니다.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # target/release/cozzle과 target/release/cozzle-cli를 만듦
./target/release/cozzle <폴더> [<폴더> ...]   # 폴더를 워크스페이스로 엶. 인자가 없으면 지난 세션 복원
```

macOS 앱 번들:

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

`cozzle` CLI는 `cozzle-cli`가 앱 실행 파일 옆에 있어야 cozzle 터미널에서 쓸 수 있어서 복사 단계가 있습니다.

## 지원 플랫폼

- **macOS**: 주력 플랫폼입니다. cozzle은 macOS에서 개발하고 매일 씁니다.
- **Linux·Windows**: 릴리스에 Linux tar.gz(x86_64, aarch64)와 Windows zip(x86_64)이 있지만 아직 꾸준히 시험하지는 않고, 저장한 브라우저 로그인 채우기나 업데이트 때 앱을 제자리에서 바꾸는 기능처럼 macOS에서만 되는 기능이 있습니다. 에이전트 통합에는 zsh, bash, sh 중 하나가 필요합니다.
- 화면은 한국어, 영어, 일본어, 중국어(간체), 스페인어, 포르투갈어(브라질), 독일어, 프랑스어로 볼 수 있습니다. 설정 → 일반 → 언어에서 고르고, 기본은 시스템 언어를 따릅니다.

## 기여 / 의견

cozzle은 버즐 팀이 만들며, 팀 밖에서 온 PR은 받지 않습니다(자동으로 닫힙니다). 대신 이슈로 도와주세요. 버그 리포트·기능 요청·문의 중 하나로 [이슈를 열면](https://github.com/teamBuzzle/cozzle/issues/new/choose) 됩니다. 문의는 어느 나라 말로 써도 괜찮습니다. 사용법은 [위키](https://github.com/teamBuzzle/cozzle/wiki)에 있습니다.

보안 문제는 공개 이슈가 아니라 [비공개 보안 권고](https://github.com/teamBuzzle/cozzle/security/advisories/new)로 알려 주세요. [SECURITY.md](SECURITY.md)와 [CONTRIBUTING.md](CONTRIBUTING.md)를 참고하세요.

## 라이선스

MIT. [LICENSE](LICENSE)를 보세요.
