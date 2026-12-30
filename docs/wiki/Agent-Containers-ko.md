---
type: Guide
title: "컨테이너 안의 에이전트"
description: "Claude Code·Codex를 워크스페이스 폴더만 보이는 docker·podman 컨테이너에서 돌리는 법, 무엇이 막히는지, 한 번 로그인하는 법, 그 안에서 안 되는 것을 다뤄요."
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

에이전트에게 프로젝트 하나만 맡기고 싶을 때 보는 문서예요. 컨테이너 안의 에이전트는 워크스페이스 폴더만 봐요. 홈 폴더, SSH 키, 브라우저 데이터, 다른 저장소는 보지 못해요.

예: 사이드바에서 워크스페이스를 우클릭한 뒤 **컨테이너에서 새 에이전트: Claude Code**를 골라요. 컨테이너 표시가 붙은 새 탭이 열려요. Claude Code는 컨테이너 안 `/workspace`에서 시작해요.

## 필요한 것

- 컴퓨터에 `docker`나 `podman`이 있어야 해요(`PATH`와 `/opt/homebrew/bin`, `/usr/local/bin`에서 찾아요). 둘 다 있으면 내 사용자로 rootless로 도는 `podman`을 써요.
- 에이전트가 깔린 이미지. 다음 순서로 골라요.
  1. 워크스페이스의 `.devcontainer/devcontainer.json`에 있는 `image`. cozzle이 보여 주는 이미지 이름 그대로를 확인한 뒤에만 써요.
  2. 같은 파일의 `build.dockerfile`. cozzle이 보여 주는 `build` 명령 그대로를 확인한 뒤에만 빌드해요.
  3. **설정 › 에이전트 › 컨테이너 › 컨테이너 이미지**(`containerImage`, 내 설정 파일에만. 프로젝트 파일로는 정할 수 없어요)

  cozzle을 끌 때까지는 같은 워크스페이스의 같은 이미지·명령을 다시 묻지 않아요. **설정의 이미지 쓰기**를 고르면 저장소의 선택 대신 3번을 써요.

런타임이 없으면 메뉴 항목이 **docker 또는 podman이 필요해요**와 함께 꺼져 있어요. 이미지가 없으면 **설정에서 컨테이너 이미지를 정하세요**가 나와요.

## 시작과 끝

1. 사이드바에서 워크스페이스(또는 worktree)를 우클릭해요.
2. **컨테이너에서 새 에이전트: Claude Code** 또는 **컨테이너에서 새 에이전트: Codex**를 골라요.
3. 탭이 컨테이너를 돌려요. 에이전트가 끝나면 컨테이너 안 셸이 남아요.
4. 탭을 닫으면 컨테이너를 멈춘 뒤 지워요. cozzle을 끌 때도 같아요. 컨테이너 탭은 다음에 켤 때 복원하지 않아요.

조직 정책이 컨테이너를 강제하면 **새 worktree에서 Claude Code**, **새 worktree에서 Codex**도 에이전트를 컨테이너에서 띄워요.

런타임이 컨테이너를 띄우지 못하면(이미지가 없거나 런타임이 꺼져 있는 등) 종료 코드와 함께 **컨테이너를 시작하지 못했어요** 알림이 와요. 런타임이 낸 메시지는 터미널에 있어요.

## 무엇이 막히나

| | 컨테이너 안 |
|---|---|
| 워크스페이스 폴더(또는 worktree) | `/workspace`에 읽기·쓰기로 연결 |
| 내 컴퓨터에서 프로그램을 돌릴 수 있는 Git 설정 | 읽기 전용(아래 참고) |
| 홈 폴더, SSH 키, SSH 에이전트 | 연결·전달하지 않음 |
| docker·podman 소켓 | 연결하지 않음 |
| 사용자 | 내 사용자 id와 그룹 id. 만든 파일의 주인이 그대로 |
| 권한 | 모든 capability 제거, `no-new-privileges` |
| 네트워크 | 기본은 켬(에이전트가 API를 써야 함). **컨테이너 네트워크 › 끔**으로 꺼요 |

홈 폴더 자체이거나 홈 폴더를 품은 워크스페이스는 거절해요.

에이전트 API 호스트만 허용하는 설정은 없어요. 런타임에 호스트 허용 목록 기능이 없어서예요.

## 한 번만 로그인

