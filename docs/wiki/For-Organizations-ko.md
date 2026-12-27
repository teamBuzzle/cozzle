---
type: Policy
title: "조직에서 쓰기"
description: "관리 정책(macOS 프로필, Windows 레지스트리, Linux 파일), 로컬 감사 기록과 형식, 프록시와 회사 루트 인증서."
tags: [enterprise, policy, audit, proxy, security]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T09:00:00Z" }
sources:
  - id: policy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/policy.rs
    title: "src/policy.rs"
  - id: audit
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/audit.rs
    title: "src/audit.rs"
  - id: proxy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/proxy.rs
    title: "src/proxy.rs"
  - id: settings
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/settings.rs
    title: "src/settings.rs"
  - id: pty-client
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/pty_client.rs
    title: "src/pty_client.rs"
  - id: info-plist
    resource: https://github.com/teamBuzzle/cozzle/blob/main/assets/macos/Info.plist
    title: "assets/macos/Info.plist"
---

[English](For-Organizations.md) | 한국어

# 조직에서 쓰기

여러 컴퓨터에 cozzle을 배포하는 IT·보안 담당자를 위한 페이지예요. 관리 정책으로 설정을 고정하는 법, 로컬 감사 기록을 모으는 법, 프록시와 회사 루트 인증서 환경에서 cozzle이 어떻게 동작하는지 다뤄요.

