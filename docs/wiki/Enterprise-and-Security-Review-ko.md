---
type: Policy
title: "기업 보안 검토"
description: "회사 보안 설문에 답할 내용을 한 페이지에 모았어요. cozzle이 보내는 데이터와 저장하는 데이터, 관리자 제어, 공급망 증거와 다운로드 확인 방법, 취약점 대응, 라이선스, 알려진 한계를 다뤄요."
tags: [security, privacy, enterprise, supply-chain, license]
generated: { by: "claude-code/claude-sonnet-5-5", at: "2026-12-07T12:00:00Z" }
sources:
  - id: update
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/update.rs
    title: "src/update.rs"
  - id: avatar
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/avatar.rs
    title: "src/avatar.rs"
  - id: crash
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/crash.rs
    title: "src/crash.rs"
  - id: policy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/policy.rs
    title: "src/policy.rs"
  - id: github
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github.rs
    title: "src/github.rs"
  - id: remote
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/remote.rs
    title: "src/remote.rs"
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: security-policy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/SECURITY.md
    title: "SECURITY.md"
  - id: deny
    resource: https://github.com/teamBuzzle/cozzle/blob/main/deny.toml
    title: "deny.toml"
  - id: readme
    resource: https://github.com/teamBuzzle/cozzle/blob/main/README.md
    title: "README.md"
---

[English](Enterprise-and-Security-Review.md) | 한국어

# 기업 보안 검토

cozzle의 보안·구매 설문을 채워야 하는 검토 담당자를 위한 페이지예요. 자주 나오는 질문의 답을 모았어요. 자세한 내용은 연결한 페이지에 있어요. 모든 문장은 `main`의 코드와 워크플로로 확인했어요.