cozzle은 인증 파일을 컨테이너에 복사하지 않아요. 처음 한 번은 새 컴퓨터에서처럼 컨테이너 안에서 로그인하세요(Claude Code는 처음 켤 때 물어요). 로그인은 컨테이너 홈(`/home/cozzle`)으로 연결한 이름 있는 볼륨 `cozzle-home-<id>`에 남아요. 볼륨은 저장소마다 하나예요. 그 저장소의 worktree들이 함께 써요. 탭을 닫아도 볼륨은 남아요.

로그인을 지우려면 런타임으로 볼륨을 지워요. 예: `docker volume ls` 뒤 `docker volume rm cozzle-home-<id>`.

## devcontainer.json은 믿지 않아요

저장소의 `.devcontainer/devcontainer.json`에서는 `image`, `build.dockerfile`, `build.context`만 읽어요. 수명 주기 명령(`initializeCommand`, `postCreateCommand` 등), `mounts`, `runArgs`, `privileged`, `capAdd`, `securityOpt`, `features`, `containerEnv`, `build.args`는 쓰지 않아요. 저장소 밖(링크를 거친 경우 포함)의 Dockerfile이나 빌드 컨텍스트는 무시해요.

## 컨테이너 안의 Git

에이전트는 컨테이너 안에서 저장소 기록을 읽을 수 있어요(`git log`, `git diff`, `git status`). 하지만 `.git` 폴더는 읽기 전용이라 커밋, 브랜치 바꾸기, stash는 할 수 없어요. 커밋은 내 컴퓨터에서 해요. 변경 사항 패널에서 하거나 컨테이너 밖의 에이전트에게 맡겨요.

이유: 내 컴퓨터의 `git`은 `.git` 안의 모든 것을 믿어요. 컨테이너가 거기에 쓸 수 있으면 설정, 훅, `commondir` 가리킴, 하위 모듈 정보를 심을 수 있어요. 그러면 다음에 내 컴퓨터에서 `git`을 쓸 때 심어 둔 프로그램이 돌 수 있어요. worktree에서는 원래 저장소의 `.git` 폴더도 같은 경로에 읽기 전용으로 연결해요. cozzle이 뒤에서 부르는 `git`은 훅, fsmonitor, 전송 도우미를 돌리지 않아요.

작업 파일은 에이전트가 바꿀 수 있어요. 내 컴퓨터에서 도는 에이전트와 같아요.

## 작업 중·기다림 상태와 권한 카드

컨테이너 안의 Claude Code도 내 컴퓨터에서처럼 훅으로 상태를 알려요. 탭에 작업 중·기다림·완료가 보여요. [차례 뒤에 남은 백그라운드 일](AI-Agents-ko.md#백그라운드-명령과-모니터)도 보여요. 권한 요청은 카드로 나와요. cozzle은 작은 전달 프로그램(`/opt/cozzle/cozzle-hook`, 어느 이미지에서나 도는 정적 Linux 프로그램)을 컨테이너에 연결해요. Claude Code에는 `--settings`로 넘겨요. 저장소의 훅 설정은 여기에 쓰지 않아요.

- Linux에서는 그 컨테이너에만 연결한 소켓 파일(`/run/cozzle.sock`)로 cozzle과 이야기해요. 네트워크가 꺼져 있어도 돼요.
- macOS에서는 docker와 podman이 가상 머신 안에서 컨테이너를 돌려요. 소켓 파일은 넘길 수 없어요. 그래서 런타임의 호스트 이름으로 cozzle의 로컬 포트에 닿아요. **컨테이너 네트워크 › 켬**이어야 해요.
- 어느 쪽이든 컨테이너는 그 탭에서만, 훅 이벤트에만 쓸 수 있는 토큰을 받아요. 브라우저, 다른 탭, 파일, 설정은 다룰 수 없어요. 토큰은 탭을 닫으면 끝나요.
- 이벤트의 경로(대화 기록, 작업 폴더)는 컨테이너 안 파일을 가리켜요. 그래서 cozzle은 이 경로를 버려요.
- 컨테이너 안의 Codex는 다른 터미널 탭처럼 활동, 벨, 터미널 알림이 보여요.

## 한계

- macOS와 Linux만 지원해요.
- 컨테이너 탭은 껐다 켜면 복원되지 않아요.
- 컨테이너 안에서는 `cozzle` 명령을 쓸 수 없어요.
- macOS에서 네트워크를 끄면 상태와 카드가 나오지 않아요.
- **권한 확인 없이 실행**은 컨테이너 안에서 적용되지 않아요. 그 안의 권한 요청은 모두 카드로 떠요.

## 정책

조직은 `agentContainers` 키로 컨테이너를 끄거나 강제할 수 있어요. [조직에서 쓰기](For-Organizations-ko.md)를 보세요.
