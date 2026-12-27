---
type: Guide
title: "시작하기"
description: "cozzle 설치와 빌드, 첫 워크스페이스 열기, 세션 복원이 동작하는 방식을 다뤄요."
tags: [install, setup]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T12:00:00Z" }
sources:
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
  - id: install
    resource: https://github.com/teamBuzzle/cozzle/blob/main/scripts/install.sh
    title: "scripts/install.sh"
  - id: agent
    resource: https://github.com/teamBuzzle/cozzle/blob/main/docs/AGENT_INSTALL.md
    title: "docs/AGENT_INSTALL.md"
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: session
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/session.rs
    title: "src/session.rs"
---

[English](Getting-Started.md) | 한국어

# 시작하기

이 페이지를 따라 하면 cozzle 터미널에서 에이전트를 켤 수 있어요. 설치부터 첫 워크스페이스 열기까지 차례로 안내해요.

## 1. 설치하기

### Releases에서 받기 (macOS)

릴리스마다 Apple 실리콘용 앱(`cozzle-v<버전>-macos-arm64.zip`), Intel용 앱(`-macos-x86_64.zip`), 둘 다에서 도는 유니버설 앱(`-macos-universal.zip`, `-macos-universal.dmg`)이 있어요. `<버전>`은 릴리스 번호예요(예: `cozzle-v0.29.0-macos-arm64.zip`). macOS 12 이상이 필요해요.[^release]

설치 스크립트를 권장해요.

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

스크립트는 이 순서로 일해요.[^install]

1. 내 Mac의 CPU에 맞는 zip을 받아요. 릴리스에 없으면 유니버설 zip을 받아요.
2. 릴리스의 `SHA256SUMS.txt`로 확인해요.
3. `cozzle.app`을 `/Applications`에 넣어요. 쓸 수 없으면 `~/Applications`에 넣어요.
4. 내려받은 파일의 격리 표시를 지워요. 그래서 macOS가 경고 없이 열어요.

다른 자리에 넣으려면 `PREFIX`를 정해요. 스크립트가 `$PREFIX/Applications`에 설치해요. 예를 들어 `PREFIX=$HOME`이면 `~/Applications`예요. `DESTDIR`은 설치를 다른 루트 아래에 펼쳐요(아래 Linux 절 참고).[^install]

Homebrew로 설치할 수도 있어요:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

dmg로 설치하려면:

