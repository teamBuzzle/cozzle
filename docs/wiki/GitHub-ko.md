---
type: Guide
title: "풀 리퀘스트와 이슈 (GitHub, GitLab, Gitea, Forgejo)"
description: "변경 사항 패널에서 GitHub·GitLab·Gitea·Forgejo의 풀 리퀘스트(머지 리퀘스트), 검사, 리뷰 댓글을 다루는 법이에요. 풀 리퀘스트 만들기와 병합, 에이전트에 넘기기, 이슈에서 에이전트를 대기열로 시작하기를 설명해요."
tags: [git, github, gitlab, gitea, agents]
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-03T09:00:00Z" }
sources:
  - id: github
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github.rs
    title: "src/github.rs"
  - id: view
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/github_view.rs
    title: "src/github_view.rs"
  - id: forge
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/forge.rs
    title: "src/forge.rs"
  - id: gitlab
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/gitlab.rs
    title: "src/gitlab.rs"
  - id: gitea
    resource: https://github.com/teamBuzzle/cozzle/blob/main/src/gitea.rs
    title: "src/gitea.rs"
---

[English](GitHub.md) | 한국어

# 풀 리퀘스트와 이슈

저장소를 GitHub, GitLab, Gitea, Forgejo에 두고 쓰는 분을 위한 페이지예요. 변경 사항 패널에서 할 수 있는 일은 이래요.

- 브랜치의 풀 리퀘스트(GitLab에서는 머지 리퀘스트) 보기
- 실패한 검사와 리뷰 댓글을 에이전트에 넘기기
- 이슈에서 에이전트 시작하기

cozzle은 내가 이미 설치해 로그인해 둔 명령줄 도구를 써요. GitHub는 `gh`, GitLab은 `glab`, Gitea와 Forgejo는 `tea`예요. cozzle에 따로 로그인하지 않아요. cozzle은 토큰도 읽지 않아요.[^github] 도구가 없거나 그 서버에 로그인돼 있지 않으면 패널에 **gh 설치 후 로그인해 주세요**(또는 `glab`, `tea`)가 보여요.

## 되는 호스트

cozzle은 브랜치 원격(없으면 `origin`)의 주소에 있는 이름으로 호스트를 정해요.[^forge]

| 호스트 | 알아보는 법 | 풀 리퀘스트·검사·이슈 | 리뷰 댓글 | 실패한 작업 로그 | Git 그래프 링크 |
|---|---|---|---|---|---|
| GitHub, GitHub Enterprise | `github.com`, `gitHosts`에 적은 호스트 | `gh` | ✓ | ✓ (Actions) | ✓ |
| GitLab (gitlab.com과 자체 설치) | `gitlab.com`, `gitHosts`에 적은 호스트 | `glab` | ✓ (해결하지 않은 토론) | ✓ (작업 로그) | ✓ |
| Gitea, Forgejo | `gitea.com`, `codeberg.org`, `gitHosts`에 적은 호스트 | `tea` (`tea api`가 있는 버전) | – | – | ✓ |
| Bitbucket Cloud, Bitbucket Data Center | `bitbucket.org`, `bitbucket.`으로 시작하는 호스트 | – | – | – | ✓ |
| 그 밖의 서버(SSH나 HTTPS로 쓰는 일반 git) | – | – | – | – | – |

클론, 가져오기, 올리기, 그래프와 다른 모든 Git 기능은 어느 원격에서나 돼요. 다른 포트의 SSH(`ssh://git@host:2222/group/repo.git`)와 포트를 붙인 HTTPS도 돼요.

이름만으로 무엇을 돌리는지 알 수 없는 자체 설치 서버는 내 설정 파일(`~/.config/cozzle/settings.json`)의 `gitHosts`에 적어요. 값은 `github`, `gitlab`, `bitbucket`(Data Center), `gitea`, `forgejo`, 또는 일반 git으로 다루려면 `none`이에요. cozzle이 어떤 도구를 부를지 정하는 값이라 프로젝트의 `.cozzle/settings.json`으로는 정할 수 없어요.

```json
{ "gitHosts": { "git.example.com": "gitlab", "code.example.org": "forgejo" } }
```