예: macOS 구성 프로필로 모든 사람의 자동 업데이트와 저장된 로그인을 끄고([아래](#macos-구성-프로필)), 한 컴퓨터에서 확인해요.

```sh
cozzle settings --scope policy
```

## 관리 정책

정책은 IT가 정해요. cozzle은 정책을 읽기만 해요. 사용자는 덮어쓸 수 없어요.[^policy]

- 우선순위: **정책 > 프로젝트 설정 > 사용자 설정**.
- 설정 화면에서 정책이 정한 줄에는 정해진 값과 **조직에서 관리함**이 보여요. 그 줄은 바꿀 수 없어요. 정책이 확장이나 저장된 로그인을 끄면 그 패널에도 같은 표시가 나와요.
- `cozzle settings`(범위 없이)는 실제 값을 보여요. 끝의 `managed`에는 정책이 정한 키가 나와요. `cozzle settings --scope policy`는 정책만 보여요.
- 앱을 켤 때와 창이 다시 활성화될 때마다 정책을 읽어요. 정책이 바뀌어도 다시 켤 필요가 없어요. 다만 브라우저 확장은 cozzle을 켤 때 올려요. 확장 정책이 바뀌면 다시 켜야 해요.
- 모든 키는 선택이에요. 모르는 키와 잘못된 값은 무시해요. 무시한 것은 로그에 남겨요. `bypassRemovals`만 달라요. 값이 잘못되면 가장 엄격한 단계인 `"ask"`로 봐요.

### 키

| 키 | 형식 | 효과 |
|---|---|---|
| `bypassPermissions` | `false` | **권한 확인 없이 실행**과 **권한 확인 없이 도는 에이전트는 바로 허용**을 끈 채로 고정해요. |
| `bypassRemovals` | `"ask"`, `"basic"`, `"wider"` | 권한 확인 없이 도는 에이전트의 [작업 폴더 안 삭제](AI-Agents-ko.md#작업-폴더-안-삭제)에서 고를 수 있는 가장 넓은 단계. `"ask"`는 **항상 묻기**로 고정해요. 그 줄을 잠가요. `"basic"`은 **더 많은 명령 허용**을 막아요. `"wider"`는 제한이 없어요. `bypassPermissions`가 `false`면 이 값과 상관없이 삭제할 때마다 물어요. |
| `allowedAgents` | 에이전트 id 목록 | 이 에이전트만 연동해요. cozzle 안내, 권한 확인 생략 옵션, 실행 환경 변수를 이들에게만 붙여요. 나머지는 입력한 그대로 돌아가요. id: `claude`, `codex`, `gemini`, `copilot`, `qwen`, `goose`, `amp`, `cursor-agent`, `kiro-cli`, `aider`, `crush`, `opencode`([src/agent_cli.rs](../../src/agent_cli.rs)의 `id`). |
| `extensions` | `false` | 브라우저 확장을 올리지 않아요. 설치도 막아요. 실행 중에 끄면 그 뒤에 여는 브라우저 탭부터 적용돼요. 이미 열린 탭은 cozzle을 다시 켜야 확장이 내려가요. |
| `userScripts` | `false` | 사용자 스크립트를 돌리지 않아요. 설치도 막아요. |
| `savedLogins` | `false` | 저장된 로그인을 숨겨요. 새로 더할 수 없어요. 사용자도 에이전트도 채울 수 없어요. 브라우저와 SSH 로그인에 모두 적용돼요. 목록 파일과 키체인 항목은 디스크에 그대로 둬요. |
| `updateCheck` | `false` | 자동·수동 업데이트 확인을 모두 막아요. **업데이트 확인…**은 조직에서 껐다고 알려요. |
| `updateHour` | `0`~`23` | 자동 업데이트 확인을 컴퓨터 현지 시각으로 이 시(hour)에 하루 한 번 해요. 이 키가 없으면 켤 때와 6시간마다 해요. cozzle이 켜져 있을 때만 확인해요. 설정의 그 줄을 잠가요. **업데이트 확인…**은 언제든 돼요. |
| `fanOut` | 숫자 | **여러 에이전트로 시도…** 한 번에 띄울 수 있는 에이전트 수(최대 4). `0`이면 꺼요. 에이전트 없는 worktree는 그대로 돼요. |
| `editorAgentActions` | `false` | 파일 편집기의 **에이전트로 고치기**와 **에이전트에게 묻기**, 변경 사항 패널에서 변경 댓글 보내기, 실패한 검사·리뷰 댓글을 에이전트에 보내기를 꺼요. |
| `remoteWorkspaces` | `false` | **원격 폴더 열기…**를 꺼요. 복원되거나 이미 열린 원격 워크스페이스도 연결하지 않아요. 그 줄에 **조직에서 끈 기능이에요**가 나와요. |
| `designMode` | `false` | 브라우저 도구 막대의 **디자인 모드**와 `cozzle browser design on`을 꺼요. 정책이 오기 전에 고른 요소도 보내지 않아요. |
| `agentTabInput` | `false` | 에이전트가 자기가 만들지 않은 터미널 탭에 입력하지 못해요(`cozzle tab run`, `send`, `clear`). 요청 카드 없이 명령이 실패해요. 자기가 만든 탭은 그대로 써요. 에이전트가 도는 자기 탭에는 입력하지 못해요. [다른 탭에 입력하기](Cozzle-CLI-ko.md#다른-탭에-입력하기)를 보세요. |
| `chromiumEngine` | `false` | 브라우저 탭이 시스템 웹뷰만 써요. [Chromium 엔진](Browser-ko.md#chromium-탭-선택)을 고르거나 내려받거나 쓸 수 없어요. 설정의 그 줄을 잠가요. 정책이 오기 전에 켜 둔 사람은 다음에 켤 때 엔진이 꺼져요. 그다음 켤 때 앱에서 빠져요. |
| `agentContainers` | `"off"` 또는 `"required"` | [컨테이너 안의 에이전트](Agent-Containers-ko.md): `"off"`는 **컨테이너에서 새 에이전트**를 꺼요. `"required"`는 worktree 에이전트를 컨테이너에서 띄워요. cozzle이 띄우는 에이전트(셸이 zsh나 bash인 cozzle 터미널의 `claude`, `codex` 등 에이전트 명령)는 호스트에서 돌지 않게 거절해요. 막지 않는 명령도 있어요: `command claude`처럼 다른 길로 부른 명령, 두 번째 이름인 `agent`(Cursor CLI)·`kiro`(Kiro CLI), fish 같은 다른 셸의 명령, sh의 `cursor-agent`·`kiro-cli`. |
| `computerUse` | `"off"`, `"ask"`, `"bypass"` | [컴퓨터 제어](Computer-Use-ko.md)에서 고를 수 있는 가장 높은 값이에요. `"off"`는 금지해요. `"ask"`는 **켬, 허락 없이**를 숨겨요. 다른 값은 모두 `"off"`로 읽어요. 이 키로 기능을 켤 수는 없어요. |
| `agentLoginConfirm` | `true` | **에이전트가 로그인 정보를 쓸 때 묻기**를 켠 채로 고정해요. 설정의 그 줄을 잠가요. |
| `loginVaultLock` | `"15m"`, `"1h"`, `"4h"`, `"quit"` | Linux·Windows: **로그인 정보 보관함 자동 잠금**에서 고를 수 있는 가장 긴 시간. `"15m"`이면 15분으로 고정해요. |
| `auditLog` | `true` 또는 `false` | [감사 기록](#감사-기록)을 켜거나 끈 채로 고정해요. |
| `auditLogPath` | 절대 경로 | 감사 기록을 쓸 파일. |

스위치는 더 엄격한 값만 받아요. 정책의 `"updateCheck": true`와 `"agentLoginConfirm": false`는 무시해요. `updateHour`는 스위치가 아니에요. 자동 확인 시각만 옮겨요.

`"computerUse": "off"`를 권해요. 필요한 사람이 있으면 `"ask"`로 두세요. `"bypass"`이거나 키가 없으면 사용자가 에이전트에게 허락 없이 앱을 맡길 수 있어요.

업데이트 채널이나 버전 고정은 정책 키가 아니에요. 버전을 관리하려면 `updateCheck`를 `false`로 둔 뒤 원하는 버전을 소프트웨어 배포 도구로 까세요. 선택형 Chromium 엔진 내려받기는 `updateCheck`가 아니라 `chromiumEngine`으로 막아요.

### macOS 구성 프로필

cozzle은 번들 id `tools.buzzle.cozzle`의 관리 환경설정을 CFPreferences로 읽어요. macOS가 강제(forced)라고 알려 주는 키만 써요. 누군가 `defaults write`로 쓴 값은 무시해요. 기기 관리 서비스의 구성 프로필(도메인 `tools.buzzle.cozzle` 사용자 지정 설정)로 내려 주거나, 시험할 때는 아래 프로필을 직접 설치하세요.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>PayloadDisplayName</key><string>cozzle policy</string>
  <key>PayloadIdentifier</key><string>com.example.cozzle.policy</string>
  <key>PayloadType</key><string>Configuration</string>
  <key>PayloadScope</key><string>System</string>
  <key>PayloadUUID</key><string>6F1E8C52-3D0B-4B1C-9C2A-1A2B3C4D5E01</string>
  <key>PayloadVersion</key><integer>1</integer>
  <key>PayloadContent</key>
  <array>
    <dict>
      <key>PayloadType</key><string>tools.buzzle.cozzle</string>
      <key>PayloadIdentifier</key><string>com.example.cozzle.policy.settings</string>
      <key>PayloadUUID</key><string>6F1E8C52-3D0B-4B1C-9C2A-1A2B3C4D5E02</string>
      <key>PayloadVersion</key><integer>1</integer>
      <key>bypassPermissions</key><false/>
      <key>bypassRemovals</key><string>ask</string>
      <key>allowedAgents</key>
      <array><string>claude</string><string>codex</string></array>
      <key>extensions</key><false/>
      <key>userScripts</key><false/>
      <key>savedLogins</key><false/>
      <key>updateCheck</key><false/>
      <key>fanOut</key><integer>2</integer>
      <key>editorAgentActions</key><false/>
      <key>computerUse</key><string>off</string>
      <key>auditLog</key><true/>
      <key>auditLogPath</key><string>/Users/Shared/cozzle-audit/audit.jsonl</string>
    </dict>
  </array>
</dict>
</plist>
```

식별자와 UUID는 조직의 것으로 바꾸세요. 값은 `/Library/Managed Preferences/`에 들어가요. `defaults read "/Library/Managed Preferences/tools.buzzle.cozzle"`로 볼 수 있어요.

### Windows 레지스트리

cozzle은 `HKLM\Software\Policies\Buzzle\cozzle`을 `reg query`로 읽어요. 그룹 정책 기본 설정이나 기기 관리 서비스로 정하세요.

| 값 | 형식 |
|---|---|
| `bypassPermissions`, `extensions`, `userScripts`, `savedLogins`, `updateCheck`, `editorAgentActions`, `remoteWorkspaces`, `designMode`, `agentTabInput`, `chromiumEngine`, `agentLoginConfirm`, `auditLog` | `REG_DWORD`(`0` 끔, `1` 켬) |
| `fanOut`, `updateHour` | `REG_DWORD` |
| `allowedAgents` | `REG_MULTI_SZ`, 또는 쉼표로 나눈 `REG_SZ` |
| `auditLogPath`, `agentContainers`, `bypassRemovals`, `loginVaultLock`, `computerUse` | `REG_SZ` |

```reg
Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\Software\Policies\Buzzle\cozzle]
"bypassPermissions"=dword:00000000
"bypassRemovals"="ask"
"updateCheck"=dword:00000000
"savedLogins"=dword:00000000
"fanOut"=dword:00000002
"allowedAgents"="claude,codex"
"computerUse"="off"
"auditLog"=dword:00000001
"auditLogPath"="C:\\ProgramData\\cozzle\\audit.jsonl"
```

### Linux 정책 파일

cozzle은 `/etc/cozzle/policy.json`을 읽어요. 파일과 `/etc/cozzle` 폴더가 모두 root 소유여야 해요. 그룹과 다른 사용자는 쓸 수 없어야 해요. 아니면 파일을 무시해요. 까닭은 로그에 남겨요.

```sh
sudo mkdir -p /etc/cozzle
sudo tee /etc/cozzle/policy.json >/dev/null <<'EOF'
{
  "bypassPermissions": false,
  "bypassRemovals": "ask",
  "allowedAgents": ["claude", "codex"],
  "updateCheck": false,
  "fanOut": 2,
  "computerUse": "off",
  "auditLog": true,
  "auditLogPath": "/var/log/cozzle/audit.jsonl"
}
EOF
sudo chown -R root:root /etc/cozzle
sudo chmod 755 /etc/cozzle && sudo chmod 644 /etc/cozzle/policy.json
```

감사 기록 폴더는 cozzle을 쓰는 사용자가 쓸 수 있어야 해요.

## 감사 기록

감사 기록은 에이전트가 cozzle에서 한 일을 이 컴퓨터에만 남겨요. 기본은 꺼짐이에요. 설정 → 에이전트 → **감사 기록**(`"auditLog": true`)으로 켜거나 `auditLog` 정책으로 고정하세요.[^audit]

- 파일: `~/.config/cozzle/audit.jsonl`, 또는 `auditLogPath`(정책이 먼저, 그다음 사용자 설정). 폴더는 0700, 파일은 0600으로 만들어요. 파일 자리에 있는 링크는 따라가지 않아요.
- 돌려쓰기: 파일이 10 MB를 넘게 되면 `audit.jsonl.1`이 돼요. 예전 파일은 `.5`까지 밀려요. 가장 오래된 것은 지워요.
- 어디로도 보내지 않아요. 로그 수집 도구로 파일을 가져가세요.

### 이벤트 형식

한 줄에 JSON 객체 하나예요.

```json
{"ts":"2026-12-03T09:15:02.123Z","workspace":"/Users/me/src/app","tab":12,"actor":{"kind":"agent","agent":"claude"},"event":"cli","detail":{"args":["browser","fill","e12","redacted"]}}
```

| 칸 | 뜻 |
|---|---|
| `ts` | UTC 시각, 밀리초까지 RFC 3339 |
| `workspace` | 워크스페이스 루트 폴더, 없으면 `null` |
| `tab` | cozzle 탭 id, 없으면 `null` |
| `actor` | `{"kind":"user"}` 또는 `{"kind":"agent","agent":"<id>"}`(명령을 보낸 터미널 앞에서 도는 에이전트). 어느 탭인지 증명하지 못한 명령은 `{"kind":"unknown"}` |
| `event` | 아래 이벤트 중 하나 |
| `detail` | 이벤트별 칸 |

| `event` | `detail` | 언제 |
|---|---|---|
| `cli` | `args`: 명령 낱말(가림 처리) | 앱으로 온 모든 `cozzle` 명령(권한 훅은 대신 `permission.answer`로 남김) |
| `browser.navigate` | `url` | 에이전트가 주소를 엶(`cozzle browser open`, 터미널 프로그램이 연 링크) |
| `permission.answer` | `tool`, `answer`(`allow`, `allow_confirm_edits`, `allow_session`, `deny`, `pick`, `allowed_by_mode`), `agent`(서브 에이전트 종류 또는 `null`) | 권한·질문 카드에 답함. 권한 확인 없이 도는 에이전트의 요청을 cozzle이 바로 허용하면 `allowed_by_mode`. 계획(`tool`이 `ExitPlanMode`)의 `allow`는 Claude Code가 알아서 진행한다는 뜻. 모드는 자동 모드, 권한 확인 없음, 수정 자동 승인 가운데 하나. `allow_confirm_edits`는 수정할 때마다 묻는다는 뜻 |
| `cli.approval` | `what`(명령과 설정·대상), `decision`(`allowed_once`, `denied`, `unanswered`) | 보호를 약하게 하는 설정 변경처럼 `cozzle` 명령이 요청 카드에서 답을 기다림 |
| `cli.git` | `command`(예: `git push`) | 허용한 `cozzle git` 명령이 실행됨 |
| `cli.action` | `action` | 명령이 앱 동작을 실행함(`cozzle action run`) |
| `tab.input` | `target`(탭 id), `kind`(`text`, `keys`, `clear`), `decision`(`own`, `spawned`, `granted`, `allowed_once`, `allowed_tab`, `denied`, `policy`) | 에이전트가 터미널 탭에 입력함(`cozzle tab run`, `send`, `clear`). 입력한 글은 남기지 않음 |
| `computer.setting` | `mode`(`off`, `ask`, `bypass`) | 설정에서 컴퓨터 제어 값을 고름 |
| `computer.use` | `app`(번들 id, 거절이면 `null`), `level`(`see`, `control`), `decision`(`allowed`, `allowed_without_asking`, `refused`) | 에이전트가 `cozzle computer use`로 앱을 요청함 |
| `computer.act` | `app`, `what`(예: `click`), `ok` | 에이전트가 허락받은 앱을 보거나 씀. 글과 버튼 이름은 남기지 않음 |
| `computer.end` | 없음 | 허락이 끝남 |
| `mark.ask`, `mark.end` | `mark`, `result`(예: `answered`, `removed`) | 표시가 질문함, 그리고 그 결과. 질문과 답은 남기지 않음 |
| `login.fill` | `site`(origin), `account` | 사용자나 에이전트가 저장된 로그인을 채움 |
| `ssh.sign_in` | `login`(이름), `destination`(`user@host:port`), `agent`(에이전트가 열면 `true`) | 터미널, SFTP 연결, 테스트가 저장한 비밀값으로 로그인함. Windows에서 원격 폴더의 백그라운드 로그인은 하나씩 남기지 않음 |
| `ssh.files` | `what`(`ls`, `get`, `put`), `login`, `destination`, `remote`·`local` 경로, `existing`(`replace`, `keep-both`, `none`), `decision`(`allowed_once`, `denied`, `unanswered`) | 에이전트가 `cozzle ssh`로 파일 목록이나 복사를 요청함 |
| `fanout.start` | `agents`, `started` | **여러 에이전트로 시도…** 또는 `cozzle worktree new --agent` |
| `editor.agent` | `action`(`fix`, `ask`), `agent`, `route`(`session`, `one-shot`), `file`, `lines` | **에이전트로 고치기**·**에이전트에게 묻기**가 코드를 보냄 |
| `diff.comments` | `file`, `comments`(개수), `route`(`session`) | 변경 댓글을 에이전트 탭으로 보냄 |
| `mark.ask`, `mark.end` | `mark`(번호), `result`(`answered`, `cancelled`, `removed`, `left`, `cleared`, `timeout`) | 에이전트가 페이지에 그린 표시에서 물음. 그 질문이 끝남. 질문과 답은 남기지 않음 |
| `github.send` | `what`(`checks` 또는 `review`), `route`(`session`) | 실패한 검사나 리뷰 댓글을 에이전트 탭으로 보냄 |
| `github.create` | `draft`, `issue` | **PR 만들기** 또는 `cozzle pr create` |
| `github.merge` | `pr` | 변경 사항 패널이나 `cozzle pr merge`로 풀 리퀘스트를 병합함 |
| `issue.start` | `issue`, `agent` | 이슈에서 에이전트를 시작함 |
| `worktree.merge` | `branch`, `closedOthers`(나머지를 닫았을 때) | worktree를 병합함 |

### 절대 남기지 않는 것

- 비밀번호, 일회용 코드, 2단계 인증 비밀값. 저장된 로그인 이벤트에는 사이트와 계정만 남아요.
- 입력하거나 채운 글: `browser fill`·`browser type`의 글, `browser eval` 스크립트, `browser call` 인자, `tab send`·`tab run`의 글, `--text`·`--prompt`·`--run`과 이름에 password·secret·token·key가 든 옵션의 값. 모두 `"redacted"`로 바꿔요.
- 주소의 사용자 정보, 쿼리, 조각(`https://host/path`만 남김).
- 코드, 질문, 프롬프트, 권한 요청의 명령 줄.

## 프록시와 회사 루트 인증서

### 터미널

터미널은 앱의 환경을 그대로 받아요. `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`, `ALL_PROXY`(소문자 포함)와 `SSL_CERT_FILE`, `NODE_EXTRA_CA_CERTS`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`도 그대로예요. 로그인 셸은 셸 시작 파일도 읽어요. 거기 둔 값도 보통의 터미널처럼 적용돼요.[^pty-client]

### 앱이 직접 보내는 요청

cozzle이 스스로 보내는 요청은 업데이트 확인과 아바타, 그리고 사용자가 켠 경우의 선택형 Chromium 엔진 내려받기뿐이에요. 모두 `curl`을 써요([보안과 개인정보](Security-and-Privacy-ko.md#밖으로-나가는-네트워크-요청) 참고).[^proxy]

- `HTTPS_PROXY`나 `ALL_PROXY`가 있으면 `curl`이 그것(과 `NO_PROXY`)을 써요.
- 이 값 없이 Dock에서 앱을 열었으면, 실행마다 한 번 macOS 시스템 프록시(`scutil --proxy`)를 읽어 HTTPS 프록시(없으면 SOCKS 프록시)를 `--proxy`로, 예외 목록을 `--noproxy`로 넘겨요. 프록시 자동 구성(PAC) 파일은 해석하지 않아요. HTTPS 프록시도 함께 정하세요.
- 인증서를 확인하는 곳은 운영체제마다 달라요.

| 운영체제 | `curl`이 쓰는 인증서 |
|---|---|
| macOS(`/usr/bin/curl`) | 시스템 신뢰 저장소. 시스템 키체인에 설치한(예: 구성 프로필로) 회사 루트 인증서를 믿어요 |
| Windows(`curl.exe`) | Windows 인증서 저장소 |
| Linux(`curl`) | 배포판 CA 묶음. `CURL_CA_BUNDLE`·`SSL_CERT_FILE`이 있으면 그것 |

### 브라우저 탭

브라우저 탭은 시스템 웹 뷰를 써요. 그래서 운영체제의 프록시 설정(PAC 포함)과 인증서 저장소를 따라요. 환경 변수는 보지 않아요.

[^policy]: [src/policy.rs](../../src/policy.rs), [src/settings.rs](../../src/settings.rs)
[^audit]: [src/audit.rs](../../src/audit.rs)
[^proxy]: [src/proxy.rs](../../src/proxy.rs)
[^pty-client]: [src/pty_client.rs](../../src/pty_client.rs)