1. [Releases](https://github.com/teamBuzzle/cozzle/releases/latest)에서 `cozzle-v<버전>-macos-universal.dmg`(또는 `.zip`)를 받아요.
2. dmg를 연 뒤 cozzle을 응용 프로그램 폴더로 끌어 놓아요.
3. cozzle을 한 번 열어 봐요. Apple Developer ID 서명이 없어 macOS가 막아요. macOS 15부터는 우클릭 → 열기로도 열리지 않아요.
4. 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 눌러요. 또는 아래 명령을 실행해요.

```sh
xattr -dr com.apple.quarantine /Applications/cozzle.app
```

받은 파일이 맞는지 확인하려면 같은 릴리스의 `SHA256SUMS.txt`와 비교해요.

```sh
shasum -a 256 cozzle-*-macos-universal.dmg
```

릴리스 앱에는 `cozzle` 명령(`cozzle-cli`)이 들어 있어요. 릴리스가 나오는 방식은 [릴리스와 버전](Releases-and-Versioning-ko.md)에 있어요.

### Releases에서 받기 (Linux)

릴리스에 `cozzle-v<버전>-linux-x86_64.tar.gz`와 `cozzle-v<버전>-linux-aarch64.tar.gz`가 있어요. Ubuntu 24.04에서 빌드해요. 그래서 glibc 2.39 이상이 필요해요. 브라우저 탭에는 WebKitGTK 4.1(Debian·Ubuntu의 `libwebkit2gtk-4.1-0`)이 필요해요.[^release]

설치 스크립트가 CPU에 맞는 파일을 골라요. `SHA256SUMS.txt`의 서명을 확인하고(OpenSSL 3처럼 `openssl`이 Ed25519를 지원할 때) 그 파일로 받은 파일을 확인한 뒤, `cozzle`·`cozzle-cli`를 `~/.local/bin`에, 메뉴 항목을 `~/.local/share/applications`에 넣어요.[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

다른 자리에 설치하려면 `PREFIX`를 정해요. 실행 파일은 `$PREFIX/bin`에, 메뉴 항목과 아이콘은 `$PREFIX/share`에 들어가요. `PREFIX`가 없으면 지금처럼 `XDG_DATA_HOME`이 메뉴 항목 폴더를 정해요. 패키지를 만들 때처럼 설치를 다른 루트 아래에 펼치려면 `DESTDIR`도 정해요. 모든 파일을 그 아래에 써요. 메뉴 항목은 그대로 `$PREFIX/bin/cozzle`을 가리켜요. macOS에서 `DESTDIR`로 펼친 설치는 `~/.config/cozzle/install.json`을 쓰지 않아요.[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | PREFIX=/opt/cozzle sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | PREFIX=/usr DESTDIR="$PWD/pkg" sh
```

업데이트는 같은 명령을 다시 돌리거나 업데이트 카드의 **지금 업데이트**를 누르면 돼요. cozzle이 새 `.tar.gz`를 받아 `SHA256SUMS.txt`와 서명으로 확인해요. 그다음 새 `cozzle`과 `cozzle-cli`를 원래 폴더의 옛 파일 자리에 이름 바꾸기로 넣은 뒤 다시 켜요. 그 폴더에 쓸 수 없으면 버튼이 `.tar.gz`를 열어요.[^update]

### apt, dnf로 설치하기 (Linux)

cozzle 패키지 저장소를 한 번만 추가하세요. 그다음부터 패키지 관리자가 cozzle과 필요한 라이브러리를 설치해요. 새 버전도 같은 방법으로 받아요. [아래 표](#deb-rpm으로-설치하기-linux)의 운영체제에서 x86_64와 aarch64를 지원해요.

1. 저장소를 추가한 뒤 cozzle을 설치해요.

   Ubuntu 24.04 이상, Debian 13:

   ```sh
   sudo install -d -m 0755 /etc/apt/keyrings
   curl -fsSL https://teambuzzle.github.io/cozzle-packages/cozzle.asc | sudo tee /etc/apt/keyrings/cozzle.asc > /dev/null
   sudo tee /etc/apt/sources.list.d/cozzle.sources > /dev/null <<'EOF'
   Types: deb
   URIs: https://teambuzzle.github.io/cozzle-packages/apt
   Suites: stable
   Components: main
   Signed-By: /etc/apt/keyrings/cozzle.asc
   EOF
   sudo apt update && sudo apt install cozzle
   ```

   Fedora 44 이상. cozzle의 서명 키를 믿을지 dnf가 물어요. 목록과 패키지에서 한 번씩 물을 수 있어요. 아래 지문과 같을 때만 허용하세요.

   ```sh
   curl -fsSL https://teambuzzle.github.io/cozzle-packages/rpm/cozzle.repo | sudo tee /etc/yum.repos.d/cozzle.repo > /dev/null
   sudo dnf install cozzle
   ```
2. 앱 메뉴에서 cozzle을 켜거나 `cozzle`을 실행해요.

업데이트하려면 `sudo apt update && sudo apt install --only-upgrade cozzle`이나 `sudo dnf upgrade --refresh cozzle`을 실행해요. 끝나면 cozzle을 다시 켜요. 업데이트 카드에서도 할 수 있어요. **지금 업데이트**를 누른 뒤 **터미널에서 업데이트**를 누르세요. cozzle이 터미널 탭에서 같은 명령을 실행해요. 비밀번호는 그 탭에 직접 입력해요.[^update] 새 릴리스는 한 시간쯤 안에 저장소에 올라와요.

저장소의 목록에는 서명이 있어요. 저장소의 `.rpm` 파일에도 있어요. `Signed-By` 줄이 있으면 apt가 이 키를 cozzle 저장소에만 써요. 서명이 맞지 않으면 apt와 dnf는 그 저장소에서 아무것도 설치하지 않아요.

| 서명 키 | |
|---|---|
| 지문 | `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B` |
| 유효 기간 | 2031-12-26까지 |

apt가 쓰는 키를 확인하려면 `gpg --show-keys /etc/apt/keyrings/cozzle.asc`를 실행하세요. 이 지문이 나와야 해요.

지우려면 `sudo apt remove cozzle`이나 `sudo dnf remove cozzle`을 실행해요. 저장소도 지우려면 아래 파일을 지워요.

- apt: `/etc/apt/sources.list.d/cozzle.sources`, `/etc/apt/keyrings/cozzle.asc`
- dnf: `/etc/yum.repos.d/cozzle.repo`

### .deb, .rpm으로 설치하기 (Linux)

저장소를 추가하지 않아도 돼요. 릴리스에서 CPU별 패키지를 직접 받을 수 있어요. 같은 파일을 `/usr/bin`과 앱 메뉴에 넣어요. 그래서 컴퓨터의 모든 사용자가 쓸 수 있어요. WebKitGTK 4.1 같은 필요한 라이브러리는 패키지 관리자가 함께 설치해요.[^release]

| 운영체제 | 시험한 버전 | x86_64 | aarch64 |
|---|---|---|---|
| Ubuntu | 24.04, 26.04 | `cozzle_<버전>-1_amd64.deb` | `cozzle_<버전>-1_arm64.deb` |
| Debian | 13 | `cozzle_<버전>-1_amd64.deb` | `cozzle_<버전>-1_arm64.deb` |
| Fedora | 44, 45 | `cozzle-<버전>-1.x86_64.rpm` | `cozzle-<버전>-1.aarch64.rpm` |

Ubuntu 22.04나 Debian 12 같은 옛 버전은 glibc가 cozzle에 필요한 것보다 낮아요. 그래서 패키지 관리자가 설치를 거절해요.

1. [Releases](https://github.com/teamBuzzle/cozzle/releases/latest)에서 내 시스템에 맞는 파일을 받아요.
2. 받은 폴더에서 설치해요.

   ```sh
   sudo apt install ./cozzle_*.deb      # Ubuntu, Debian
   sudo dnf install ./cozzle-*.rpm      # Fedora
   ```
3. 앱 메뉴에서 cozzle을 켜거나 `cozzle`을 실행해요.

업데이트하려면 새 파일을 받아 같은 방법으로 설치한 뒤 cozzle을 다시 켜요. cozzle은 패키지에 속한 파일을 직접 바꾸지 않아요. 그래서 저장소가 없으면 **지금 업데이트**가 릴리스 페이지를 열어요.[^update] 지우려면 `sudo apt remove cozzle`이나 `sudo dnf remove cozzle`을 실행해요.

직접 받은 패키지 자체에는 서명이 없어요. 설치하기 전에 확인하려면 [다운로드 확인](Enterprise-and-Security-Review-ko.md#다운로드-확인)을 보세요.

### Releases에서 받기 (Windows)

1. [Releases](https://github.com/teamBuzzle/cozzle/releases/latest)에서 `cozzle-v<버전>-windows-x86_64.zip`(예: `cozzle-v0.29.0-windows-x86_64.zip`)을 받아요.
2. 아무 곳에나 풀어요. cozzle 터미널에서 `cozzle` 명령이 되도록 `cozzle-cli.exe`를 `cozzle.exe` 옆에 두세요.
3. `cozzle.exe`를 실행해요. 코드 서명이 없어 처음 켤 때 SmartScreen이 경고할 수 있어요. **추가 정보 → 실행**을 누르세요.[^release]

**지금 업데이트**는 새 zip을 받아 `SHA256SUMS.txt`와 서명으로 확인해요. 그다음 원래 폴더의 `cozzle.exe`와 `cozzle-cli.exe`를 바꾼 뒤 다시 켜요. Windows는 돌고 있는 프로그램을 덮어쓸 수 없어요. 그래서 옛 파일을 먼저 다른 이름으로 옮겨요. 옮긴 파일은 다음 업데이트 때 지워요.[^update]

CI가 macOS·Linux·Windows에서 cozzle을 빌드한 뒤 테스트해요. `main`에 올라오는 커밋과 풀 리퀘스트마다, 그리고 매주 한 번 돌아요. 매일 쓰는 곳은 macOS예요. macOS에서만 되는 기능이 있어요. [지원 플랫폼](Platform-Support-ko.md)을 보세요.

Linux에서는 브라우저 탭용 WebKitGTK 4.1이 없으면 앱이 켜지지 않아요. 설치 스크립트가 먼저 확인한 뒤 설치할 패키지를 알려 줘요(예: Debian·Ubuntu는 `sudo apt install libwebkit2gtk-4.1-0`). 라이브러리가 있어도 브라우저 탭을 띄우지 못하면 그 탭에 **브라우저에는 WebKitGTK 4.1이 필요해요**와 **다시 시도**가 보여요. 터미널·파일·Git은 그대로 써요.

### 프롬프트로 설치하기

Claude Code, Codex, Gemini CLI 같은 코딩 에이전트를 이미 쓴다면 설치를 맡길 수 있어요. macOS·Linux·Windows에서 돼요.

1. cozzle을 설치할 컴퓨터의 터미널에서 에이전트를 켜요.
2. 이 프롬프트를 붙여 넣어요. cozzle을 설치해 달라는 내용이에요. 답은 내 언어로 해요.

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

3. 에이전트가 묻는 것에 답해요. 명령을 실행하기 전에 허락을 구할 수도 있어요.

에이전트는 [에이전트용 설치 안내](../AGENT_INSTALL.md)를 따라요.[^agent]

- 위 방법들과 같은 릴리스 파일을 설치해요. `SHA256SUMS.txt`와 다르면 멈춰요.
- 이미 설치한 cozzle을 바꾸기 전에 먼저 물어요. 설정과 데이터는 그대로 남아요.
- cozzle이 켜져 있으면 설치하지 않아요. 대신 **지금 업데이트**를 누르라고 알려 줘요.
- Gatekeeper나 SmartScreen을 끄지 않아요. cozzle에는 Apple Developer ID 서명과 Windows 코드 서명이 없어요. 그래서 위의 서명 안내가 여기에도 적용돼요.
- 끝나면 버전, 설치 위치, 여는 방법, 지우는 방법을 알려 줘요.

### 설치 문제 해결하기

| 보이는 것 | 까닭 | 할 일 |
|---|---|---|
| `cozzle install: curl is required`(또는 `shasum`, `ditto`, `sha256sum`, `tar`) | 스크립트에 필요한 도구가 없어요 | 패키지 관리자로 그 도구를 설치한 뒤 명령을 다시 실행해요 |
| `cozzle install: cozzle needs WebKitGTK 4.1. Install it first, …` | Linux: 브라우저 탭에 쓰는 라이브러리가 없어요. 이것 없이는 앱이 켜지지 않아요 | 메시지에 나온 패키지를 설치하고(Debian·Ubuntu `sudo apt install libwebkit2gtk-4.1-0`, Fedora `sudo dnf install webkit2gtk4.1`, Arch `sudo pacman -S webkit2gtk-4.1`) 명령을 다시 실행해요 |
| `cozzle install: only x86_64 and aarch64 are supported on Linux` | 릴리스에 이 CPU용 파일이 없어요 | [직접 빌드](#직접-빌드하기)해요 |
| `cozzle install: only macOS and Linux are supported (on Windows, download the zip from the releases page)` | 스크립트는 이 운영체제에 설치하지 않아요 | Windows라면 [Releases에서 받기 (Windows)](#releases에서-받기-windows)를 따라 해요 |
| `cozzle install: could not find the latest release` | `api.github.com`에 닿지 못했거나 GitHub가 요청을 거절했어요 | 네트워크나 프록시를 확인한 뒤 다시 해 보세요. 안 되면 [Releases](https://github.com/teamBuzzle/cozzle/releases/latest)에서 파일을 직접 받아요 |
| `cozzle install: signature check failed` 또는 `cozzle install: checksum mismatch` | 받은 파일이 릴리스의 서명된 `SHA256SUMS.txt`와 달라요. 아무것도 설치하지 않았어요 | 명령을 다시 실행해요. 또 실패하면 그 파일을 설치하지 마세요. [이슈를 남겨](Feedback-and-Issues-ko.md) 주세요 |
| `No openssl with Ed25519 support; checking the SHA-256 checksum only` | 오류가 아니에요. 이 컴퓨터의 `openssl`이 Ed25519 서명을 확인하지 못해(macOS에 들어 있는 것이 그래요) 체크섬만 확인해요 | 할 일이 없어요. 설치는 계속돼요 |
| `cozzle`을 켤 때 ``version `GLIBC_2.43' not found`` | x86_64 Linux: v0.24.0부터 v0.29.0까지의 빌드는 Ubuntu 24.04와 Debian 13에 있는 것보다 새로운 glibc가 필요해요 | v0.29.0 다음 릴리스를 설치하세요. 앱이 켜지지 않아도 설치 명령을 다시 실행하면 돼요 |
| 앱이 `/Applications`가 아니라 `~/Applications`에 들어갔어요 | macOS: `/Applications`에 쓸 수 없어 내 응용 프로그램 폴더를 썼어요 | 그대로 쓰거나, `PREFIX`로 폴더를 정해요 |
| `Add <폴더> to your PATH to run cozzle from a terminal` | Linux: `~/.local/bin`이 `PATH`에 없어요. 메뉴 항목은 그대로 돼요 | 셸 시작 파일에서 그 폴더를 `PATH`에 넣어요 |
| macOS가 cozzle을 확인할 수 없다거나 확인되지 않은 개발자의 앱이라고 해요 | dmg나 zip으로 설치했어요. 앱에 Apple Developer ID 서명이 없어요 | 시스템 설정 → 개인정보 보호 및 보안 → **그래도 열기**를 누르거나 `xattr -dr com.apple.quarantine /Applications/cozzle.app`을 실행해요. 설치 스크립트는 이 표시를 지워 줘요 |
| Windows에 SmartScreen 경고가 떠요 | 실행 파일에 코드 서명이 없어요 | **추가 정보 → 실행**을 눌러요 |
| cozzle 터미널에서 `cozzle: command not found` | `cozzle-cli`가 앱 실행 파일 옆에 없어요 | [자주 묻는 질문](FAQ-ko.md#문제-해결)을 보세요 |

다른 문제는 [자주 묻는 질문·문제 해결](FAQ-ko.md)에 있어요.

### 직접 빌드하기

준비물:

- Rust 툴체인. Rust 1.85 이상이 필요해요. 에디션 2024를 쓰기 때문이에요.
- `git`. Git 그래프, 변경 사항, 검색, 파일 목록 색이 모두 `git`을 불러요.
- `curl`. 커밋 작성자 프로필 이미지를 받을 때와 업데이트를 확인할 때 써요. 없어도 앱은 돌아가요.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release
```

`target/release/`에 실행 파일 두 개가 생겨요.[^readme]

| 파일 | 하는 일 |
|---|---|
| `cozzle` | 앱 |
| `cozzle-cli` | cozzle 터미널에서 쓰는 `cozzle` 명령. 앱 실행 파일과 **같은 폴더**에 있어야 해요 |

개발 중에는 `cargo run -- <폴더>`로 앱을 바로 켜요. `cargo run`은 앱만 다시 빌드해요. `cozzle` 명령을 고쳤다면 `cargo build`를 한 번 더 해요.

macOS 앱 꾸러미를 만들려면:

```sh
cargo install cargo-bundle
cargo bundle --release
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

마지막 줄을 빼면 그 앱의 터미널에서 `cozzle` 명령이 동작하지 않아요.

macOS에서 평소 개발할 때는 `scripts/bundle-dev.sh`가 이 과정을 한 번에 해요.

```sh
scripts/bundle-dev.sh release                # 빌드 → target/release/cozzle.app 만들기 → ad-hoc 서명 → 열기
scripts/bundle-dev.sh                        # 디버그 빌드로 같은 일을 합니다(target/debug/cozzle.app)
```

- 릴리스 워크플로와 같은 방식으로 꾸러미를 만들고(실행 파일 둘, 아이콘, `Info.plist`, 언어 자료) `assets/macos/cozzle.entitlements`로 ad-hoc 서명해요.
- 실행 파일만 띄우면(`cargo run`, `target/*/cozzle`) macOS의 권한 창, 전체 디스크 접근 목록, 파일 대화 상자에 cozzle 이름·아이콘·시스템 언어가 나오지 않아요. cozzle은 시스템 알림도 보내지 않아요. 알림은 자기 알림 목록에만 남겨요.
- `COZZLE_BUNDLE_NO_OPEN=1`을 주면 꾸러미만 만들어요. 앱은 열지 않아요.
- 다시 서명하면 ad-hoc 서명이 바뀌어요. 그래서 다시 빌드한 뒤 macOS가 권한을 또 물을 수 있어요.
- ad-hoc 서명한 꾸러미는 예전 macOS 알림 API로 알림을 보내요. macOS가 물으면 시스템 설정 → 알림 → cozzle에서 켜요.

브라우저 탭은 운영체제 웹뷰를 써요(macOS WKWebView, Windows WebView2, Linux WebKitGTK). 운영체제별 차이는 [FAQ](FAQ-ko.md#알려진-한계)에 있어요.

## 2. 실행하기

릴리스 앱은 응용 프로그램 폴더에서 cozzle을 열어요. 직접 빌드했다면 폴더를 인자로 줘요.

```sh
# 폴더 하나
./target/release/cozzle ~/dev/my-app

# 폴더 여러 개. 각각 워크스페이스가 됩니다
./target/release/cozzle ~/dev/my-app ~/dev/my-api
```

- 없는 경로나 폴더가 아닌 인자는 건너뛰어요.
- 폴더 없이 켜면 [지난 세션](#세션-복원)을 되살려요. 지난 세션이 없으면 지금 폴더를 열어요.

## 3. 첫 워크스페이스 열기

1. 왼쪽 사이드바의 **새 워크스페이스**를 누르거나 `⌘N`(macOS 밖 `Ctrl+Shift+N`)을 눌러요.
2. 폴더를 골라요. 워크스페이스가 생겨요. 그 폴더에서 터미널 탭도 열려요.
3. 터미널에서 `claude`나 `codex`를 실행해요. 에이전트는 처음부터 `cozzle` 명령을 알아요. 자세한 내용은 [AI 에이전트](AI-Agents-ko.md)에 있어요.

## 세션 복원

cozzle은 10초마다, 그리고 끌 때 지금 상태를 `~/.config/cozzle/session.json`에 저장해요. 폴더 없이 다시 켜면 아래를 되살려요.[^session]

- 워크스페이스와 하위 워크스페이스, 접힘 상태, 마지막으로 보던 워크스페이스와 탭
- 탭 종류, 붙인 이름, 순서
- 터미널의 작업 폴더
- 브라우저 탭이 보던 주소(`http`·`https`만)
- 편집 탭이 열던 파일
- 워크스페이스마다 칸 나누기(칸의 탭, 방향, 크기)
- 좌우 사이드바의 넓이와 접힘
- 터미널에서 돌던 Claude Code·Codex 세션. 그 탭에서 `claude --resume <번호>` 또는 `codex resume <번호>`가 자동으로 실행돼요.
- 저장하지 않은 편집 글. Dock에서 끄기, 로그아웃, 시스템 종료처럼 묻지 않고 꺼졌을 때 남겨요.
  - 편집기에 저장하지 않은 채로 돌아와요. 파일에는 쓰지 않아요. 그사이 파일이 바뀌었으면 알려 줘요.
  - 여러 cozzle이 함께 꺼져도 글이 모두 남아요. 한 파일에 글이 둘이면 탭 두 개로 돌아와요.
  - 글은 저장하거나 버릴 때까지 나만 읽을 수 있는 `~/.config/cozzle/restore.json`에 있어요. 그래서 다시 켠 뒤 충돌해도 남아요.

그새 지워진 폴더의 워크스페이스와 지워진 파일의 편집 탭은 되살리지 않아요. 터미널은 터미널 호스트에 아직 살아 있으면 다시 붙어요. 아니면 새 셸을 띄워요. 셸 기록은 복원하지 않아요. 브라우저 로그인이 남는 방식은 [브라우저](Browser-ko.md#로그인-유지)에 있어요.

## cozzle 업데이트

새 버전이 나오면 업데이트 카드에 **지금 업데이트**가 보여요. 업데이트해도 하던 작업은 끊기지 않아요.[^update]

1. **지금 업데이트**를 눌러요. cozzle은 이 Mac의 아키텍처용 파일(`-macos-arm64.zip` 또는 `-macos-x86_64.zip`, 유니버설 zip의 절반쯤. 이 파일이 없는 릴리스는 유니버설 zip)을 받아 `SHA256SUMS.txt`와 서명으로 확인해요. 계속 쓰는 동안 앱을 그 자리에서 바꿔 넣어요.
2. 카드가 **업데이트 준비됨 · 다시 시작**으로 바뀌어요. 지금 **다시 시작**하거나, **끌 때 적용**을 눌러 다음에 켤 때 새 버전으로 열어요.
3. 다시 켜면 새 버전이 하던 자리에서 열려요. [세션 복원](#세션-복원)의 모든 것이 돌아와요. 저장하지 않은 편집 글과 커서, 우측 패널과 설정 탭, 터미널마다 마지막 1,000줄(새 프롬프트 위에 흐리게)도 되살려요.

터미널은 다시 시작하는 동안에도 계속 돌아가요. 셸, 개발 서버, Claude Code·Codex 세션이 터미널 호스트에서 살아 있어요. 새 버전이 그대로 다시 붙어요. [터미널 → 다시 켜도 살아 있는 터미널](Terminal-ko.md#다시-켜도-살아-있는-터미널)을 보세요.

터미널 호스트를 껐다면 다시 시작하기 전에 멈출 프로그램을 보여 줘요. 고른 명령(`npm run dev` 등)은 같은 탭에서 다시 돌아요. Claude Code·Codex 세션은 이어서 열려요.

`.deb`나 `.rpm`으로 설치한 cozzle은 패키지 관리자로 업데이트해요. [apt, dnf로 설치하기 (Linux)](#apt-dnf로-설치하기-linux)를 보세요.

소스 빌드(`target/…`)는 스스로 업데이트하지 않아요. 카드에 설치된 cozzle이 있으면 **설치된 앱 열기**, 없으면 설치 스크립트를 새 터미널 탭에서 돌리는 **설치하기**가 보여요.

업데이트 카드(최신 버전, 새 버전, 설치 중, 준비됨, 멈출 프로그램 목록, 실패, 소스 빌드)의 버튼은 모두 오른쪽 아래에 있어요. **지금 업데이트**·**다시 시작**·**확인** 같은 주 버튼이 맨 오른쪽이에요.

다음: [워크스페이스와 탭](Workspaces-and-Tabs-ko.md)

[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^readme]: [README.md](../../README.md)
[^install]: [scripts/install.sh](../../scripts/install.sh)
[^agent]: [docs/AGENT_INSTALL.md](../AGENT_INSTALL.md)
[^session]: [src/session.rs](../../src/session.rs)
[^update]: [src/update.rs](../../src/update.rs)
