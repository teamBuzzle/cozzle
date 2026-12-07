---
type: Policy
title: "기업 보안 검토"
description: "회사 보안 설문 하나로 답할 수 있게, cozzle이 무엇을 어디로 보내는지, 무엇을 저장하는지, 관리자 제어, 공급망 증거와 다운로드 확인 방법, 취약점 대응, 라이선스, 알려진 한계를 한 페이지에 모았습니다."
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

이 페이지는 cozzle에 대한 보안·구매 설문을 채워야 하는 검토 담당자를 위한 것입니다. 자주 나오는 질문에 한곳에서 답하고, 자세한 내용이 있는 페이지로 연결합니다. 모든 문장은 `main`의 코드와 워크플로로 확인했습니다.

다운로드는 명령 두 개로 확인합니다(자세한 방법은 [아래](#다운로드-확인)).

```sh
gh attestation verify cozzle-v0.21.0-macos-universal.zip -R teamBuzzle/cozzle
openssl pkeyutl -verify -pubin -inkey update-key.pem -rawin -in SHA256SUMS.txt -sigfile SHA256SUMS.txt.sig
```

## cozzle이 무엇인가

cozzle은 사용자의 컴퓨터에서 돌아갑니다. 계정도, 자체 클라우드 서비스도, 텔레메트리(사용 데이터 수집)도 없습니다.[^readme] 소스는 MIT 라이선스로 공개되어 있습니다.

## 컴퓨터 밖으로 나가는 데이터

cozzle 자체 코드가 네트워크 요청을 보내는 길은 `curl`(업데이트 확인, 업데이트 다운로드, 아바타), 사용자의 `gh`·`glab`·`tea` 명령(풀 리퀘스트와 이슈), `git`과 `ssh`(Git 원격, 원격 폴더)뿐입니다. HTTP 라이브러리를 직접 호출하지 않습니다.[^update][^avatar][^github][^remote]

| 기능 | 호스트 | 보내는 것 | 끄는 방법 |
|---|---|---|---|
| 업데이트 확인: 켠 뒤 10초, 6시간마다, **업데이트 확인…** 선택 시 | `api.github.com` (`/repos/teamBuzzle/cozzle/releases/latest`) | 사용자 정보 없음. 로그인 없이 `User-Agent: cozzle/<버전>` 헤더만 | `updateCheck` 설정 또는 `updateCheck` 정책 |
| 업데이트 다운로드(사용자가 **지금 업데이트** 클릭) | `github.com`, `release-assets.githubusercontent.com`, `objects.githubusercontent.com` | 없음 | `updateCheck` 정책 |
| 소스 빌드의 업데이트(사용자가 **설치** 클릭) | `raw.githubusercontent.com`, 이어서 위 호스트 | 없음 | `updateCheck` 정책 |
| Git 그래프의 아바타 | `www.gravatar.com` | 커밋 작성자 이메일의 MD5 해시 | 설정 없음. Git 그래프 탭이 요청함 |
| GitHub 작성자의 아바타 | `avatars.githubusercontent.com`, `github.com`, `api.github.com` | 저장소 이름과 커밋 해시. 이메일은 보내지 않음. `gh`가 설치되고 로그인되어 있으면 cozzle이 먼저 `gh`에 맡기므로 요청에 사용자의 `gh` 로그인이 쓰이고, 아니면 `curl`이 로그인 없이 보냄 | 설정 없음 |
| 풀 리퀘스트, 이슈, 체크 | 저장소 원격의 호스트(`gh`·`glab`·`tea` 경유) | 그 명령이 보내는 것, 사용자 본인 로그인으로 | 사용자가 해당 패널을 열 때만 사용 |
| 원격 폴더 | 사용자가 지정한 호스트(시스템 `ssh` 경유) | `ssh`가 보내는 것 | `remoteWorkspaces` 정책 |
| 브라우저 탭 | 사용자가 여는 사이트. 주소가 아닌 글은 고른 검색엔진(기본 Google)으로 | 웹 페이지가 보통 받는 것 | 어떤 페이지를 열지는 사용자가 정함 |
| 에이전트 CLI(Claude Code, Codex 등) | 각자의 서비스 | cozzle은 이 통신을 중계하거나 읽지 않음 | `allowedAgents` 정책은 cozzle이 연동할 에이전트를 제한할 뿐 프로그램 실행을 막지는 않음 |

cozzle이 절대 보내지 않는 것:

- 텔레메트리나 사용 통계. `src/`와 `Cargo.toml`을 찾아봐도 분석·텔레메트리 코드가 없습니다.
- 충돌 보고서. 패닉이나 멈춤이 생기면 로컬 폴더에 텍스트 파일만 씁니다(macOS `~/Library/Logs/cozzle`, Windows `%LOCALAPPDATA%\Cozzle\Logs`, Linux `$XDG_STATE_HOME/cozzle/logs`). 최신 20개를 남기고, 이슈에 첨부할지는 사용자가 정합니다.[^crash]
- Claude Code나 Codex의 로그인 토큰. cozzle은 읽지도 저장하지도 않습니다.

모든 요청은 `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`를 따릅니다. [조직에서 쓰기](For-Organizations-ko.md#프록시와-회사-루트-인증서)를 보세요. 정확한 주소가 담긴 전체 목록은 [보안과 개인정보](Security-and-Privacy-ko.md#밖으로-나가는-네트워크-요청)에 있습니다.

## 컴퓨터에 남는 데이터

- 설정, 세션 상태, 로그, 캐시는 사용자 홈 폴더 아래의 일반 파일입니다. 파일별 표는 [보안과 개인정보](Security-and-Privacy-ko.md#디스크에-남는-것)에 있습니다.
- 저장된 브라우저 로그인: macOS에서는 비밀번호와 2단계 인증 비밀이 cozzle 자신의 항목(서비스 이름 `Cozzle Browser Login`)으로 키체인에 있습니다. Linux와 Windows에서는 `~/.config/cozzle/logins.vault`에 있고, 마스터 비밀번호에서 Argon2id로 만든 키와 ChaCha20-Poly1305로 암호화됩니다. 에이전트는 저장된 비밀번호를 읽거나 고칠 수 없습니다.
- 브라우저 쿠키와 사이트 데이터는 다른 브라우저처럼 운영체제의 웹 뷰 저장소에 남고, 사용자가 설정에서 지울 수 있습니다.
- 에이전트 동작의 로컬 감사 기록(기본 꺼짐)은 정책으로 강제로 켤 수 있습니다. 어디로도 보내지 않습니다. [조직에서 쓰기](For-Organizations-ko.md#감사-기록)를 보세요.

## 프로세스 구조와 신뢰 경계

- 앱 프로세스 하나(창과 브라우저 웹 뷰), 재시작해도 터미널이 살아 있도록 터미널을 쥔 `cozzle-cli pty-host` 프로세스 하나, 터미널 안에서 도는 프로그램들.
- 앱은 `127.0.0.1`에서만 듣습니다. 모든 요청에는 cozzle 터미널만 받는 무작위 48자 토큰이 필요합니다. cozzle 터미널 안의 모든 프로그램이 이 토큰을 물려받으므로, 그런 프로그램은 앱을 조작할 수 있습니다.
- 에이전트는 사용자 본인의 권한으로 돕니다. 웹 페이지, 파일, 다른 에이전트의 글은 데이터로 넘겨지는데, 이는 에이전트가 따르는 규칙이지 cozzle이 강제하는 차단이 아닙니다. 에이전트는 워크스페이스 폴더만 보이는 컨테이너에서 돌릴 수 있습니다.
- 휴대폰 원격 조작, 중계 서버, `127.0.0.1` 밖의 열린 포트가 없습니다.

각 보호의 한계와 자세한 내용은 [보안과 개인정보](Security-and-Privacy-ko.md)와 [컨테이너 안의 에이전트](Agent-Containers-ko.md)에 있습니다.

## 관리자 제어

IT가 사용자가 바꿀 수 없는 관리 정책을 정합니다. macOS는 도메인 `tools.buzzle.cozzle`의 구성 프로필(MDM으로 배포), Windows는 레지스트리 키 `HKLM\Software\Policies\Buzzle\cozzle`, Linux는 `/etc/cozzle/policy.json`(root 소유이고 다른 사용자가 쓸 수 없을 때만)입니다.[^policy]

| 정책 키 | 하는 일 |
|---|---|
| `updateCheck` | 자동·수동 업데이트 확인을 끕니다. 버전은 자체 도구로 배포합니다 |
| `bypassPermissions` | **권한 확인 없이 실행**을 강제로 끕니다 |
| `allowedAgents` | cozzle이 연동할 에이전트를 제한합니다 |
| `extensions`, `userScripts` | 브라우저 확장과 사용자 스크립트를 끕니다 |
| `savedLogins`, `agentLoginConfirm` | 저장된 로그인을 끄거나, 에이전트가 쓰기 전에 묻도록 강제합니다 |
| `editorAgentActions`, `designMode` | 코드나 페이지 선택을 에이전트에게 보내는 기능을 끕니다 |
| `remoteWorkspaces` | 원격 폴더를 끕니다 |
| `agentTabInput` | 에이전트가 자기가 만들지 않은 터미널 탭에 입력하지 못하게 합니다 |
| `agentContainers` | `"off"`, 또는 `"required"`로 worktree 에이전트를 컨테이너에서 시작하게 합니다 |
| `fanOut` | 한 번에 띄울 수 있는 에이전트 수를 제한합니다(`0`이면 끔) |
| `auditLog`, `auditLogPath` | 로컬 감사 기록을 강제로 켜거나 끄고 위치를 정합니다 |

예시와 전체 참고는 [조직에서 쓰기](For-Organizations-ko.md)에 있습니다. 한 컴퓨터에서 `cozzle settings --scope policy`로 확인합니다.

## 공급망

| 증거 | 내용 | 위치 |
|---|---|---|
| 서명된 업데이트 체크섬 | `SHA256SUMS.txt`를 팀의 Ed25519 키로 서명(`SHA256SUMS.txt.sig`). 서명하지 못하면 릴리스가 서명 없이 나가지 않고 실패합니다 | [업데이트 서명](Security-and-Privacy-ko.md#업데이트-서명) |
| Sigstore 서명 | `SHA256SUMS.txt.sigstore.json`: 릴리스 워크플로의 GitHub 신원으로 체크섬에 cosign 키 없는 서명을 하고, 공개 Rekor 투명성 로그에 기록합니다 | [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) |
| GitHub 빌드 증명 | 각 릴리스 파일이 이 저장소의 릴리스 워크플로로 만들어졌다는 서명된 증명 | `gh attestation verify` |
| SLSA Build Level 3 증명 | 재사용 워크플로인 SLSA generic generator가 만든 `cozzle-<tag>.intoto.jsonl` | `slsa-verifier` |
| SBOM | `cozzle-<tag>.cdx.json`, CycloneDX 1.5. 모든 Rust 의존성의 버전·라이선스·패키지 URL을 담고, 서명된 체크섬이 덮습니다 | 릴리스 파일 |
| 의존성 정책 | push마다, 매주 cargo-deny: RustSec 권고, 라이선스 허용 목록, crates.io만. `osv-scanner.toml`은 상위에서 고쳐지지 않은 일부 간접 권고를 이유와 함께 적습니다 | [의존성 규칙](Reliability-and-Supply-Chain-ko.md#의존성-규칙)[^deny] |
| 정적 분석 | Rust 코드에 CodeQL | [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) |
| OpenSSF Scorecard | 저장소 관행을 매주 점수로 매기고 README 배지로 보여 줍니다 | [Scorecard](https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle) |
| OpenSSF Best Practices | 프로젝트 17648의 passing 배지와 Baseline Level 1 100% | [bestpractices.dev](https://www.bestpractices.dev/projects/17648), [Baseline Level 1](https://www.bestpractices.dev/en/projects/17648/baseline-1) |
| REUSE | 모든 파일이 저작권과 라이선스를 밝히는지 CI가 확인합니다(`REUSE.toml`, `LICENSES/`의 라이선스 원문). cozzle은 MIT, 포함된 `gpui-component`와 에이전트 스킬 하나는 Apache-2.0입니다 | [REUSE.toml](../../REUSE.toml) |
| VEX | 의존성 권고마다 cozzle이 영향받지 않는 이유를 밝힌 [OpenVEX 문서](../../docs/vex.openvex.json). 저장소에 있고 릴리스 파일은 아닙니다 | [docs/vex.openvex.json](../../docs/vex.openvex.json) |
| 릴리스 관문 | 게시 전에 태그된 소스에서 cargo-deny를 다시 돌립니다. 알려진 취약점이나 `deny.toml` 밖의 의존성이 있으면 릴리스를 게시하지 않습니다 | [release.yml](../../.github/workflows/release.yml) |
| 보증 논거 | 위협 모델, 안전한 설계 원칙, 대응책 | [docs/ASSURANCE_CASE.md](../ASSURANCE_CASE.md), [docs/ARCHITECTURE.md](../ARCHITECTURE.md) |
| 속성 테스트와 퍼징 | 바깥 데이터 파서의 무작위 입력 테스트는 `cargo test`에서 돌고, `fuzz/`의 퍼징 대상은 CI가 아니라 관리자가 파서에 닿는 릴리스 전에 돌립니다 | [MAINTAINING.md](../MAINTAINING.md) |
| 보호된 main 브랜치 | 모든 변경은 CI 통과 뒤 작성자가 아닌 팀원이 승인한 풀 리퀘스트로만 들어갑니다 | [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) |
| 고정된 액션 | 서드파티 GitHub Action은 모두 커밋 해시로 고정합니다. 단 SLSA generator는 검증 방식상 버전 태그로 참조해야 합니다[^release] | `.github/workflows/` |

SPDX 문서는 내지 않고, SBOM 형식은 CycloneDX입니다.

### 다운로드 확인

1. 파일, `SHA256SUMS.txt`, `SHA256SUMS.txt.sig`, `cozzle-<tag>.intoto.jsonl`을 [릴리스 페이지](https://github.com/teamBuzzle/cozzle/releases)에서 받습니다.
2. GitHub 빌드 증명을 확인합니다.

   ```sh
   gh attestation verify cozzle-v0.21.0-macos-universal.zip -R teamBuzzle/cozzle
   ```

3. [slsa-verifier](https://github.com/slsa-framework/slsa-verifier)로 SLSA 증명을 확인합니다.

   ```sh
   slsa-verifier verify-artifact cozzle-v0.21.0-macos-universal.zip \
     --provenance-path cozzle-v0.21.0.intoto.jsonl \
     --source-uri github.com/teamBuzzle/cozzle --source-branch main
   ```

4. 서명된 체크섬을 확인합니다. 공개 키는 `scripts/install.sh`의 `BEGIN PUBLIC KEY`와 `END PUBLIC KEY` 사이 블록입니다. OpenSSL 3이 필요합니다(macOS 기본 `openssl`은 안 됩니다).

   ```sh
   curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \
     | sed -n '/BEGIN PUBLIC KEY/,/END PUBLIC KEY/p' > update-key.pem
   openssl pkeyutl -verify -pubin -inkey update-key.pem -rawin \
     -in SHA256SUMS.txt -sigfile SHA256SUMS.txt.sig
   grep ' cozzle-v0.21.0-macos-universal.zip$' SHA256SUMS.txt | shasum -a 256 -c
   ```

5. 또는 [cosign](https://github.com/sigstore/cosign)과 Sigstore 번들로 체크섬을 확인합니다. 키 파일이 필요 없습니다.

   ```sh
   cosign verify-blob SHA256SUMS.txt --bundle SHA256SUMS.txt.sigstore.json \
     --certificate-identity-regexp '^https://github.com/teamBuzzle/cozzle/.github/workflows/release.yml@refs/heads/main$' \
     --certificate-oidc-issuer https://token.actions.githubusercontent.com
   ```

`v0.21.0`과 파일 이름은 받은 릴리스와 파일에 맞게 바꾸세요.

## 취약점 대응

- GitHub 비공개 취약점 제보로 비공개로 알려 주세요. 공개 이슈는 쓰지 않습니다.[^security-policy]
- 7일 안에 접수를 확인하고, 30일 안에 수정 릴리스를 내는 것을 목표로 하며, 이미 악용 중이면 더 빨리 냅니다.
- 수정 릴리스가 나가면 GitHub 보안 권고를 공개하고, 원치 않으면 빼고 제보자를 밝힙니다.
- 최신 릴리스(와 `main`)만 보안 수정을 받습니다. 앱은 수정을 **지금 업데이트**로 알리지만, 관리되는 컴퓨터에서는 `updateCheck` 정책이 이를 막으므로 새 버전을 직접 배포해야 합니다.
- 의존성: RustSec 권고가 있으면 빌드가 실패합니다. [의존성 규칙](Reliability-and-Supply-Chain-ko.md#의존성-규칙)을 보세요. cozzle에 영향이 없는 권고는 [VEX 문서](../../docs/vex.openvex.json)에 이유와 함께 있습니다.
- 수정을 포함한 모든 변경은 병합 전에 작성자가 아닌 팀원이 검토하고 승인합니다.

## 프로젝트 운영

역할, 의사결정, 접근 권한 승계, 행동 강령은 [GOVERNANCE.md](../../GOVERNANCE.md)와 [CODE_OF_CONDUCT.md](../../CODE_OF_CONDUCT.md)에 있습니다. 계획과 알려진 빈틈은 [ROADMAP.md](../../ROADMAP.md)에 있습니다.

## 라이선스

cozzle은 [MIT 라이선스](../../LICENSE)입니다. 사내·상업 사용, 수정, 재배포가 가능하고 비용도 카피레프트도 없습니다. 조건은 저작권과 라이선스 고지를 유지하는 것뿐입니다. 의존성은 `deny.toml`의 라이선스 허용 목록(MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CC0, Unlicense, BSL-1.0, MPL-2.0, CDLA-Permissive-2.0)에 맞아야 하고, 예외는 OFL-1.1의 내장 JetBrains Mono 글꼴 하나입니다.[^deny] 모든 파일이 [REUSE](https://reuse.software) 규칙에 따라 라이선스를 밝히고 CI가 이를 확인합니다. 의존성별 라이선스 목록은 릴리스마다 붙는 SBOM입니다. 오픈소스 라이선스 준수와 보안 보증 방식은 [docs/openchain](../openchain/PROGRAM.md)에 있습니다.

## 알려진 한계

- **macOS 빌드는 공증되지 않았습니다.** 릴리스는 Apple Developer ID로 서명하지 않습니다. 저장소에 자체 서명 인증서가 있으면 그것으로, 없으면 ad-hoc으로 서명합니다.[^release] 내려받은 dmg는 처음 열 때 Gatekeeper가 막습니다. 설치 스크립트는 격리 표시를 지우고, dmg는 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**를 고르거나 `xattr -dr com.apple.quarantine /Applications/cozzle.app`을 실행합니다. 관리자는 스크립트나 MDM으로 같은 일을 하거나, 조직의 인증서로 소스에서 직접 빌드해 서명할 수 있습니다.
- **패스키**는 Developer ID 빌드에만 있는 Apple 패스키 권한이 필요해서 현재 릴리스에서는 쓸 수 없습니다.
- **Windows 바이너리는 코드 서명이 없습니다.** 처음 실행할 때 SmartScreen이 경고할 수 있습니다(**추가 정보 → 실행**). 관리자는 [위](#다운로드-확인) 절차로 파일을 확인한 뒤 허용할 수 있습니다.
- **Linux 패키지 서명은 없습니다.** Linux 릴리스는 서명된 체크섬이 덮는 `.tar.gz` 파일이고, 설치 스크립트는 `openssl`이 Ed25519 키를 읽을 수 있을 때 서명을 확인합니다.
- **macOS 설치 스크립트는 체크섬만 확인합니다.** macOS 기본 `openssl`이 Ed25519 키를 읽지 못하기 때문입니다. 앱의 **지금 업데이트**는 항상 서명을 확인합니다.
- **cozzle은 에이전트를 샌드박스에 넣지 않습니다.** [컨테이너 안의 에이전트](Agent-Containers-ko.md)나 자체 샌드박스를 쓰지 않으면 에이전트는 사용자 권한을 가집니다.
- **퍼징은 CI에 없습니다.** 관리자가 파서에 닿는 릴리스 전에 퍼징 대상을 직접 돌립니다.
- **최신 릴리스만 지원합니다.** 장기 지원 브랜치는 없습니다.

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
