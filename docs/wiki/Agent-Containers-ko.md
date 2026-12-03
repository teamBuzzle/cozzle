---
type: Guide
title: "컨테이너 안의 에이전트"
description: "Claude Code·Codex를 워크스페이스 폴더만 보이는 docker·podman 컨테이너에서 돌리는 법, 무엇이 막히는지, 한 번 로그인하는 법, 그 안에서 안 되는 것을 다룹니다."
tags: [agents, containers, security]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T12:00:00Z" }
sources:
  - id: container
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/container.rs
    title: "src/container.rs"
  - id: container-view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/container_view.rs
    title: "src/container_view.rs"
  - id: ipc
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/ipc.rs
    title: "src/ipc.rs"
  - id: policy
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/policy.rs
    title: "src/policy.rs"
---

[English](Agent-Containers.md) | 한국어

# 컨테이너 안의 에이전트

에이전트가 프로젝트 하나만 다루고 컴퓨터의 나머지는 읽지 못하게 하고 싶을 때 보는 문서입니다. 컨테이너 안의 에이전트는 워크스페이스 폴더만 봅니다. 홈 폴더, SSH 키, 브라우저 데이터, 다른 저장소는 보지 못합니다.

예: 사이드바에서 워크스페이스를 우클릭하고 **컨테이너에서 새 에이전트: Claude Code**를 고릅니다. 컨테이너 표시가 붙은 새 탭이 열리고, Claude Code가 컨테이너 안 `/workspace`에서 시작합니다.

## 필요한 것

- 컴퓨터에 `docker`나 `podman`이 있어야 합니다(`PATH`와 `/opt/homebrew/bin`, `/usr/local/bin`에서 찾습니다). 둘 다 있으면 내 사용자로 rootless로 도는 `podman`을 씁니다.
- 에이전트가 깔린 이미지. 다음 순서로 고릅니다.
  1. 워크스페이스의 `.devcontainer/devcontainer.json`에 있는 `image`
  2. 같은 파일의 `build.dockerfile`. cozzle이 보여 주는 `build` 명령 그대로를 확인한 뒤에만 빌드합니다(cozzle을 끌 때까지 워크스페이스마다 한 번).
  3. **설정 › 에이전트 › 컨테이너 › 컨테이너 이미지**(`containerImage`, 내 설정 파일에만. 프로젝트 파일로는 정할 수 없습니다)

런타임이 없으면 메뉴 항목이 **docker 또는 podman이 필요합니다**와 함께 꺼져 있습니다. 이미지가 없으면 **설정에서 컨테이너 이미지를 정하세요**가 나옵니다.

## 시작과 끝

1. 사이드바에서 워크스페이스(또는 worktree)를 우클릭합니다.
2. **컨테이너에서 새 에이전트: Claude Code** 또는 **컨테이너에서 새 에이전트: Codex**를 고릅니다.
3. 탭이 컨테이너를 돌립니다. 에이전트가 끝나면 컨테이너 안 셸이 남습니다.
4. 탭을 닫으면 컨테이너를 멈추고 지웁니다. cozzle을 끌 때도 같습니다. 컨테이너 탭은 다음에 켤 때 복원하지 않습니다.

조직 정책이 컨테이너를 강제하면 **새 worktree에서 Claude Code**, **새 worktree에서 Codex**도 에이전트를 컨테이너에서 띄웁니다.

런타임이 컨테이너를 띄우지 못하면(이미지가 없거나 런타임이 꺼져 있는 등) 종료 코드와 함께 **컨테이너를 시작하지 못했습니다** 알림이 옵니다. 런타임이 낸 메시지는 터미널에 있습니다.

## 무엇이 막히나

| | 컨테이너 안 |
|---|---|
| 워크스페이스 폴더(또는 worktree) | `/workspace`에 읽기·쓰기로 연결 |
| 홈 폴더, SSH 키, SSH 에이전트 | 연결·전달하지 않음 |
| docker·podman 소켓 | 연결하지 않음 |
| 사용자 | 내 사용자 id와 그룹 id. 만든 파일의 주인이 그대로 |
| 권한 | 모든 capability를 빼고 `no-new-privileges` |
| 네트워크 | 기본은 켬(에이전트가 API를 써야 함). **컨테이너 네트워크 › 끔**으로 끕니다 |

홈 폴더 자체이거나 홈 폴더를 품은 워크스페이스는 거절합니다.

에이전트 API 호스트만 허용하는 설정은 없습니다. 런타임에 호스트 허용 목록 기능이 없어서입니다.

## 한 번만 로그인

cozzle은 인증 파일을 컨테이너에 복사하지 않습니다. 처음 한 번은 새 컴퓨터에서처럼 컨테이너 안에서 로그인하세요(Claude Code는 처음 켤 때 묻습니다). 로그인은 컨테이너 홈(`/home/cozzle`)으로 연결한 이름 있는 볼륨 `cozzle-home-<id>`에 남습니다. 저장소마다 하나이고, 그 worktree들이 함께 씁니다. 탭을 닫아도 볼륨은 남습니다.

로그인을 지우려면 런타임으로 볼륨을 지웁니다. 예: `docker volume ls` 뒤 `docker volume rm cozzle-home-<id>`.

## devcontainer.json은 믿지 않습니다

저장소의 `.devcontainer/devcontainer.json`에서는 `image`, `build.dockerfile`, `build.context`만 읽습니다. 수명 주기 명령(`initializeCommand`, `postCreateCommand` 등), `mounts`, `runArgs`, `privileged`, `capAdd`, `securityOpt`, `features`, `containerEnv`, `build.args`는 쓰지 않습니다. 저장소 밖(링크를 거친 경우 포함)의 Dockerfile이나 빌드 컨텍스트는 무시합니다.

## 훅, 권한 카드, 알림

- 다른 터미널 탭처럼 활동, 벨, 에이전트가 보낸 터미널 알림이 탭에 보입니다.
- 네트워크가 켜져 있으면 컨테이너는 그 탭에서만, 권한·질문 카드(`ask`)와 `cozzle notify`에만 쓸 수 있는 토큰을 받습니다. 브라우저, 다른 탭, 파일, 설정은 다룰 수 없습니다. 토큰은 탭을 닫으면 끝납니다.
- 컨테이너 안의 cozzle CLI는 호스트의 프로그램을 읽기 전용으로 연결한 것이라 Linux에서만 있습니다. macOS에서는 컨테이너 탭에 권한 카드와 Claude Code 훅이 알리는 작업 중·기다림·완료 상태가 나오지 않습니다.
- Linux에서 `docker`를 쓰면 보통 컨테이너가 호스트 루프백의 cozzle에 닿지 못해 이 카드도 나오지 않습니다.

## 한계

- macOS와 Linux만 지원합니다.
- 컨테이너 탭은 껐다 켜면 복원되지 않습니다.
- worktree에서는 컨테이너 안 `git`이 저장소의 원래 `.git` 폴더에 닿지 못합니다. 연결하지 않기 때문입니다.
- **권한 확인 없이 실행**은 컨테이너 안에서 적용되지 않습니다.

## 정책

조직은 `agentContainers` 키로 컨테이너를 끄거나 강제할 수 있습니다. [조직에서 쓰기](For-Organizations-ko.md)를 보세요.
