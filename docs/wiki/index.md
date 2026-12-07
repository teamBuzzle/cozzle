---
okf_version: "0.3"
title: "cozzle wiki"
description: "How to install, use and review cozzle, the Buzzle team's agent development environment, in English and Korean; use it for questions about cozzle features, the cozzle CLI, settings, security and releases."
license: MIT
---

# cozzle wiki

English pages are the default. Each page has a Korean version with the suffix `-ko`.

## Guides

* [cozzle](Home.md) - Overview of cozzle, the Buzzle team's agent development environment, and the table of contents of this wiki.
* [Getting started](Getting-Started.md) - How to install or build cozzle, open the first workspace, and how session restore works.
* [Workspaces and tabs](Workspaces-and-Tabs.md) - How to work with workspaces, tab types, the split view and the sidebar width.
* [Right panel](Side-Panels.md) - The Files, Source Control, Search, Agent and Notifications sections of the right panel.
* [Terminal](Terminal.md) - How to use terminal tabs: keys, find in the terminal, and terminal settings.
* [Browser](Browser.md) - How to use browser tabs: the address bar, viewport sizes, staying signed in, dialogs, extensions and developer tools.
* [Git graph](Git-Graph.md) - How to read the Git graph tab, check out branches and commits, create branches and search commits.
* [Pull requests and issues (GitHub, GitLab, Gitea)](GitHub.md) - The branch's pull request (GitHub, GitLab, Gitea, Forgejo), checks and review comments in the Git panel, creating and merging pull requests, sending failures and comments to an agent, and starting agents from issues.
* [File editor](File-Editor.md) - How to open, edit and save files in editor tabs.
* [Agents in containers](Agent-Containers.md) - How to run Claude Code or Codex in an isolated docker or podman container that sees only the workspace folder, what is isolated, how to log in once, and what does not work there.
* [AI agents](AI-Agents.md) - How cozzle works with Claude Code and Codex: the added guide, subagents, permissions, keeping awake and the usage display.
* [FAQ and troubleshooting](FAQ.md) - Fixes for common cozzle problems, listed by symptom, and the known limitations.

## Reference

* [cozzle CLI](Cozzle-CLI.md) - Reference for every cozzle command that controls the app from a cozzle terminal.
* [Keyboard shortcuts](Keyboard-Shortcuts.md) - Every cozzle keyboard shortcut for macOS, Windows and Linux, and the macOS menu bar.
* [Settings](Settings.md) - Every cozzle setting with its default value, the settings file and the other files cozzle uses.
* [Platform support](Platform-Support.md) - What works on macOS, Linux and Windows, and why the rest is macOS-only.

## Policies

* [Security and privacy](Security-and-Privacy.md) - What cozzle sends over the network, what it keeps on disk, how the CLI channel is protected, and the license terms.
* [Reliability and supply chain](Reliability-and-Supply-Chain.md) - Which automated checks run on cozzle's code, dependencies and releases (3-OS build and test, Clippy, cargo-deny with RustSec, CodeQL, OpenSSF Scorecard, Dependabot, signed releases), and how to verify a download.
* [Enterprise and security review](Enterprise-and-Security-Review.md) - One page for a company security questionnaire: what cozzle sends and where, what it stores, admin controls, supply chain evidence and how to verify a download, vulnerability handling, licenses, and the known limitations.
* [For organizations](For-Organizations.md) - Managed policy (macOS profile, Windows registry, Linux file), the local audit log and its schema, proxy and company root certificates.
* [Feedback and issues](Feedback-and-Issues.md) - How to report bugs, request features, ask questions and report security problems, and what the issue labels mean.
* [Releases and versioning](Releases-and-Versioning.md) - For team members: when releases are made, how versions are chosen, and the commit message format.

## Korean pages

