---
type: Policy
title: "신뢰성과 공급망"
description: "cozzle의 코드, 의존성, 릴리스에 어떤 자동 검사가 도는지(3개 OS 빌드·테스트, Clippy, RustSec을 쓰는 cargo-deny, CodeQL, OpenSSF Scorecard, Dependabot, 서명된 릴리스)와 받은 파일을 직접 확인하는 방법을 다뤄요."
tags: [security, ci, dependencies, releases]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-07T09:00:00Z" }
sources:
  - id: ci
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/ci.yml
    title: ".github/workflows/ci.yml"
  - id: deny
    resource: https://github.com/teamBuzzle/cozzle/blob/main/deny.toml
    title: "deny.toml"
  - id: codeql
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/codeql.yml
    title: ".github/workflows/codeql.yml"
  - id: scorecard
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/scorecard.yml
    title: ".github/workflows/scorecard.yml"
  - id: dependabot
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/dependabot.yml
    title: ".github/dependabot.yml"
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: cflite
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/cflite_pr.yml
    title: ".github/workflows/cflite_pr.yml"
  - id: insights
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/security-insights.yml
    title: ".github/security-insights.yml"
---

[English](Reliability-and-Supply-Chain.md) | 한국어

# 신뢰성과 공급망

보안팀처럼 cozzle을 회사 컴퓨터에 들여도 되는지 판단하는 사람을 위한 페이지예요. cozzle의 코드, 의존성, 릴리스에 어떤 자동 검사가 도는지, 받은 파일을 직접 확인하는 방법은 무엇인지 정리해요.

받은 릴리스 파일 확인하기:

```sh
gh attestation verify cozzle-v0.20.0-macos-universal.zip -R teamBuzzle/cozzle
```

## 변경마다

`main`에 올라오는 모든 푸시와 모든 풀 리퀘스트에서 아래 검사가 돌아가요. `ci` 검사 하나가 나머지 결과를 모아요. 병합에는 이 검사가 필요해요.[^ci]

- **취소:** 풀 리퀘스트에 새 푸시가 오면 이전 실행은 취소돼요. `main`의 커밋은 저마다 취소되지 않는 실행을 하나씩 가져요.
- **순서:** macOS는 Linux와 cargo-deny가 통과한 뒤에 시작해요. 호스팅 macOS 러너가 적기 때문이에요.
- **다시 시작:** 러너를 받지 못한 작업은 자동으로 다시 시작해요.

