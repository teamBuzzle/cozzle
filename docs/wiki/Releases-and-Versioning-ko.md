---
type: Policy
title: "릴리스와 버전"
description: "팀원용: 릴리스가 나오는 때, 버전이 정해지는 규칙, 커밋 메시지 형식을 다뤄요."
tags: [releases, team]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-11-28T07:30:00Z" }
sources:
  - id: release
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml
    title: ".github/workflows/release.yml"
  - id: cliff
    resource: https://github.com/teamBuzzle/cozzle/blob/main/cliff.toml
    title: "cliff.toml"
  - id: ci
    resource: https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/ci.yml
    title: ".github/workflows/ci.yml"
---

[English](Releases-and-Versioning.md) | 한국어

# 릴리스와 버전

cozzle 팀원을 위한 페이지예요. 릴리스가 나오는 때, 버전이 정해지는 규칙, 커밋 메시지 형식을 다뤄요. 릴리스는 사람이 내지 않아요. `main`에 쌓인 **커밋 메시지**가 버전과 릴리스 노트를 정해요.

받는 쪽 안내는 [시작하기 → 설치](Getting-Started-ko.md#releases에서-받기-macos)에 있어요.

## 릴리스가 나오는 때

[`.github/workflows/release.yml`](https://github.com/teamBuzzle/cozzle/blob/main/.github/workflows/release.yml)이 **하루 한 번, 한국 시각 오전 9시**에 돌아가요.[^release]

- 지난 릴리스 뒤에 `feat`·`fix`·`perf`·`refactor` 커밋이 하나라도 있으면 새 릴리스를 내요.
- 그런 커밋이 없으면(`docs`, `chore`, `ci`만 있으면) 내지 않아요.
- 급하면 Actions → Release → **Run workflow**로 바로 돌려요. `force`를 켜면 릴리스할 커밋이 없어도 내요.
- 지난번에 태그를 붙인 뒤 빌드·게시가 실패했다면 다음 실행 때 그 버전을 다시 내요.

## 버전 규칙

버전은 `v0.x.y` 모양이에요. 첫 버전은 `v0.1.0`이에요. 다음 버전은 [git-cliff](https://git-cliff.org/)가 커밋 종류로 정해요.[^cliff]

| 지난 릴리스 뒤 커밋 | 올라가는 자리 | 예 |
|---|---|---|
| `feat`가 하나라도 있음 | 가운데(x) | `v0.3.2` → `v0.4.0` |
| `fix`·`perf`·`refactor`만 있음 | 마지막(y) | `v0.3.2` → `v0.3.3` |

깨지는 변경(`feat!:` 등)도 가운데 자리만 올려요. 1.0으로 올리지 않아요.

## 릴리스 한 번에 일어나는 일

1. 릴리스할 `main` 커밋에 `vX.Y.Z` 태그를 붙여 올려요(github-actions 봇). `main`에는 커밋을 올리지 않아요.
2. 빌드마다 체크아웃의 `Cargo.toml`·`Cargo.lock`에 `X.Y.Z`를 적은 뒤 빌드해요([`scripts/set-version.sh`](https://github.com/teamBuzzle/cozzle/blob/main/scripts/set-version.sh)). 그래서 앱, 업데이트 확인, SBOM이 태그의 버전을 써요. `main`의 `Cargo.toml` 버전은 `0.21.2`에 머물러요. 버전 커밋으로 낸 마지막 버전이에요. 릴리스 태그 밖에서 빌드한 것만 이 값을 보여요.
3. macOS에서 Apple 실리콘·Intel용으로 빌드한 뒤 하나로 합쳐 유니버설 `cozzle.app`을 만들어요. `cozzle`과 `cozzle-cli`가 함께 들어가요.
4. 저장소에 프로젝트 자체 코드 서명 인증서가 있으면 그것으로 서명해요. 이때는 업데이트해도 macOS가 알림·폴더 권한을 다시 묻지 않아요. 인증서가 없으면 임시(ad-hoc) 서명만 해요. 이때는 업데이트 뒤 권한을 다시 물을 수 있어요. 공증은 하지 않아요. 그래서 dmg로 설치하면 처음 열 때 시스템 설정 → 개인정보 보호 및 보안에서 **그래도 열기**가 필요해요(설치 스크립트는 필요 없음).
5. GitHub Releases에 `cozzle-vX.Y.Z-macos-universal.dmg`, `.zip`, `SHA256SUMS.txt`를 올려요. 릴리스 노트는 git-cliff가 만든 이번 버전 노트예요. `cozzle-vX.Y.Z-macos-arm64.zip`과 `cozzle-vX.Y.Z-macos-x86_64.zip`도 올려요. 서명한 같은 앱에서 아키텍처 하나만 남긴 것이라 유니버설 zip의 절반쯤 돼요. **지금 업데이트**와 설치 스크립트는 이 파일을 받아요. 유니버설 파일은 처음 설치와 옛 버전을 위해 그대로 둬요.

같은 때 Linux와 Windows도 빌드해 올려요.

| 운영체제 | 빌드 | 올리는 파일 |
|---|---|---|
| Linux | x86_64·aarch64, Ubuntu 24.04에서 빌드 | `cozzle-vX.Y.Z-linux-<아키텍처>.tar.gz`, 같은 파일을 담은 `.deb`와 `.rpm`([`scripts/package-linux.sh`](https://github.com/teamBuzzle/cozzle/blob/main/scripts/package-linux.sh)) |
| Windows | x86_64, 서명 없음 | `cozzle-vX.Y.Z-windows-x86_64.zip` |

Linux나 Windows 빌드가 실패해도 macOS 파일로 릴리스를 내요. 빠진 파일은 노트에 적어요.

`SHA256SUMS.txt`에는 모든 파일이 들어가요. `SHA256SUMS.txt.sig`는 저장소 비밀 값 `COZZLE_UPDATE_SIGNING_KEY`로 만든 그 파일의 Ed25519 서명이에요. 비밀 값이 없으면 릴리스가 실패해요. 서명 없이는 내지 않아요([보안과 개인정보](Security-and-Privacy-ko.md#업데이트-서명) 참고).

CI 워크플로는 이와 따로 돌아요. macOS, Linux(Ubuntu 24.04, x86_64), Windows에서 릴리스 프로필로 빌드한 뒤 모든 테스트를 돌려요. `main`에 커밋이 올라올 때, `main`으로 가는 풀 리퀘스트(의존성 업데이트 등)가 있을 때, 그리고 매주 한 번 돌아요. 그래서 한 운영체제에서 깨진 것을 다음 릴리스 전에 알 수 있어요. 풀 리퀘스트는 읽기 전용 토큰으로, 저장소 비밀값 없이 돌아가요.[^ci]

## 커밋 메시지가 릴리스 노트가 된다

[Conventional Commits](https://www.conventionalcommits.org/) 형식을 써요. 형식에 맞지 않는 커밋은 릴리스 노트에서 빠져요.

```text
<종류>(<범위>): <요약>
```

```text
feat(browser): add TV to the viewport size modes
fix(graph): do not pass names starting with '-' to git as options
```

| 종류 | 릴리스 노트 묶음 | 릴리스를 일으키나 |
|---|---|---|
| `feat` | Features | 예 (가운데 자리) |
| `fix` | Bug fixes | 예 |
| `perf` | Performance | 예 |
| `refactor` | Refactoring | 예 |
| `docs` | Documentation | 아니요. 다음 릴리스 노트에는 들어가요 |
| `chore`, `ci`, `build`, `style`, `test` | 빠짐 | 아니요 |

- 범위(`browser`, `graph` 등)는 굵은 글씨로 줄 앞에 붙어요.
- 커밋 해시 링크는 자동으로 붙어요.
- 요약 한 줄이 그대로 사용자에게 보여요. 영어로, 무엇이 바뀌었는지 읽는 사람 기준으로 쓰세요.

형식 설정은 레포의 [`cliff.toml`](https://github.com/teamBuzzle/cozzle/blob/main/cliff.toml)에 있어요.

## CHANGELOG

v0.21.2 다음 릴리스부터는 [GitHub Releases](https://github.com/teamBuzzle/cozzle/releases)의 릴리스 노트가 변경 기록이에요. 레포 루트의 `CHANGELOG.md`에는 워크플로가 직접 커밋하던 v0.21.2까지만 있어요. 이제 워크플로는 `main`에 푸시하지 않아요. 최신으로 맞추려면 풀 리퀘스트에서 `git cliff -o CHANGELOG.md`를 돌려요. 손으로 고치지 마세요.

[^release]: [.github/workflows/release.yml](../../.github/workflows/release.yml)
[^cliff]: [cliff.toml](../../cliff.toml)
[^ci]: [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
