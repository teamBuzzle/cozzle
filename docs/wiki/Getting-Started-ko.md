---
type: Guide
title: "시작하기"
description: "cozzle을 설치하거나 빌드하고, 첫 워크스페이스를 열고, 세션 복원이 동작하는 방식을 다룹니다."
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
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: session
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/session.rs
    title: "src/session.rs"
---

[English](Getting-Started.md) | 한국어

# 시작하기

이 페이지를 따라 하면 cozzle을 설치하고, 첫 워크스페이스를 열고, 터미널에서 에이전트를 켭니다.

## 1. 설치하기

### Releases에서 받기 (macOS)

[Releases](https://github.com/teamBuzzle/cozzle/releases)가 비어 있으면 아직 첫 릴리스 전입니다. 그때는 [직접 빌드](#직접-빌드하기)하세요.

릴리스 앱은 Apple 실리콘과 Intel에서 모두 도는 유니버설 앱입니다. macOS 12 이상이 필요합니다.[^release]

설치 스크립트를 권장합니다. `cozzle.app`을 `/Applications`(또는 `~/Applications`)에 넣고 내려받은 파일의 격리 표시를 지워, macOS가 경고 없이 엽니다.[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

다른 자리에 넣으려면 `PREFIX`를 정합니다. 스크립트가 `$PREFIX/Applications`에 설치합니다. 예를 들어 `PREFIX=$HOME`이면 `~/Applications`입니다. `DESTDIR`은 설치를 다른 루트 아래에 펼칩니다(아래 Linux 절 참고).[^install]

Homebrew로 설치할 수도 있습니다:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

dmg로 설치하려면:

1. [Releases](https://github.com/teamBuzzle/cozzle/releases/latest)에서 `cozzle-<버전>-macos-universal.dmg`(또는 `.zip`)를 받습니다.
2. dmg를 열고 cozzle을 응용 프로그램 폴더로 끌어 놓습니다.
3. cozzle을 한 번 열어 봅니다. Apple Developer ID 서명이 없어 macOS가 막습니다. macOS 15부터는 우클릭 → 열기로도 열리지 않습니다.
4. 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 누릅니다. 또는 아래 명령을 실행합니다.

```sh
xattr -dr com.apple.quarantine /Applications/cozzle.app
```

받은 파일이 맞는지 확인하려면 같은 릴리스의 `SHA256SUMS.txt`와 비교합니다.

```sh
shasum -a 256 cozzle-*-macos-universal.dmg
```

릴리스 앱에는 `cozzle` 명령(`cozzle-cli`)이 들어 있습니다. 릴리스가 나오는 방식은 [릴리스와 버전](Releases-and-Versioning-ko.md)에 있습니다.

### Releases에서 받기 (Linux)

릴리스에 `cozzle-<버전>-linux-x86_64.tar.gz`와 `cozzle-<버전>-linux-aarch64.tar.gz`가 있습니다. Ubuntu 24.04에서 빌드해 glibc 2.39 이상이 필요하고, 브라우저 탭에는 WebKitGTK 4.1(Debian·Ubuntu의 `libwebkit2gtk-4.1-0`)이 필요합니다.[^release]

설치 스크립트가 CPU에 맞는 파일을 골라 `SHA256SUMS.txt`로 확인하고 `cozzle`·`cozzle-cli`를 `~/.local/bin`에, 메뉴 항목을 `~/.local/share/applications`에 넣습니다.[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

다른 자리에 설치하려면 `PREFIX`를 정합니다. 실행 파일은 `$PREFIX/bin`에, 메뉴 항목과 아이콘은 `$PREFIX/share`에 들어갑니다. `PREFIX`가 없으면 지금처럼 `XDG_DATA_HOME`이 메뉴 항목 폴더를 정합니다. 패키지를 만들 때처럼 설치를 다른 루트 아래에 펼치려면 `DESTDIR`도 정합니다. 모든 파일이 그 아래에 쓰이고, 메뉴 항목은 그대로 `$PREFIX/bin/cozzle`을 가리킵니다. macOS에서 `DESTDIR`로 펼친 설치는 `~/.config/cozzle/install.json`을 쓰지 않습니다.[^install]

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | PREFIX=/opt/cozzle sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | PREFIX=/usr DESTDIR="$PWD/pkg" sh
```

업데이트는 같은 명령을 다시 돌리거나 업데이트 카드의 **지금 업데이트**를 누르면 됩니다. cozzle이 새 `.tar.gz`를 받아 `SHA256SUMS.txt`와 서명으로 확인하고, 새 `cozzle`과 `cozzle-cli`를 원래 폴더의 옛 파일 자리에 이름 바꾸기로 넣은 뒤 다시 켭니다. 그 폴더에 쓸 수 없으면 단추가 `.tar.gz`를 엽니다.[^update]

### Releases에서 받기 (Windows)

`cozzle-<버전>-windows-x86_64.zip`을 받아 아무 곳에나 풀고 `cozzle.exe`를 실행합니다. cozzle 터미널에서 `cozzle` 명령이 되도록 `cozzle-cli.exe`를 옆에 두세요. 코드 서명이 없어 처음 켤 때 SmartScreen이 경고할 수 있습니다. **추가 정보 → 실행**을 누르세요.[^release]

**지금 업데이트**는 새 zip을 받아 `SHA256SUMS.txt`와 서명으로 확인하고, 원래 폴더의 `cozzle.exe`와 `cozzle-cli.exe`를 바꾼 뒤 다시 켭니다. Windows는 돌고 있는 프로그램을 덮어쓸 수 없어서 옛 파일을 먼저 다른 이름으로 옮기고, 다음 업데이트 때 지웁니다. winget으로 설치했으면 winget으로 업데이트합니다.[^update]

`main`에 올라오는 커밋, 풀 리퀘스트, 매주 한 번 macOS·Linux·Windows에서 빌드하고 테스트합니다. 매일 쓰는 곳은 macOS이고, macOS에서만 되는 기능이 있습니다. [지원 플랫폼](Platform-Support-ko.md)을 보세요.

Linux에서는 앱이 브라우저 탭용 WebKitGTK 4.1에 링크되어 있어 이것 없이는 켜지지 않습니다. 설치 스크립트가 먼저 확인하고 설치할 패키지를 알려 줍니다(예: Debian·Ubuntu는 `sudo apt install libwebkit2gtk-4.1-0`). 라이브러리는 있는데 브라우저 탭을 띄우지 못하면 그 탭에 **브라우저에는 WebKitGTK 4.1이 필요합니다**와 **다시 시도**가 보이고, 터미널·파일·Git은 그대로 씁니다.

### 직접 빌드하기

준비물:

- Rust 툴체인. 에디션 2024를 쓰므로 Rust 1.85 이상이 필요합니다.
- `git`. Git 그래프, 소스 제어, 검색, 파일 목록 색이 모두 `git`을 부릅니다.
- `curl`. 커밋 작성자 프로필 이미지와 Claude 사용량을 받을 때 씁니다. 없어도 앱은 돕니다.

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release
```

`target/release/`에 실행 파일 두 개가 생깁니다.[^readme]

| 파일 | 하는 일 |
|---|---|
| `cozzle` | 앱 |
| `cozzle-cli` | cozzle 터미널에서 쓰는 `cozzle` 명령. 앱 실행 파일과 **같은 폴더**에 있어야 합니다 |

개발 중에는 `cargo run -- <폴더>`로 앱을 바로 켭니다. `cargo run`은 앱만 다시 빌드하므로, `cozzle` 명령을 고쳤다면 `cargo build`를 한 번 더 합니다.

macOS 앱 꾸러미를 만들려면:

```sh
cargo install cargo-bundle
cargo bundle --release
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

마지막 줄을 빼면 그 앱의 터미널에서 `cozzle` 명령이 동작하지 않습니다.

macOS에서 평소 개발할 때는 `scripts/bundle-dev.sh`가 이 과정을 한 번에 합니다.

```sh
scripts/bundle-dev.sh release                # 빌드하고 target/release/cozzle.app을 만들어 ad-hoc 서명한 뒤 엽니다
scripts/bundle-dev.sh                        # 디버그 빌드로 같은 일을 합니다(target/debug/cozzle.app)
```

- 릴리스 워크플로와 같은 방식으로 꾸러미를 만들고(실행 파일 둘, 아이콘, `Info.plist`, 언어 자료) `assets/macos/cozzle.entitlements`로 ad-hoc 서명합니다.
- 실행 파일만 띄우면(`cargo run`, `target/*/cozzle`) macOS가 권한 창, 전체 디스크 접근 목록, 파일 대화 상자를 cozzle 이름·아이콘·시스템 언어 없이 보여 주고, cozzle은 시스템 알림을 보내지 않고 자기 알림 목록에만 남깁니다.
- `COZZLE_BUNDLE_NO_OPEN=1`을 주면 꾸러미만 만들고 열지 않습니다.
- 다시 서명하면 ad-hoc 서명이 바뀌어서, 다시 빌드한 뒤 macOS가 권한을 또 물을 수 있습니다.
- ad-hoc 서명한 꾸러미는 예전 macOS 알림 API로 알림을 보냅니다. macOS가 물으면 시스템 설정 → 알림 → cozzle에서 켭니다.

브라우저 탭은 운영체제 웹뷰를 씁니다(macOS WKWebView, Windows WebView2, Linux WebKitGTK). cozzle은 macOS에서 매일 쓰며 만들고, Linux·Windows 빌드는 `main`에 올라오는 커밋마다 빌드하고 테스트합니다. 운영체제별 차이는 [FAQ](FAQ-ko.md#알려진-한계)에 있습니다.

## 2. 실행하기

릴리스 앱은 응용 프로그램 폴더에서 cozzle을 엽니다. 직접 빌드했다면 폴더를 인자로 줍니다.

```sh
# 폴더 하나
./target/release/cozzle ~/dev/my-app

# 폴더 여러 개. 각각 워크스페이스가 됩니다
./target/release/cozzle ~/dev/my-app ~/dev/my-api
```

- 없는 경로나 폴더가 아닌 인자는 건너뜁니다.
- 폴더 없이 켜면 [지난 세션](#세션-복원)을 되살립니다. 지난 세션이 없으면 지금 폴더를 엽니다.

## 3. 첫 워크스페이스 열기

1. 왼쪽 사이드바의 **새 워크스페이스**를 누르거나 `⌘N`(macOS 밖 `Ctrl+Shift+N`)을 누릅니다.
2. 폴더를 고릅니다. 워크스페이스가 생기고 그 폴더에서 터미널 탭이 열립니다.
3. 터미널에서 `claude`나 `codex`를 실행합니다. 에이전트가 `cozzle` 명령을 알고 시작합니다. 자세한 내용은 [AI 에이전트](AI-Agents-ko.md)에 있습니다.

## 세션 복원

cozzle은 10초마다, 그리고 끌 때 지금 상태를 `~/.config/cozzle/session.json`에 저장합니다. 폴더 없이 다시 켜면 아래를 되살립니다.[^session]

- 워크스페이스와 접힘 상태, 마지막으로 보던 워크스페이스와 탭
- 탭 종류, 붙인 이름, 순서
- 터미널의 작업 폴더
- 브라우저 탭이 보던 주소(`http`·`https`만)
- 편집 탭이 열던 파일
- 워크스페이스마다 칸 나누기(칸의 탭, 방향, 크기)
- 좌우 사이드바의 넓이와 접힘
- 터미널에서 돌던 Claude Code·Codex 세션. 그 탭에서 `claude --resume <번호>` 또는 `codex resume <번호>`가 자동으로 실행됩니다.

그새 지워진 폴더의 워크스페이스와 지워진 파일의 편집 탭은 되살리지 않습니다. 터미널은 터미널 호스트에 아직 살아 있으면 다시 붙고, 아니면 새 셸을 띄웁니다. 셸 기록은 복원하지 않습니다. 브라우저 로그인이 남는 방식은 [브라우저](Browser-ko.md#로그인-유지)에 있습니다.

## cozzle 업데이트

새 버전이 나오면 업데이트 카드에 **지금 업데이트**가 보입니다. 업데이트해도 하던 작업은 끊기지 않습니다.[^update]

1. **지금 업데이트**를 누릅니다. cozzle은 이 Mac의 아키텍처용 파일(`-macos-arm64.zip` 또는 `-macos-x86_64.zip`, 유니버설 zip의 절반쯤. 이 파일이 없는 릴리스는 유니버설 zip)을 받아 `SHA256SUMS.txt`와 서명으로 확인하고, 계속 쓰는 동안 앱을 그 자리에서 바꿔 넣습니다.
2. 카드가 **업데이트 준비됨 · 다시 시작**으로 바뀝니다. 지금 **다시 시작**하거나, **끌 때 적용**을 눌러 다음에 켤 때 새 버전으로 엽니다.
3. 다시 켜면 새 버전이 하던 자리에서 열립니다. [세션 복원](#세션-복원)의 모든 것에 더해, 저장하지 않은 편집 글과 커서, 우측 패널과 설정 탭, 터미널마다 마지막 1,000줄(새 프롬프트 위에 흐리게)을 되살립니다.

터미널은 다시 시작하는 동안에도 계속 돕니다. 셸, 개발 서버, Claude Code·Codex 세션이 터미널 호스트에서 살아 있고, 새 버전이 그대로 다시 붙습니다. [터미널 → 다시 켜도 살아 있는 터미널](Terminal-ko.md#다시-켜도-살아-있는-터미널)을 보세요.

터미널 호스트를 껐다면 다시 시작하기 전에 멈출 프로그램을 보여 줍니다. 고른 명령(`npm run dev` 등)은 같은 탭에서 다시 돌고, Claude Code·Codex 세션은 이어서 열립니다.

소스 빌드(`target/…`)는 스스로 업데이트하지 않습니다. 카드에 설치된 cozzle이 있으면 **설치된 앱 열기**, 없으면 설치 스크립트를 새 터미널 탭에서 돌리는 **설치하기**가 보입니다.

업데이트 카드(최신 버전, 새 버전, 설치 중, 준비됨, 멈출 프로그램 목록, 실패, 소스 빌드)의 단추는 모두 오른쪽 아래에 있고, **지금 업데이트**·**다시 시작**·**확인** 같은 주 단추가 맨 오른쪽입니다.

다음: [워크스페이스와 탭](Workspaces-and-Tabs-ko.md)

[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^readme]: [README.md](../../README.md)
[^install]: [scripts/install.sh](../../scripts/install.sh)
[^session]: [src/session.rs](../../src/session.rs)
[^update]: [src/update.rs](../../src/update.rs)