| 검사 | 하는 일 |
|---|---|
| 빌드와 테스트 | macOS, Linux(Ubuntu 24.04), Windows에서 배포하는 프로그램에 `cargo check`를 돌려요. 모든 테스트는 `cargo nextest`로 돌려요(릴리스 프로필, 고정된 의존성). Linux와 Windows는 테스트를 한 번 빌드해 여러 작업에 나눠 동시에 돌려요. macOS는 빌드·Clippy·테스트를 한 작업에서 돌려요. 문서만 바꾼 변경도 모두 돌려요. |
| Clippy | 세 시스템 모두에서 `cargo clippy --all-targets -- -D warnings`. 린트 경고가 하나라도 있으면 실패해요. 일부러 끈 스타일 린트 두 개는 이유와 함께 `Cargo.toml`에 있어요. |
| cargo-deny | 모든 의존성을 RustSec 보안 권고 데이터베이스와 `deny.toml`의 라이선스·금지·출처 규칙에 비춰 검사해요([아래](#의존성-규칙)).[^deny] |
| 커버리지 | 테스트가 어느 줄과 분기를 실행하는지 재요(macOS에서 cargo-llvm-cov). 결과는 [Codecov](https://codecov.io/gh/teamBuzzle/cozzle)에 올려요. `main`에 푸시할 때마다 돌아요. 풀 리퀘스트에서는 돌지 않아요. 보고용이라 필수 검사는 아니에요. |
| REUSE | 모든 파일에 저작권과 라이선스가 적혀 있는지 확인해요(`REUSE.toml`, 라이선스 원문은 `LICENSES/`). cozzle은 MIT예요. 함께 들어 있는 `gpui-component`와 에이전트 스킬 하나는 Apache-2.0이에요. `packaging/notices`의 원문은 각 프로젝트의 라이선스를 따라요. |
| CodeQL | Rust 코드 정적 분석. 찾은 문제는 저장소의 코드 스캐닝 알림에 올라가요.[^codeql] |
| 속성 테스트 | `cargo test`에 포함돼요. 바깥 데이터를 읽는 파서(Git 출력, 언어 서버 응답, 원격 URL, 스니펫, 설정)에 무작위 입력을 넣어요. 패닉하지 않는지, 읽었다가 다시 쓰면 같은 글이 되는지 확인해요. 가장 노출된 파서의 퍼징 대상은 `fuzz/`에 있어요. 퍼징은 계속 돌아가요([매주](#매주) 참고). |

워크플로는 작업에 더 필요하지 않으면 읽기 전용 토큰을 써요. 외부 액션은 모두 전체 커밋 해시로 고정해요.

main은 보호돼요. 모든 변경은 풀 리퀘스트로 들어와요. 위 검사를 통과한 뒤 작성자가 아닌 팀원이 승인해야 해요. 새 커밋이 오면 다시 승인을 받아야 해요. 관리자를 포함해 누구도 main에 직접 푸시하거나 기록을 고쳐 쓸 수 없어요. 릴리스 워크플로도 main에 푸시하지 않아요. 릴리스는 main 커밋에 붙인 태그예요.

## 매주

- CI 검사가 매주 월요일에 다시 돌아가요. 푸시가 없는 주에도 새 RustSec 권고나 툴체인 변화가 드러나요.[^ci]
- [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle)가 저장소의 보안 관행(고정된 액션, 토큰 권한, 서명된 릴리스, 의존성 업데이트 등)을 점수로 매겨요. README 배지에 나오는 점수가 이것이에요.[^scorecard]
- 리눅스 재단의 오픈소스 보안 점검표에 스스로 답해 받는 [OpenSSF Best Practices](https://www.bestpractices.dev/projects/17648) 통과(passing) 배지를 받았어요.
- 지속적 퍼징: [ClusterFuzzLite](https://google.github.io/clusterfuzzlite/)가 `fuzz/`의 대상(터미널 출력, git 원격, 언어 서버 위치, 스니펫 파일 파서)을 모든 풀 리퀘스트에서 몇 분간, 매주 일요일에는 `main`에서 한 시간 돌려요. 크래시가 나면 실행이 실패해요.[^cflite]
- [OpenSSF Security Insights](https://github.com/ossf/security-insights): `.github/security-insights.yml`에 프로젝트 관리자, 보안 정책, 제보 경로, 릴리스 증명, 보안 도구를 기계가 읽을 수 있게 적어 둬요.[^insights]
- Dependabot이 Rust 크레이트와 GitHub Actions 업데이트를 묶어 풀 리퀘스트로 열어요. 각 풀 리퀘스트는 3개 시스템 CI를 통과해야 팀원이 합쳐요.[^dependabot]
- 감시 작업이 날마다 에이전트 CLI, UI·터미널 크레이트, 선택형 Chromium 엔진의 최신 버전을 cozzle이 시험한 버전과 비교해요. 더 새로운 것은 이슈 하나에 모아 둬요. Amp는 하루에도 여러 번 새 버전을 내요. 그래서 마지막으로 확인한 뒤 7일이 지나면 다시 비교해요.

## 의존성 규칙

`deny.toml`이 의존성이 갖춰야 할 조건을 정해요.[^deny]

- **보안 권고.** RustSec 취약점이 있는 크레이트는 검사에서 실패해요. 관리되지 않거나 건전하지 않은(unsound) 크레이트는 cozzle의 의존성 트리가 닿을 때 실패해요. 회수(yank)된 버전은 경고로 알려요. 권고를 무시하려면 `deny.toml`에 이유와 재검토 날짜를 적어야 해요. 지금은 무시한 권고가 하나도 없어요.
- **OSV와 Scorecard.** 관리가 중단됐거나 건전하지 않은 크레이트 가운데 일부는 `osv-scanner.toml`에 이유와 함께 적어요. gpui, 웹 뷰, Linux GTK·D-Bus 스택만 끌어오는 것 중 아직 고친 버전이 없는 크레이트예요. 이렇게 하면 새로 생긴 문제가 묻히지 않아요. 실제 취약점은 여전히 cargo-deny가 실패로 막아요. 한 항목은 cozzle이 직접 고친 취약점이에요. D-Bus 라이브러리 zbus 5에는 고친 버전이 나오지 않아요. 그래서 cozzle은 고친 사본(`vendor/zbus`)으로 빌드해요. cargo-deny는 이 사본을 검사하지 않아요. 새 권고는 OSV 검사가 계속 알려요.
- **VEX.** 같은 목록을 OpenVEX 문서 [`docs/vex.openvex.json`](https://github.com/teamBuzzle/cozzle/blob/main/docs/vex.openvex.json)으로도 공개해요. 거기에 권고마다 cozzle이 왜 영향을 받지 않는지 밝혀요.
- **라이선스.** MIT 프로그램에 함께 담을 수 있는 라이선스만 허용해요: MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, CC0, Unlicense, BSL-1.0, MPL-2.0(파일 단위, 수정하지 않은 크레이트), CDLA-Permissive-2.0(CA 인증서 목록). 예외는 크레이트 두 개예요. JetBrains Mono 글꼴은 OFL-1.1을 써요. OFL은 글꼴을 소프트웨어에 함께 담는 것을 허용해요. bzip2 라이브러리는 제한이 적은 bzip2-1.0.6을 써요. 선택형 Chromium 탭의 빌드 스크립트만 이 라이브러리를 써요. 실행 파일에는 들어가지 않아요.
- **엔진 보안 권고.** 터미널 엔진(libghostty-vt)은 크레이트가 아니에요. 그래서 같은 필수 검사가 고정한 커밋을 엔진과 그 안의 라이브러리에 공개된 보안 권고와도 비교해요. 고친 내용이 빠졌거나 판단할 수 없으면 실패해요. 이 검사는 매일, 그리고 릴리스를 게시하기 전에 한 번 더 돌아요. cozzle과 관계없는 권고는 이유와 함께 `engine-advisories.toml`에 적어요. 선택형 Chromium 엔진이 나온 지 60일이 되어도 이 검사가 실패해요. 2주 전부터 경고해요.
- **출처.** 크레이트는 crates.io에서만 받아요. git 의존성은 `deny.toml`에서 일부러 허용해야 해요. 크레이트가 아닌 라이브러리는 두 개예요.
  - 터미널 엔진: `ghostty-vt-sys` 크레이트가 `release.files.ghostty.org`에서 받아요. SHA-256이 크레이트에 적힌 값과 다르면 빌드를 멈춰요. 그 크레이트는 `Cargo.lock`이 고정해요.
  - 선택형 Chromium 엔진: 빌드와 앱은 정해 둔 버전 하나를 HTTPS로 받아요. SHA-256이 [`src/cef_store.rs`](../../src/cef_store.rs)의 값과 다르면 쓰지 않아요.

## 릴리스

릴리스는 릴리스 워크플로가 태그된 커밋에서 macOS, Linux, Windows용으로 빌드해요.[^release]

- 게시 전에 태그된 소스에서 cargo-deny를 다시 돌려요. 알려진 취약점이 있거나 `deny.toml` 규칙을 벗어난 의존성이 있으면 릴리스를 내지 않아요.
- 모든 압축 파일, 앱, 패키지에 cozzle의 `LICENSE`와 `THIRD-PARTY-NOTICES.txt`가 들어 있어요. 고지 파일은 그 안에 든 크레이트와 그 밖의 구성 요소를 라이선스 원문, 저작권자와 함께 적어요. `scripts/third-party-notices.py`가 잠긴 의존성으로 만들어요. `deny.toml`이 허용하지 않는 라이선스가 있거나 원문이 없으면 실패해요. 빌드는 완성된 파일을 열어 둘 다 있는지 확인해요.
- `SHA256SUMS.txt`는 팀의 Ed25519 키로 서명해요. **지금 업데이트**와 설치 스크립트는 이와 맞지 않는 파일을 거부해요. [업데이트 서명](Security-and-Privacy-ko.md#업데이트-서명)을 보세요.
- `SHA256SUMS.txt`에는 키 없는 [Sigstore](https://docs.sigstore.dev) 서명 `SHA256SUMS.txt.sigstore.json`도 있어요. 이 서명은 공개 Rekor 투명성 로그에 기록돼요. [cosign](https://github.com/sigstore/cosign)으로 확인한 뒤 파일을 체크섬과 대조하세요.

  ```sh
  cosign verify-blob SHA256SUMS.txt --bundle SHA256SUMS.txt.sigstore.json \
    --certificate-identity-regexp '^https://github.com/teamBuzzle/cozzle/.github/workflows/release.yml@refs/heads/main$' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com
  sha256sum -c SHA256SUMS.txt --ignore-missing
  ```
- 모든 릴리스 파일에는 GitHub 빌드 증명이 붙어요. 위처럼 `gh attestation verify`로 확인해요.
- 모든 릴리스에는 SLSA 빌드 레벨 3 출처 증명 `cozzle-<태그>.intoto.jsonl`도 붙어요. [SLSA 범용 생성기](https://github.com/slsa-framework/slsa-github-generator)가 만들어요. 이 저장소의 단계 밖에서 서명하는 재사용 워크플로예요. 증명은 다른 릴리스 파일을 각각 SHA-256으로 가리켜요. [slsa-verifier](https://github.com/slsa-framework/slsa-verifier)로 확인해요.

  ```sh
  slsa-verifier verify-artifact cozzle-v0.20.0-macos-universal.zip \
    --provenance-path cozzle-v0.20.0.intoto.jsonl \
    --source-uri github.com/teamBuzzle/cozzle --source-branch main
  ```
- `cozzle-<태그>.cdx.json`은 cozzle 크레이트의 [CycloneDX](https://cyclonedx.org) 1.5 SBOM(소프트웨어 자재 명세서)이에요. 의존성 트리의 모든 Rust 의존성을 버전, 라이선스, 패키지 URL과 함께 담아요. 터미널 엔진과 그 안의 라이브러리처럼 크레이트가 아닌 코드도 담아요. 이 파일은 서명된 `SHA256SUMS.txt`에 들어 있어요. 바꿔치면 서명 검증이 실패해요.

### 재현 가능한 빌드

릴리스는 태그된 소스에서 같은 바이트로 다시 빌드할 수 있어요. 릴리스 워크플로는 [`scripts/build-release.sh`](../../scripts/build-release.sh)로 빌드해요. 이 스크립트는 아래 일을 해요.[^release]

1. 실행 파일에 들어갈 수 있는 절대 경로(체크아웃, cargo 홈, target 폴더)를 `/cozzle`, `/cargo`, `/target`으로 바꿔요. Rust 코드와 빌드 스크립트가 컴파일하는 C 코드 모두에 적용해요.
2. 체크아웃한 커밋에 붙은 릴리스 태그의 버전을 `Cargo.toml`·`Cargo.lock`에 적어요([`scripts/set-version.sh`](../../scripts/set-version.sh)). main에는 예전 버전이 자리만 지켜요.
3. `SOURCE_DATE_EPOCH`를 커밋 시각으로 정해요.
4. macOS에서는 디버그 노트 없이 링크해요. 실행 파일 UUID가 라이브러리를 빌드한 위치에 따라 달라지지 않게 하려는 거예요.
5. Linux에서는 ahash가 컴파일할 때 뽑는 해시 키의 씨앗(`const-random`의 `CONST_RANDOM_SEED`)을 고정해요.
6. Linux에서는 Ghostty 터미널 라이브러리를 빌드하는 Zig를 CPU 하나로만 돌려요([`scripts/zig-one-cpu.sh`](../../scripts/zig-one-cpu.sh)). Zig는 이름 없는 상수에 스레드가 만든 순서대로 번호를 붙여요. CPU가 여러 개면 빌드마다 심볼 이름이 달라졌어요.

릴리스 프로필에는 디버그 정보가 없어요. 묶음 파일도 매번 같게 만들어요.

| 묶음 파일 | 묶는 방법 |
|---|---|
| Linux `.tar.gz` | 정렬한 항목, 소유자 0, 커밋 시각, gzip 이름·시각 없음 |
| macOS `.zip` | 정렬한 항목, 추가 필드 없음, 모든 파일 시각은 커밋 시각 |

CI의 재현성 작업이 이를 확인해요. `cozzle`, `cozzle-cli`, 컨테이너 훅을 깨끗한 target 폴더에서 두 번 빌드해요. SHA-256이 하나라도 다르면 실패해요.[^ci]

- **macOS:** 체크아웃을 서로 다른 두 폴더에 복사해 빌드해요. cargo 홈도 따로 써요.
- **Linux:** 릴리스처럼 같은 체크아웃 경로와 cargo 홈에서 두 번 빌드해요. 다른 체크아웃 경로에서 빌드해 본 로컬 확인에서도 같은 바이트가 나왔어요.
- **도는 때:** `main` 푸시, 매주, 수동 실행 때 돌아가요. 캐시 없는 릴리스 빌드 두 번은 오래 걸려요. 그래서 풀 리퀘스트마다 돌리지는 않아요.

Linux 릴리스를 다시 빌드해 비교하려면 같은 환경을 갖추세요.

- `release.yml`의 패키지와 Zig 버전을 갖춘 Ubuntu 24.04
- 릴리스와 같은 체크아웃 경로(`/home/runner/work/cozzle/cozzle`)와 cargo 홈(`/home/runner/.cargo`)
- 릴리스를 빌드한 Rust 버전(`readelf -p .comment cozzle`로 보여요)

```sh
git clone https://github.com/teamBuzzle/cozzle /home/runner/work/cozzle/cozzle
cd /home/runner/work/cozzle/cozzle
git checkout v0.22.0
rustup default 1.98.0
scripts/build-release.sh
scripts/build-container-hook.sh out x86_64
tar -xzf cozzle-v0.22.0-linux-x86_64.tar.gz
sha256sum target/release/cozzle target/release/cozzle-cli out/cozzle-hook-linux-x86_64 \
  cozzle-v0.22.0-linux-x86_64/cozzle cozzle-v0.22.0-linux-x86_64/cozzle-cli \
  cozzle-v0.22.0-linux-x86_64/cozzle-hook-linux-x86_64
```

macOS에서는 `CEF_PATH`를 `scripts/chromium-runtime.sh sdk <폴더>`로 만든 폴더로 정한 뒤 `scripts/build-release.sh --target aarch64-apple-darwin --features chromium-engine`으로 빌드해요. Intel은 기능 없이 `--target x86_64-apple-darwin`으로 빌드해요. 릴리스 앱은 빌드 뒤에 서명해요. 이 서명은 키 없이 다시 만들 수 없어요. 그래서 두 파일의 서명을 뗀 뒤 똑같은 ad-hoc 서명을 다시 붙여 코드만 비교해요.

```sh
cp cozzle.app/Contents/MacOS/cozzle released
lipo released -thin arm64 -output released 2>/dev/null || true
cp target/aarch64-apple-darwin/release/cozzle rebuilt
codesign --remove-signature released rebuilt
codesign --sign - --identifier check released rebuilt
shasum -a 256 released rebuilt
```

`.dmg`는 재현되지 않아요(디스크 이미지는 만들 때마다 새 식별자를 받아요). 대신 `.zip` 안의 앱을 확인하세요. Windows 빌드의 재현성은 아직 확인하지 않아요.

## 취약점 제보

[SECURITY.md](../../SECURITY.md)에 적힌 대로 GitHub의 비공개 취약점 제보로 알려 주세요. 보안 수정은 최신 릴리스에만 나와요.

[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
[^deny]: [deny.toml](../../deny.toml)
[^codeql]: [.github/workflows/codeql.yml](../../.github/workflows/codeql.yml)
[^scorecard]: [.github/workflows/scorecard.yml](../../.github/workflows/scorecard.yml)
[^dependabot]: [.github/dependabot.yml](../../.github/dependabot.yml)
[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^cflite]: [.github/workflows/cflite_pr.yml](../../.github/workflows/cflite_pr.yml), [.github/workflows/cflite_batch.yml](../../.github/workflows/cflite_batch.yml)
[^insights]: [.github/security-insights.yml](../../.github/security-insights.yml)