- **GitLab**: `glab`이 그 호스트에 로그인돼 있어야 해요(`glab auth login --hostname git.example.com`). cozzle은 `glab api --hostname <호스트>`로 GitLab REST API를 불러요. 하위 그룹(`group/subgroup/repo`)도 돼요.
- **Gitea와 Forgejo**: `tea`에 URL이나 SSH 호스트가 원격 호스트와 같은 로그인이 있어야 해요(`tea login add`). cozzle은 `tea logins list`에서 로그인 이름만 읽어요. 토큰은 나오지 않아요. 그 이름으로 `tea api -l <로그인>`을 불러요. **내게 할당**은 그 로그인의 사용자 이름을 써요.
- **Bitbucket**에는 풀 리퀘스트 카드와 이슈 목록이 없어요. 공식 명령줄 도구가 없기 때문이에요. cozzle은 토큰을 보관하지 않아요. Git 그래프에서 커밋·브랜치·태그를 Bitbucket에서 여는 것은 돼요.

## 풀 리퀘스트 카드

변경 사항 패널을 열어요. 브랜치의 원격이 위 표에서 도구가 있는 호스트면 저장소 도구 줄 아래 카드에 지금 브랜치의 풀 리퀘스트가 보여요.[^view]

- 번호(GitLab은 `!12`), 제목, 상태(**열림**, **초안**, **병합됨**, **닫힘**). 제목을 누르면 브라우저 탭에서 풀 리퀘스트를 열어요.
- 검사: 통과·실패·진행 중 개수.
- 리뷰 결정(**승인됨**, **변경 요청**, **리뷰 필요**)과 해결하지 않은 리뷰 댓글 수.

풀 리퀘스트가 없으면 **풀 리퀘스트 없음**과 **PR 만들기**가 보여요(GitLab은 **머지 리퀘스트 없음**과 **MR 만들기**).

### 동작

| 동작 | 하는 일 |
|---|---|
| **PR 만들기** | 브랜치 커밋으로 제목과 설명을 채운 양식을 열어요. **기준** 브랜치와 **초안**을 정할 수 있어요. **PR 만들기**를 누르면 양식을 연 브랜치를 올린 뒤 풀 리퀘스트를 열어요. 그사이 다른 브랜치로 옮겼으면 멈춰요. GitHub에서는 `gh pr create`를, GitLab과 Gitea에서는 `glab api`나 `tea api`를 써요. **초안**은 GitLab에서 `Draft:`, Gitea와 Forgejo에서 `WIP:` 제목이 돼요. 다른 저장소로 올라갔으면(`remote.pushDefault`, `pushurl`) 풀 리퀘스트를 열지 않아요. 그 사실을 알려 줘요. |
| **파일** | 풀 리퀘스트가 바꾼 파일 목록이에요. 파일을 누르면 패널의 비교 보기로 열려요. 해결하지 않은 리뷰 댓글이 그 줄 아래 보여요. 다른 비교 보기처럼 내 줄 댓글을 달아 보낼 수도 있어요. |
| **실패한 검사를 에이전트에** | 실패한 작업마다 로그 끝부분(GitHub는 `gh run view --log-failed`, GitLab은 작업 로그, 잘라 냄. Gitea와 Forgejo는 실패한 검사 이름만)을 읽어 짧은 지시와 함께 그 worktree에서 일하는 에이전트에, 없으면 워크스페이스에서 보고 있는 에이전트에 입력해요. 그사이 워크스페이스가 닫혔으면 이 저장소가 없는 워크스페이스로는 보내지 않아요. |
| **리뷰 댓글을 에이전트에** | 해결하지 않은 리뷰 댓글을 파일·줄과 함께 같은 방법으로 보내요. |
| **병합** | 그 자리에서 한 번 더 물어요: **#n을 기준 브랜치에 병합할까요?** 병합 방식은 저장소의 설정(스쿼시, 병합 커밋, 리베이스)을 따라요. 브랜치 끝이 내가 본 커밋 그대로일 때만 병합해요. 새 커밋이 올라오면 질문이 닫혀요. |

로그와 댓글은 데이터로 표시해 보내요. 에이전트에게는 고쳐서 커밋까지만 하라고 적어요. 올리기·풀 리퀘스트 답글·병합은 하지 말라고 해요.

### 언제 새로 읽나

API 한도는 내 모든 세션이 나눠 써요. 그래서 카드는 호스트에 되도록 적게 물어요.