다운로드는 명령 두 개로 확인해요(자세한 방법은 [아래](#다운로드-확인)).

```sh
gh attestation verify cozzle-v0.21.0-macos-universal.zip -R teamBuzzle/cozzle
openssl pkeyutl -verify -pubin -inkey update-key.pem -rawin -in SHA256SUMS.txt -sigfile SHA256SUMS.txt.sig
```

## cozzle이 무엇인가

cozzle은 사용자의 컴퓨터에서 돌아가요. 계정도, 자체 클라우드 서비스도, 텔레메트리(사용 데이터 수집)도 없어요.[^readme] 소스는 MIT 라이선스로 공개되어 있어요.

## 컴퓨터 밖으로 나가는 데이터

cozzle 자체 코드가 네트워크 요청을 보내는 길은 `curl`(업데이트 확인, 업데이트 다운로드, 아바타), 사용자의 `gh`·`glab`·`tea` 명령(풀 리퀘스트와 이슈), `git`과 `ssh`(Git 원격, 원격 폴더)뿐이에요. HTTP 라이브러리를 직접 호출하지 않아요.[^update][^avatar][^github][^remote]

| 기능 | 호스트 | 보내는 것 | 끄는 방법 |
|---|---|---|---|
| 업데이트 확인: 켠 뒤 10초, 6시간마다, **업데이트 확인…** 선택 시 | `api.github.com` (`/repos/teamBuzzle/cozzle/releases/latest`) | 사용자 정보 없음. 로그인 없이 `User-Agent: cozzle/<버전>` 헤더만 | `updateCheck` 설정 또는 `updateCheck` 정책 |
| 업데이트 다운로드(사용자가 **지금 업데이트** 클릭) | `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com` | 없음 | `updateCheck` 정책 |
| 소스 빌드의 업데이트(사용자가 **설치** 클릭) | `raw.githubusercontent.com`, 이어서 위 호스트 | 없음 | `updateCheck` 정책 |
| Git 그래프의 아바타 | `www.gravatar.com` | 커밋 작성자 이메일의 MD5 해시 | 설정 없음. Git 그래프 탭이 요청함 |
| GitHub 작성자의 아바타 | `avatars.githubusercontent.com`, `github.com`, `api.github.com` | 저장소 이름과 커밋 해시. 이메일은 보내지 않음. `gh`에 로그인되어 있으면 cozzle이 먼저 `gh`에 맡김(요청에 사용자의 `gh` 로그인이 쓰임). 아니면 `curl`이 로그인 없이 보냄 | 설정 없음 |
| 풀 리퀘스트, 이슈, 체크 | 저장소 원격의 호스트(`gh`·`glab`·`tea` 경유) | 그 명령이 보내는 것, 사용자 본인 로그인으로 | 사용자가 해당 패널을 열 때만 사용 |
| 원격 폴더 | 사용자가 지정한 호스트(시스템 `ssh` 경유) | `ssh`가 보내는 것 | `remoteWorkspaces` 정책 |
| 브라우저 탭 | 사용자가 여는 사이트. 주소가 아닌 글은 고른 검색엔진(기본 Google)으로 | 웹 페이지가 보통 받는 것 | 어떤 페이지를 열지는 사용자가 정함 |
| 에이전트 CLI(Claude Code, Codex 등) | 각자의 서비스 | cozzle은 이 통신을 중계하거나 읽지 않음 | `allowedAgents` 정책은 cozzle이 연동할 에이전트를 제한할 뿐 프로그램 실행을 막지는 않음 |

cozzle이 절대 보내지 않는 것:

- 텔레메트리나 사용 통계. `src/`와 `Cargo.toml`을 찾아봐도 분석·텔레메트리 코드가 없어요.
- 충돌 보고서. 패닉이나 멈춤이 생기면 로컬 폴더에 텍스트 파일만 써요(macOS `~/Library/Logs/cozzle`, Windows `%LOCALAPPDATA%\Cozzle\Logs`, Linux `$XDG_STATE_HOME/cozzle/logs`). 최신 20개를 남겨요. 이슈에 첨부할지는 사용자가 정해요.[^crash]
- Claude Code나 Codex의 로그인 토큰. cozzle은 읽지도 저장하지도 않아요.

모든 요청은 `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`를 따라요. [조직에서 쓰기](For-Organizations-ko.md#프록시와-회사-루트-인증서)를 보세요. 정확한 주소가 담긴 전체 목록은 [보안과 개인정보](Security-and-Privacy-ko.md#밖으로-나가는-네트워크-요청)에 있어요.

## 컴퓨터에 남는 데이터

- 설정, 세션 상태, 로그, 캐시는 사용자 홈 폴더 아래의 일반 파일이에요. 파일별 표는 [보안과 개인정보](Security-and-Privacy-ko.md#디스크에-남는-것)에 있어요.
- 저장된 브라우저 로그인: macOS에서는 비밀번호와 2단계 인증 비밀이 cozzle 자신의 항목(서비스 이름 `Cozzle Browser Login`)으로 키체인에 있어요. Linux와 Windows에서는 `~/.config/cozzle/logins.vault`에 있어요. 마스터 비밀번호에서 Argon2id로 만든 키와 ChaCha20-Poly1305로 암호화해요. cozzle은 저장한 비밀번호를 에이전트에게 주지 않아요.
- 저장한 SSH 로그인: 같은 저장소를 써요. 키체인 서비스 이름은 `Cozzle SSH Login`이에요. 서버가 내가 허용한 호스트 키를 보인 뒤에만 시스템 `ssh`에 비밀값을 건네요([자세히](Security-and-Privacy-ko.md#저장한-ssh-로그인)).
- 브라우저 쿠키와 사이트 데이터는 다른 브라우저처럼 운영체제의 웹 뷰 저장소에 남아요. cozzle이 직접 저장하는 것은 다시 켜도 로그인이 남게 하는 세션 쿠키뿐이에요. macOS는 암호화 없이 권한 600 파일에, Windows는 DPAPI로, Linux는 사용자 키링의 키로 암호화해 둬요. 사용자 계정으로 도는 프로그램은 읽을 수 있어요([자세히](Security-and-Privacy-ko.md#세션-쿠키)). 모두 사용자가 설정에서 지울 수 있어요.
- 에이전트 동작의 로컬 감사 기록(기본 꺼짐)은 정책으로 강제로 켤 수 있어요. 어디로도 보내지 않아요. [조직에서 쓰기](For-Organizations-ko.md#감사-기록)를 보세요.

## 프로세스 구조와 신뢰 경계

- 앱 프로세스 하나(창과 브라우저 웹 뷰), 재시작해도 터미널이 살아 있도록 터미널을 쥔 `cozzle-cli pty-host` 프로세스 하나, 터미널 안에서 도는 프로그램들.
- 앱은 `127.0.0.1`에서만 들어요. 모든 요청에는 cozzle 터미널만 받는 무작위 48자 토큰이 필요해요. cozzle 터미널 안의 모든 프로그램이 이 토큰을 물려받아요. 그래서 그런 프로그램은 앱을 조작할 수 있어요.
- 에이전트는 사용자 본인의 권한으로 돌아가요. 웹 페이지, 파일, 다른 에이전트의 글은 데이터로 넘겨요. 이것은 에이전트가 따르는 규칙이에요. cozzle이 강제로 막는 것은 아니에요. 에이전트는 워크스페이스 폴더만 보이는 컨테이너에서 돌릴 수 있어요.
- 휴대폰 원격 조작, 중계 서버, `127.0.0.1` 밖의 열린 포트가 없어요.

각 보호의 한계와 자세한 내용은 [보안과 개인정보](Security-and-Privacy-ko.md)와 [컨테이너 안의 에이전트](Agent-Containers-ko.md)에 있어요.

## 관리자 제어

관리 정책은 IT가 정해요. 사용자는 바꿀 수 없어요.[^policy]

- macOS: 도메인 `tools.buzzle.cozzle`의 구성 프로필(MDM으로 배포)
- Windows: 레지스트리 키 `HKLM\Software\Policies\Buzzle\cozzle`
- Linux: `/etc/cozzle/policy.json`(root 소유일 때만. 다른 사용자가 쓸 수 있으면 읽지 않아요)

| 정책 키 | 하는 일 |
|---|---|
| `updateCheck` | 자동·수동 업데이트 확인을 꺼요. 버전은 자체 도구로 배포해요 |
| `updateHour` | 자동 업데이트 확인을 하루 중 한 시(`0`~`23`, 현지 시각)로 옮겨요 |
| `bypassPermissions` | **권한 확인 없이 실행**과 **권한 확인 없이 도는 에이전트는 바로 허용**을 강제로 꺼요 |
| `bypassRemovals` | 권한 확인 없이 도는 에이전트가 작업 폴더 안에서 카드 없이 지울 수 있는 범위의 상한을 정해요 |
| `allowedAgents` | cozzle이 연동할 에이전트를 제한해요 |
| `extensions`, `userScripts` | 브라우저 확장과 사용자 스크립트를 꺼요 |
| `savedLogins`, `agentLoginConfirm` | 저장된 로그인을 끄거나, 에이전트가 쓰기 전에 묻도록 강제해요 |
| `loginVaultLock` | Linux·Windows에서 로그인 정보 보관함을 열어 두는 시간의 상한을 정해요 |
| `editorAgentActions`, `designMode` | 코드나 페이지 선택을 에이전트에게 보내는 기능을 꺼요 |
| `remoteWorkspaces` | 원격 폴더를 꺼요 |
| `agentTabInput` | 에이전트가 자기가 만들지 않은 터미널 탭에 입력하지 못하게 해요 |
| `computerUse` | 에이전트가 다른 앱을 보고 쓰는 [컴퓨터 제어](Computer-Use-ko.md)를 제한하거나 금지해요. `"off"`나 `"ask"`를 권해요 |
| `chromiumEngine` | 브라우저 탭을 시스템 웹뷰로만 써요. 선택 설치하는 Chromium 엔진을 내려받거나 켤 수 없어요 |
| `agentContainers` | `"off"`, 또는 `"required"`로 worktree 에이전트를 컨테이너에서 시작하게 해요 |
| `fanOut` | 한 번에 띄울 수 있는 에이전트 수를 제한해요(`0`이면 끔) |
| `auditLog`, `auditLogPath` | 로컬 감사 기록을 강제로 켜거나 꺼요. 위치도 정해요 |

예시와 전체 참고는 [조직에서 쓰기](For-Organizations-ko.md)에 있어요. 한 컴퓨터에서 `cozzle settings --scope policy`로 확인해요.

## 공급망

| 증거 | 내용 | 위치 |
|---|---|---|
| 서명된 업데이트 체크섬 | `SHA256SUMS.txt`를 팀의 Ed25519 키로 서명(`SHA256SUMS.txt.sig`). 서명하지 못하면 릴리스가 실패해요. 서명 없이는 나가지 않아요 | [업데이트 서명](Security-and-Privacy-ko.md#업데이트-서명) |
| Sigstore 서명 | `SHA256SUMS.txt.sigstore.json`: 릴리스 워크플로의 GitHub 신원으로 체크섬에 cosign 키 없는 서명을 해요. 서명은 공개 Rekor 투명성 로그에 기록해요 | [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) |
| GitHub 빌드 증명 | 각 릴리스 파일이 이 저장소의 릴리스 워크플로로 만들어졌다는 서명된 증명 | `gh attestation verify` |
| SLSA Build Level 3 증명 | 재사용 워크플로인 SLSA generic generator가 만든 `cozzle-<tag>.intoto.jsonl` | `slsa-verifier` |
| SBOM | `cozzle-<tag>.cdx.json`, CycloneDX 1.5. 모든 Rust 의존성의 버전·라이선스·패키지 URL과 크레이트가 아닌 코드를 담아요. 서명된 체크섬에 이 파일도 들어 있어요 | 릴리스 파일 |
| 의존성 정책 | push마다, 매주 cargo-deny: RustSec 권고, 라이선스 허용 목록, crates.io만. 크레이트가 아닌 터미널 엔진은 같은 검사에서 공개된 보안 권고와 비교해요. `osv-scanner.toml`은 상위에서 고쳐지지 않은 일부 간접 권고를 이유와 함께 적어요 | [의존성 규칙](Reliability-and-Supply-Chain-ko.md#의존성-규칙)[^deny] |
| 정적 분석 | Rust 코드에 CodeQL | [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) |
| OpenSSF Scorecard | 저장소 관행을 매주 점수로 매겨요. 점수는 README 배지로 보여요 | [Scorecard](https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle) |
| OpenSSF Best Practices | 프로젝트 17648의 passing 배지와 Baseline Level 1 100% | [bestpractices.dev](https://www.bestpractices.dev/projects/17648), [Baseline Level 1](https://www.bestpractices.dev/en/projects/17648/baseline-1) |
| REUSE | 모든 파일이 저작권과 라이선스를 밝히는지 CI가 확인해요(`REUSE.toml`, `LICENSES/`의 라이선스 원문). cozzle은 MIT, 포함된 `gpui-component`와 에이전트 스킬 하나는 Apache-2.0이에요 | [REUSE.toml](../../REUSE.toml) |
| VEX | 의존성 권고마다 cozzle이 영향받지 않는 이유를 밝힌 [OpenVEX 문서](../../docs/vex.openvex.json). 저장소에 있어요. 릴리스 파일은 아니에요 | [docs/vex.openvex.json](../../docs/vex.openvex.json) |
| 릴리스 관문 | 게시 전에 태그된 소스에서 cargo-deny와 엔진 검사를 다시 돌려요. 알려진 취약점이나 `deny.toml` 밖의 의존성이 있으면 릴리스를 게시하지 않아요 | [release.yml](../../.github/workflows/release.yml) |
| 보증 논거 | 위협 모델, 안전한 설계 원칙, 대응책 | [docs/ASSURANCE_CASE.md](../ASSURANCE_CASE.md), [docs/ARCHITECTURE.md](../ARCHITECTURE.md) |
| 속성 테스트와 퍼징 | 바깥 데이터 파서의 무작위 입력 테스트는 `cargo test`에서 돌아요. `fuzz/`의 퍼징 대상은 CI에서 돌아요. `main`으로 가는 풀 리퀘스트마다 몇 분, 매주 일요일에는 `main`에서 한 시간 돌려요. 크래시가 나면 실행이 실패해요 | [cflite_pr.yml](../../.github/workflows/cflite_pr.yml), [cflite_batch.yml](../../.github/workflows/cflite_batch.yml), [MAINTAINING.md](../MAINTAINING.md) |
| 보호된 main 브랜치 | 모든 변경은 CI 통과 뒤 작성자가 아닌 팀원이 승인한 풀 리퀘스트로만 들어가요 | [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) |
| 고정된 액션 | 서드파티 GitHub Action은 모두 커밋 해시로 고정해요. 단 SLSA generator는 검증 방식상 버전 태그로 참조해야 해요[^release] | `.github/workflows/` |

SBOM 형식은 CycloneDX예요. SPDX 문서는 내지 않아요.

### 다운로드 확인

1. 파일, `SHA256SUMS.txt`, `SHA256SUMS.txt.sig`, `cozzle-<tag>.intoto.jsonl`을 [릴리스 페이지](https://github.com/teamBuzzle/cozzle/releases)에서 받아요.
2. GitHub 빌드 증명을 확인해요.

   ```sh
   gh attestation verify cozzle-v0.21.0-macos-universal.zip -R teamBuzzle/cozzle
   ```

3. [slsa-verifier](https://github.com/slsa-framework/slsa-verifier)로 SLSA 증명을 확인해요.

   ```sh
   slsa-verifier verify-artifact cozzle-v0.21.0-macos-universal.zip \
     --provenance-path cozzle-v0.21.0.intoto.jsonl \
     --source-uri github.com/teamBuzzle/cozzle --source-branch main
   ```

4. 서명된 체크섬을 확인해요. 공개 키는 `scripts/install.sh`의 `BEGIN PUBLIC KEY`와 `END PUBLIC KEY` 사이 블록이에요. OpenSSL 3이 필요해요(macOS 기본 `openssl`은 안 돼요).

   ```sh
   curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \
     | sed -n '/BEGIN PUBLIC KEY/,/END PUBLIC KEY/p' > update-key.pem
   openssl pkeyutl -verify -pubin -inkey update-key.pem -rawin \
     -in SHA256SUMS.txt -sigfile SHA256SUMS.txt.sig
   grep ' cozzle-v0.21.0-macos-universal.zip$' SHA256SUMS.txt | shasum -a 256 -c
   ```

5. 또는 [cosign](https://github.com/sigstore/cosign)과 Sigstore 번들로 체크섬을 확인해요. 키 파일이 필요 없어요.

   ```sh
   cosign verify-blob SHA256SUMS.txt --bundle SHA256SUMS.txt.sigstore.json \
     --certificate-identity-regexp '^https://github.com/teamBuzzle/cozzle/.github/workflows/release.yml@refs/heads/main$' \
     --certificate-oidc-issuer https://token.actions.githubusercontent.com
   ```

`v0.21.0`과 파일 이름은 받은 릴리스와 파일에 맞게 바꾸세요.

## 취약점 대응

- GitHub 비공개 취약점 제보로 비공개로 알려 주세요. 공개 이슈는 쓰지 않아요.[^security-policy]
- 7일 안에 접수를 확인해요. 수정 릴리스는 30일 안에 내는 것이 목표예요. 이미 악용 중이면 더 빨리 내요.
- 수정 릴리스가 나가면 GitHub 보안 권고를 공개해요. 제보자도 밝혀요. 원하지 않으면 밝히지 않아요.
- 최신 릴리스(와 `main`)만 보안 수정을 받아요. 앱은 수정을 **지금 업데이트**로 알려요. 다만 `updateCheck` 정책으로 확인을 끈 컴퓨터에는 새 버전을 직접 배포해야 해요.
- 의존성: RustSec 권고가 있으면 빌드가 실패해요. [의존성 규칙](Reliability-and-Supply-Chain-ko.md#의존성-규칙)을 보세요. cozzle에 영향이 없는 권고는 [VEX 문서](../../docs/vex.openvex.json)에 이유와 함께 있어요.
- 수정을 포함한 모든 변경은 병합 전에 작성자가 아닌 팀원의 검토와 승인을 받아요.

## 프로젝트 운영

역할, 의사결정, 접근 권한 승계, 행동 강령은 [GOVERNANCE.md](../../GOVERNANCE.md)와 [CODE_OF_CONDUCT.md](../../CODE_OF_CONDUCT.md)에 있어요. 계획과 알려진 빈틈은 [ROADMAP.md](../../ROADMAP.md)에 있어요.

## 라이선스

cozzle은 [MIT 라이선스](../../LICENSE)예요. 사내·상업 사용, 수정, 재배포가 가능해요. 비용도 카피레프트도 없어요. 조건은 저작권과 라이선스 고지를 유지하는 것뿐이에요. 의존성은 `deny.toml`의 라이선스 허용 목록(MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CC0, Unlicense, BSL-1.0, MPL-2.0, CDLA-Permissive-2.0)에 맞아야 해요. 예외는 둘이에요. OFL-1.1의 내장 JetBrains Mono 글꼴과 bzip2 라이브러리(bzip2-1.0.6)예요. bzip2는 빌드 스크립트만 써요. 실행 파일에는 들어가지 않아요.[^deny] 모든 파일이 [REUSE](https://reuse.software) 규칙에 따라 라이선스를 밝혀요. CI가 이를 확인해요. 의존성별 라이선스 목록은 릴리스마다 붙는 SBOM에 있어요. 라이선스 원문은 내려받은 파일마다 든 `THIRD-PARTY-NOTICES.txt`에 있어요. 오픈소스 라이선스 준수와 보안 보증 방식은 [docs/openchain](../openchain/PROGRAM.md)에 있어요.

Claude Code, Codex 등 제품 이름은 각 소유자의 상표예요. cozzle은 이들과 제휴 관계가 아니에요.

## 알려진 한계

- **macOS 빌드는 공증되지 않았어요.** 릴리스는 Apple Developer ID로 서명하지 않아요. 저장소에 자체 서명 인증서가 있으면 그것으로, 없으면 ad-hoc으로 서명해요.[^release] 내려받은 dmg는 처음 열 때 Gatekeeper가 막아요. 여는 방법은 이래요.
  - 설치 스크립트: 스크립트가 격리 표시를 지워요. 따로 할 일이 없어요.
  - dmg: 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 고르거나 `xattr -dr com.apple.quarantine /Applications/cozzle.app`을 실행해요.
  - 관리자: 스크립트나 MDM으로 같은 일을 할 수 있어요. 소스에서 직접 빌드해 조직의 인증서로 서명해도 돼요.
- **패스키**는 현재 릴리스에서 쓸 수 없어요. Developer ID 빌드에만 있는 Apple 패스키 권한이 필요해요.
- **Windows 바이너리는 코드 서명이 없어요.** 처음 실행할 때 SmartScreen이 경고할 수 있어요(**추가 정보 → 실행**). 관리자는 [위](#다운로드-확인) 절차로 파일을 확인한 뒤 허용할 수 있어요.
- **Linux 패키지 서명은 저장소에만 있어요.** [cozzle의 apt·dnf 저장소](Getting-Started-ko.md#apt-dnf로-설치하기-linux)는 목록과 `.rpm` 파일에 서명해요. 서명은 apt나 dnf가 확인해요. 저장소의 `.rpm`은 서명을 넣은 사본이에요. 그래서 체크섬이 `SHA256SUMS.txt`와 달라요. 릴리스 페이지의 `.tar.gz`, `.deb`, `.rpm` 파일은 서명된 체크섬에 들어 있어요. 다만 패키지 자체에는 서명이 없어요. 배포하기 전에 [위](#다운로드-확인) 절차로 확인하세요. 설치 스크립트는 `openssl`이 Ed25519 키를 읽을 수 있을 때 서명을 확인해요.
- **macOS 설치 스크립트는 체크섬만 확인해요.** macOS 기본 `openssl`이 Ed25519 키를 읽지 못하기 때문이에요. 앱의 **지금 업데이트**는 항상 서명을 확인해요.
- **cozzle은 에이전트를 샌드박스에 넣지 않아요.** [컨테이너 안의 에이전트](Agent-Containers-ko.md)나 자체 샌드박스를 쓰지 않으면 에이전트는 사용자 권한을 가져요.
- **최신 릴리스만 지원해요.** 장기 지원 브랜치는 없어요.

[^readme]: [README.md](../../README.md)
[^update]: [src/update.rs](../../src/update.rs)
[^avatar]: [src/avatar.rs](../../src/avatar.rs)
[^crash]: [src/crash.rs](../../src/crash.rs)
[^policy]: [src/policy.rs](../../src/policy.rs)
[^github]: [src/github.rs](../../src/github.rs)
[^remote]: [src/remote.rs](../../src/remote.rs)
[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^security-policy]: [SECURITY.md](../../SECURITY.md)
[^deny]: [deny.toml](../../deny.toml)