* [홈](Home-ko.md) - 버즐 팀의 에이전트 개발 환경 cozzle을 소개하고 이 위키의 목차를 보입니다.
* [시작하기](Getting-Started-ko.md) - cozzle을 설치하거나 빌드하고, 첫 워크스페이스를 열고, 세션 복원이 동작하는 방식을 다룹니다.
* [워크스페이스와 탭](Workspaces-and-Tabs-ko.md) - 워크스페이스, 탭 종류, 화면 나누기, 사이드바 넓이를 다루는 법입니다.
* [오른쪽 패널](Side-Panels-ko.md) - 오른쪽 패널의 파일, 소스 제어, 검색, 에이전트, 알림 구역을 설명합니다.
* [터미널](Terminal-ko.md) - 터미널 탭의 키, 터미널 안 찾기, 터미널 설정을 다룹니다.
* [브라우저](Browser-ko.md) - 브라우저 탭의 주소 칸, 화면 크기, 로그인 유지, 대화상자, 확장, 개발자 도구를 다룹니다.
* [Git 그래프](Git-Graph-ko.md) - Git 그래프 탭을 읽고, 브랜치·커밋을 체크아웃하고, 브랜치를 만들고, 커밋을 찾는 법입니다.
* [풀 리퀘스트와 이슈 (GitHub, GitLab, Gitea)](GitHub-ko.md) - Git 패널에서 GitHub·GitLab·Gitea·Forgejo 브랜치의 풀 리퀘스트·검사·리뷰 댓글을 보고, 풀 리퀘스트를 만들고 병합하고, 실패와 댓글을 에이전트에 보내고, 이슈에서 에이전트를 시작하는 법입니다.
* [파일 편집기](File-Editor-ko.md) - 편집 탭에서 파일을 열고 고치고 저장하는 법입니다.
* [컨테이너 안의 에이전트](Agent-Containers-ko.md) - Claude Code·Codex를 워크스페이스 폴더만 보이는 docker·podman 컨테이너에서 돌리는 법, 무엇이 막히는지, 한 번 로그인하는 법, 그 안에서 안 되는 것을 다룹니다.
* [AI 에이전트](AI-Agents-ko.md) - cozzle이 Claude Code·Codex와 함께 동작하는 방식: 붙이는 안내, 서브에이전트, 권한, 잠자기 막기, 사용량 표시를 다룹니다.
* [자주 묻는 질문·문제 해결](FAQ-ko.md) - 증상별 cozzle 문제 해결 방법과 알려진 한계를 정리합니다.
* [cozzle 명령](Cozzle-CLI-ko.md) - cozzle 터미널에서 앱을 다루는 cozzle 명령 전체 레퍼런스입니다.
* [단축키](Keyboard-Shortcuts-ko.md) - macOS·Windows·Linux의 cozzle 단축키 전체와 macOS 메뉴 막대를 정리합니다.
* [설정](Settings-ko.md) - cozzle 설정 항목과 기본값, 설정 파일, cozzle이 쓰는 그 밖의 파일을 정리합니다.
* [지원 플랫폼](Platform-Support-ko.md) - macOS, Linux, Windows에서 되는 것과 macOS에서만 되는 기능의 까닭.
* [보안과 개인정보](Security-and-Privacy-ko.md) - cozzle이 네트워크로 보내는 것, 디스크에 남기는 것, CLI 통로를 지키는 방식, 라이선스 조건을 정리합니다.
* [신뢰성과 공급망](Reliability-and-Supply-Chain-ko.md) - cozzle의 코드, 의존성, 릴리스에 도는 자동 검사(3개 OS 빌드·테스트, Clippy, cargo-deny와 RustSec, CodeQL, OpenSSF Scorecard, Dependabot, 서명된 릴리스)와 받은 파일 확인 방법.
* [기업 보안 검토](Enterprise-and-Security-Review-ko.md) - 회사 보안 설문에 한 페이지로 답하는 문서: cozzle이 무엇을 어디로 보내는지, 무엇을 저장하는지, 관리자 제어, 공급망 증거와 다운로드 확인, 취약점 대응, 라이선스, 알려진 한계.
* [조직에서 쓰기](For-Organizations-ko.md) - 관리 정책(macOS 프로필, Windows 레지스트리, Linux 파일), 로컬 감사 기록과 형식, 프록시와 회사 루트 인증서.
* [제보와 이슈](Feedback-and-Issues-ko.md) - 버그 제보, 기능 요청, 문의, 보안 문제 제보 방법과 이슈 라벨의 뜻을 정리합니다.
* [릴리스와 버전](Releases-and-Versioning-ko.md) - 팀원용: 릴리스가 나오는 때, 버전이 정해지는 규칙, 커밋 메시지 형식을 다룹니다.