- GitHub는 요청 한 번에 풀 리퀘스트, 검사, 리뷰 스레드, 병합 설정을 함께 읽어요. GitLab은 작은 요청 네 번(프로젝트, 브랜치의 머지 리퀘스트, 커밋 상태, 토론), Gitea와 Forgejo는 세 번(저장소, 풀 리퀘스트, 커밋 상태)이에요.
- 창이 앞으로 올 때(15초에 한 번까지), 올리기나 다른 Git 동작, 카드 동작 뒤(5초에 한 번까지)에 새로 읽어요.
- 진행 중인 검사는 1분에 한 번까지 확인해요. 창이 앞에 있을 때, 변경 사항 패널이 열린 동안에만 확인해요. GitHub에서는 이 요청이 조건부(`If-None-Match`)예요. 바뀐 게 없으면 한도를 쓰지 않아요. 다른 호스트에서는 커밋 상태를 다시 읽어요.
- 그 밖에는 주기적으로 묻지 않아요.

## 이슈

변경 사항 패널 끝의 **이슈**에 저장소의 열린 이슈가 보여요. **내게 할당**과 **열린 전체** 가운데 고를 수 있어요. 검색 칸에 적은 뒤 Enter를 누르면 걸러져요. 이슈를 누르면 브라우저 탭에서 열어요.

이슈에서 **시작**을 누르면:

1. 다른 에이전트 worktree처럼 저장소 옆에 `issue-<번호>-<제목 단어>`(영문자와 숫자만) worktree와 브랜치를 만들어요.
2. 그곳에 `#<번호>` 이름의 터미널 탭을 열어요.
3. 기본 에이전트(**실행 중인 에이전트가 없을 때** 설정, **매번 묻기**면 Claude Code)를 이슈 제목·본문·링크로 만든 프롬프트와 함께 시작해요.

이렇게 시작한 에이전트는 에이전트 한도(4개, 조직의 `fanOut` 정책이 더 낮으면 그 값, 0이면 꺼짐)에 들어가요. 넘는 이슈는 목록 아래 대기열에서 기다려요. **취소**로 뺄 수 있어요. 실행 중인 에이전트가 첫 차례를 마치거나, 끝나거나, 탭이 닫히면 기다리던 이슈가 시작돼요.

이슈 에이전트가 마치면 그 이슈가 **마침** 아래에 **PR 만들기**와 함께 보여요. 누르면 그 worktree에서 설명에 `Refs #<번호>`를 넣은 양식이 열려요. 병합해도 이슈가 저절로 닫히지 않아요.

## 에이전트용 명령

cozzle 터미널의 에이전트는 `gh`, `glab`, `tea`를 반복해 부르지 않아도 같은 정보를 읽을 수 있어요. [cozzle 명령](Cozzle-CLI-ko.md#github)을 보세요.

```
cozzle pr status
cozzle pr checks
cozzle pr comments
cozzle issue list [--mine] [--search <text>]
cozzle issue start <number>
cozzle issue queue
```

## 한계

- 브랜치의 원격(없으면 `origin`)만 봐요. [되는 호스트](#되는-호스트)에 있는 호스트만 알아봐요. 포크에서 다른 저장소로 보낸 풀 리퀘스트는 보이지 않아요.
- 자체 설치한 GitHub Enterprise, GitLab, Gitea, Forgejo 서버는 `gitHosts`에 적어야 해요. cozzle은 호스트 이름으로 짐작하지 않아요. 원격 주소는 저장소가 정해요. `gh`·`glab`·`tea`는 받은 호스트로 토큰을 보낼 수 있어요. 예전에는 모르는 호스트를 모두 GitHub Enterprise로 봤어요.
- GitLab 검사는 머지 리퀘스트 끝 커밋의 커밋 상태예요. 다른 커밋에서 도는 병합 결과 파이프라인은 여기 보이지 않아요.
- Gitea와 Forgejo에서는 최근에 바뀐 풀 리퀘스트 50개 안에서 찾아요. 리뷰 댓글과 리뷰 결정은 읽지 않아요.
- 풀 리퀘스트 비교는 마지막으로 가져온 기준 브랜치(`<원격>/<기준>`)와 견줘요. 오래돼 보이면 먼저 가져오기를 하세요.
- 리뷰 댓글은 지금 비교에서 가리키는 줄에 보여요. 사라진 줄의 댓글도 **리뷰 댓글을 에이전트에**로는 보내요.

[^github]: [src/github.rs](../../src/github.rs)
[^view]: [src/github_view.rs](../../src/github_view.rs)
[^forge]: [src/forge.rs](../../src/forge.rs), [src/gitlab.rs](../../src/gitlab.rs), [src/gitea.rs](../../src/gitea.rs)
