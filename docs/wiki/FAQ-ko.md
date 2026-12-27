---
type: Guide
title: "자주 묻는 질문·문제 해결"
description: "증상별 cozzle 문제 해결 방법과 알려진 한계를 정리해요."
tags: [troubleshooting, faq]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T09:30:00Z" }
sources:
  - id: extensions
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/extensions.rs
    title: "src/extensions.rs"
  - id: close-prs
    resource: https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md
    title: "CONTRIBUTING.md"
  - id: usage
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/usage.rs
    title: "src/usage.rs"
  - id: ssh-auth
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ssh_auth.rs
    title: "src/ssh_auth.rs"
---

[English](FAQ.md) | 한국어

# 자주 묻는 질문·문제 해결

cozzle이 기대대로 동작하지 않을 때 증상으로 찾는 페이지예요. 항목마다 원인과 해결 방법을 적었어요. 여기에 없는 문제는 [이슈](https://github.com/teamBuzzle/cozzle/issues/new/choose)로 알려 주세요. 문의는 어느 나라 말로 써도 돼요. [제보와 이슈](Feedback-and-Issues-ko.md)

## 문제 해결

### 터미널에서 `cozzle: command not found`

`cozzle` 명령은 앱 실행 파일과 같은 폴더에 `cozzle-cli`가 있을 때만 준비돼요.

```sh
cargo build --release          # cozzle-cli도 함께 만듭니다
ls target/release/cozzle-cli
```

[Releases](https://github.com/teamBuzzle/cozzle/releases)에서 받은 `cozzle.app`에는 `cozzle-cli`가 들어 있어요. 직접 `cargo bundle`로 만든 앱이라면 `cozzle.app/Contents/MacOS/`에 `cozzle-cli`를 넣으세요. 그 뒤 **새로 연** 터미널 탭부터 돼요.

### macOS에서 "확인되지 않은 개발자" 경고로 앱이 안 열린다

릴리스 앱은 Apple Developer ID 서명이 없어요. macOS 15부터는 우클릭 → 열기로도 경고를 넘길 수 없어요. cozzle을 한 번 열어 본 뒤 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 누르세요. 또는 아래 명령을 실행해요.

```sh
xattr -dr com.apple.quarantine /Applications/cozzle.app
```

설치 스크립트(`curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh`)는 격리 표시를 지워 줘요. 이 스크립트로 설치한 앱은 이 단계 없이 열려요.

### "cozzle 앱에서 연 터미널 안에서만 쓸 수 있어요"

cozzle 밖 터미널이거나, 환경 변수 `COZZLE_ADDR`·`COZZLE_TOKEN`이 사라진 셸이에요(`sudo -i`, `env -i`, 원격 접속 등). cozzle 터미널 탭에서 다시 실행하세요.

### "this terminal cannot prove which cozzle tab it is"

무언가를 바꾸는 `cozzle` 명령은 어느 탭에서 왔는지 증명해야 해요. 이 터미널에 탭의 키(`COZZLE_TAB_KEY`)가 없거나, 키를 받은 탭이 이미 닫혔어요. 읽기만 하는 명령은 그대로 돼요.

- **tmux 안이라면**: tmux 서버를 처음 켠 탭이 닫힌 거예요. tmux에서 하던 일을 마친 뒤 `tmux kill-server`를 실행하세요. 그 서버의 세션이 모두 끝나요. 그다음 새 cozzle 터미널 탭에서 tmux를 다시 켜세요.
- **에이전트에서만 그렇다면**: 이름에 `TOKEN`이나 `KEY`가 든 환경 변수를 빼는 에이전트 설정을 찾으세요. 거기서 `COZZLE_TAB_KEY`와 `COZZLE_TOKEN`은 통과시키세요. `COZZLE_TOKEN`까지 빠지면 "cozzle 앱에서 연 터미널 안에서만 쓸 수 있어요"가 나와요.
- **그 밖에는**: 새 cozzle 터미널 탭에서 다시 실행하세요.

### `claude`를 켜도 에이전트가 `cozzle` 명령을 모른다

- 셸이 zsh·bash·sh가 아니면(fish, nu 등) 안내를 붙이는 셸 함수가 정의되지 않아요. 셸을 바꾸거나 `cozzle guide` 내용을 직접 알려 주세요.
- `command claude`로 실행하면 안내 없이 원래 명령이 돌아가요.
- 하위 명령(`claude mcp …`, `codex login` 등)에는 안내를 붙이지 않아요.

### 하단에 Claude 한도(5시간·주간)가 안 나온다

한도는 `cozzle-cli statusline`이 저장한 Claude Code 상태 줄에서 읽어요. 새 값이 없으면 마지막 값을 그대로 둬요.[^usage] 최근 7일 동안 한도가 담긴 상태 줄이 한 번도 저장되지 않았으면 한도 배터리가 보이지 않아요. **Claude**에 마우스를 올리면 까닭이 나와요. 값이 저장되지 않는 때는 이래요.

- `command claude`로 실행했거나 `--settings`를 직접 줘서, cozzle이 상태 줄 명령을 정하지 않았어요.
- Claude Code가 알릴 요금제 한도가 없어요: API 키나 클라우드 제공자 계정, `claude -p`, `rate_limits`를 보내지 않는 판.

모델과 컨텍스트는 세션 기록에서도 읽어요. 그래서 한도가 없어도 나와요. [AI 에이전트](AI-Agents-ko.md#사용량컨텍스트-표시)를 보세요.

### 프로필 이미지가 안 바뀐다

cozzle은 받은 이미지를 그대로 둬요. 이미지가 없다는 답도 하루 동안 기억해요. 그래서 새 사진이 바로 보이지 않아요. 캐시를 지운 뒤 Git 그래프 탭을 새로 여세요.

```sh
rm -r ~/.cache/cozzle/avatars-v2
```

### 브라우저 확장을 설치할 수 없다

설정 → 확장에 "이 운영체제 버전에서는 확장을 쓸 수 없어요"가 보이면, 운영체제가 확장을 돌리지 못하는 거예요. 확장은 macOS 15.4 이상이나 Windows에서 돌아가요. Linux 웹뷰는 확장을 불러오지 못해요. 사용자 스크립트(`.user.js`)는 모든 운영체제에서 쓸 수 있어요.[^extensions]

### 브라우저 로그인을 모두 풀고 싶다

설정 → 브라우저 → **고급** → **사이트 데이터**에서 **지우기…**를 누른 뒤 **모두 지우기**로 확인해요. 모든 사이트의 쿠키와 저장된 데이터가 지워져요.

### 터미널 탭이 한 번에 닫히지 않는다

프로그램이 돌고 있는 터미널 탭은 한 번 더 닫아야 닫혀요. 끄려면 설정 → 터미널 → **실행 중이면 닫기 확인**을 꺼요.

### 저장하지 않은 편집 탭이 안 닫힌다

닫기 전에 먼저 물어요. **저장**을 고르거나, 버리려면 **저장 안 함**을 고르세요. 저장에 실패하면 글이 든 채로 탭이 남아요. 까닭도 보여 줘요.

### Git 그래프에서 체크아웃이 실패한다

커밋하지 않은 변경이 체크아웃과 겹치면 git이 거절해요. 검색 칸 오른쪽에 git 메시지가 그대로 나와요. 변경을 커밋하거나 터미널에서 `git stash`로 치운 뒤 다시 하세요.

### Windows에서 업데이트를 누르면 cozzle이 멈춘다

0.33.0과 그 전 버전에서 생길 수 있어요. cozzle이 설치 방식을 알아내려고 winget을 기다려요. 그런데 winget이 끝나지 않을 때가 있어요. 그다음 버전부터는 winget 없이 알아내요.

1. cozzle을 꺼요. 창이 닫히지 않으면 작업 관리자에서 끝내요.
2. [최신 릴리스](https://github.com/teamBuzzle/cozzle/releases/latest)에서 `cozzle-v<버전>-windows-x86_64.zip`을 내려받아요.
3. zip을 새 폴더에 푼 뒤 그 안의 `cozzle.exe`를 켜요. 설정과 탭은 그대로 남아요.

새 폴더가 필요한 까닭이 있어요. cozzle을 꺼도 예전 `cozzle-cli.exe`가 뒤에서 터미널을 계속 돌려요. Windows는 이렇게 쓰는 중인 폴더의 파일을 바꾸지 못하게 막아요. 예전 폴더는 컴퓨터를 다시 켠 뒤에 지우면 돼요.

### Windows에서 저장한 SSH 로그인이 서버 키 표시 없이 실패한다

Windows 터미널의 `ssh`로는 접속돼요. 그런데 **테스트**를 누르면 지문 카드 없이 "Host key verification failed"나 서버 키를 아직 수락하지 않았다는 글이 나와요. 예전 버전에서, cozzle 폴더 경로에 영문이 아닌 글자가 있으면 생겨요. 한글 사용자 이름이 그런 예예요. Windows의 `ssh`는 그런 경로에 있는 cozzle의 로그인 도우미를 시작하지 못해요.[^ssh-auth]

1. cozzle을 업데이트한 뒤 **테스트**를 다시 눌러요.
2. 그래도 카드가 안 나오면 cozzle을 꺼요. zip을 `C:\cozzle` 같은 폴더에 풀어 그 안의 `cozzle.exe`를 켜요.

`cozzle ssh open --sftp`는 업데이트한 뒤에도 그런 폴더가 필요해요. 다른 폴더에서는 `sftp` 프롬프트가 지문과 비밀번호를 직접 물어요. 그럴 때는 설정의 **SFTP** 버튼을 쓰세요.

### 업데이트 뒤 macOS가 권한이나 키체인을 다시 묻는다

macOS는 개인정보 권한(파일·폴더, 카메라, 마이크 등)과 키체인 접근을 앱의 코드 서명에 묶어요. Developer ID 서명이 없는 빌드(직접 빌드했거나 애드혹 서명한 릴리스)는 업데이트할 때마다 다른 앱으로 보여요. 그래서:

- 허용했던 권한이 빠질 수 있어요. 시스템 설정 → 개인정보 보호 및 보안에서 cozzle을 다시 켜세요.
- 저장한 브라우저 로그인을 처음 채울 때 로그인 키체인 비밀번호를 물어요. 프로젝트 자체 인증서로 서명한 릴리스는 위 권한을 그대로 지켜요. 다만 키체인은 다시 물어요([까닭](Security-and-Privacy-ko.md#macos의-세션-쿠키)). **항상 허용**을 고르면 다음 업데이트까지 묻지 않아요.
- 저장한 SSH 로그인도 물어요. 처음 연결할 때는 두 번까지 물어요. 서버 키도 저장하기 때문이에요. 그다음부터는 한 번이에요. 설정의 **테스트**는 최대 세 번 로그인해요. 그만큼 물을 수 있어요.
- cozzle 터미널 안의 프로그램은 자기 이름이 아니라 터미널 호스트(`cozzle-cli`) 이름으로 권한을 물어요. 터미널 호스트가 셸을 쥔 프로세스이기 때문이에요. 업데이트 전부터 돌던 터미널 호스트는 서명이 옛것이에요. 그래서 시스템 설정에 보이는 새 앱과 권한이 다를 수 있어요. cozzle을 그냥 종료(`⌘Q`)하면 터미널이 닫혀요. 호스트도 끝나요. 다시 켜면 새 호스트가 떠요.

## 알려진 한계

**운영체제**
- Linux와 Windows에서는 브라우저 로그인 정보를 운영체제 비밀번호 저장소가 아니라 마스터 비밀번호로 여는 암호화한 보관함에 둬요. [보안과 개인정보](Security-and-Privacy-ko.md#linux와-windows의-로그인-정보)를 보세요.
- Windows에서는 브라우저 탭의 첫 페이지에서 **뒤로**를 누르면 빈 페이지가 보여요.
- cozzle을 다시 켠 뒤에는 SSH 별칭으로 연 폴더의 패널이, 지운 저장 로그인의 열려 있는 연결을 계속 쓸 수 있어요.
- Windows에서는 짧은 알림이나 요청 카드가 떠 있는 동안 웹 페이지와 동영상이 숨어요. 업데이트 카드는 왼쪽 사이드바 아래쪽에 나와요. 이 카드는 사이드바가 닫혀 있거나 처음 너비보다 좁을 때만 페이지를 숨겨요. 도움말 풍선은 페이지와 겹치는 곳에서 가려질 수 있어요.
- Windows에서 브라우저 탭 자리가 하얗게 남아 있으면 cozzle을 업데이트하세요. v0.30.0에 있던 문제예요.
- Linux에서 페이지를 떠날지 묻는 창(`beforeunload`)은 웹뷰 엔진의 대화상자예요. `alert`·`confirm`·`prompt`는 모든 운영체제에서 cozzle 카드로 떠요.
- 브라우저 확장은 macOS 15.4 이상이나 Windows에서 돌아가요. Linux 웹뷰는 확장을 불러오지 못해요.
- 정보 창(cozzle에 관하여)과 메뉴 막대는 macOS에만 있어요.
- 매일 쓰는 곳은 macOS뿐이에요. Linux·Windows는 `main`에 올라오는 커밋과 풀 리퀘스트마다, 그리고 매주 빌드해 테스트해요. 모든 차이는 [지원 플랫폼](Platform-Support-ko.md)에 있어요.
- Linux에서 브라우저 탭이 비거나 꺼지면 설정 → 브라우저 → 고급 → **안전한 렌더링**을 **켜기**로 바꾼 뒤 cozzle을 다시 켜요. [브라우저](Browser-ko.md#linux-렌더링)를 보세요.

**화면과 탭**
- 탭은 같은 워크스페이스 안에서만 끌어 옮길 수 있어요.
- 편집 탭은 복제되지 않아요.
- 파일 트리는 한 번에 2,000줄까지 펼쳐요.
- 브라우저는 `http`·`https` 주소와 사용자나 에이전트가 연 로컬 파일을 열어요. 새 창을 여는 링크는 새 브라우저 탭으로 열려요(설정에서 기본 브라우저로 바꿀 수 있음). 로그인 팝업은 연 페이지 위에 떠요. 결과는 그 페이지에 돌려줘요. [브라우저](Browser-ko.md#팝업)를 보세요.

**Git**
- Git 그래프는 최근 커밋 1,000개까지 보여요. 줄기 8개를 넘으면 그림을 잘라요.
- 커밋은 항상 모든 변경을 올려요(`git add --all`). 일부만 커밋하려면 터미널을 쓰세요.
- 프로필 이미지는 작성자 한 명씩 차례로 받아요. 작성자가 아주 많은 저장소에서는 다 나오기까지 시간이 걸려요.

**편집기**
- 20MB까지는 편집할 수 있어요. 50MB까지는 읽기 전용으로 열려요. 그보다 큰 파일과 UTF-8이 아닌 파일은 열지 않아요.
- 밖에서 바뀐 파일을 열린 탭에 자동으로 다시 읽어 오지 않아요.

**에이전트**
- Claude의 남은 컨텍스트는 어림값이에요. 창 크기를 200K로 봐요. 모델 이름에 `[1m]`이 있거나 200K를 넘으면 1M으로 봐요.
- 검색 결과는 500줄, 알림은 100건, 세션 목록은 50개까지예요.
- 세션 파일·훅 기록·`--resume` 없이 띄운 Claude Code 탭이 Claude Code 안에서 옛 세션을 이어 열면 서브에이전트가 보이지 않아요. 그 세션과 프로세스를 잇는 기록이 디스크에 없기 때문이에요.

## 그 밖의 질문

### 데이터가 나가는 곳

계정·서버·텔레메트리가 없어요. 밖으로 나가는 요청은 [보안과 개인정보](Security-and-Privacy-ko.md#밖으로-나가는-네트워크-요청)에 모두 적었어요.

### PR을 보내도 되나요?

네, 누구나 PR을 열 수 있어요.[^close-prs] 큰 변경은 먼저 [이슈](Feedback-and-Issues-ko.md)로 방향을 맞춰 주세요. 팀원이 외부 PR을 모두 검토해요. 합치는 것은 팀원만 할 수 있어요.

[^extensions]: [src/extensions.rs](../../src/extensions.rs)
[^close-prs]: [CONTRIBUTING.md](https://github.com/teamBuzzle/cozzle/blob/main/CONTRIBUTING.md): the Pull requests section lists the requirements and the review steps.
[^usage]: [src/usage.rs](../../src/usage.rs)
[^ssh-auth]: [src/ssh_auth.rs](../../src/ssh_auth.rs)
