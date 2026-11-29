# CLAUDE.md

cozzle은 Buzzle 팀의 ADE(Agentic Development Environment)다. Rust + gpui로 만든 창 하나에서 사용자와 Claude Code·Codex가 터미널·브라우저·Git·파일을 함께 쓴다. 공개 저장소(teamBuzzle/cozzle, MIT)다.

## 작업 전에

`.claude/rules/`의 규칙은 매번 지킨다. 어기는 변경은 끝난 것으로 치지 않는다.

| 규칙 | 언제 |
|---|---|
| `.claude/rules/naming.md` | 주석·커밋 메시지·문서·UI 글을 쓸 때마다 |
| `.claude/rules/security.md` | 파일·프로세스·네트워크·저장소 설정·비밀을 다룰 때 |
| `.claude/rules/testing.md` | 확인·테스트·앱 실행을 할 때 |
| `.claude/rules/i18n-docs.md` | 화면 글·기능 동작이 바뀔 때 |
| `.claude/rules/git-release.md` | 커밋·푸시·릴리스할 때 |

에이전트에게 주입되는 글(`src/agent_guide.md`)은 `.claude/skills/agent-prompt/SKILL.md`, 위키(`docs/wiki`)는 `.claude/skills/cozzle-wiki/SKILL.md`를 따른다.

## 명령

```sh
cargo build --release          # 앱(cozzle)과 CLI(cozzle-cli)
cargo test --release           # 단위 테스트 + tests/pty_host.rs
scripts/bundle-dev.sh [release] # macOS 개발용 cozzle.app (서명·아이콘·알림 확인용)
sh -n scripts/install.sh       # 설치 스크립트 문법 확인
gh workflow run release.yml -R teamBuzzle/cozzle   # 릴리스(버전·태그·빌드·게시를 워크플로가 한다)
```

## 코드 탐색 MCP

`.mcp.json`에 두 서버가 등록돼 있다. 저장소 루트에서 Claude Code를 켜면 함께 뜬다.

- `rust-analyzer`: 정의·참조·타입 정보(hover)·심볼·진단(`cargo check`)·이름 바꾸기. 위치가 정확해야 하는 일에 쓴다. 줄·칸은 0부터 센다.
- `codemap-search`: 무엇을 하는 코드인지 모를 때 찾기(BM25 검색, 호출 관계가 붙은 결과)와 `read`·`grep`·`find`. 처음엔 `initial_instructions`를 한 번 부른다. 색인은 `.codemap/`에 생기며 커밋하지 않는다.

설치(한 번):

```sh
rustup component add rust-analyzer
cargo install --locked rust-analyzer-mcp@0.4.0 codemap-search@1.1.0
```

## 구조

- `src/main.rs` 시작, `src/app.rs` 창 전체(왼쪽 워크스페이스·탭, 가운데 탭 줄, 오른쪽 패널, 상태 줄). 큰 화면 조각은 `src/*_view.rs`로 나눈다.
- 터미널: gpui-cn의 Ghostty 엔진. 기본은 `cozzle-cli pty-host`가 터미널을 들고 있어 앱을 다시 켜도 이어진다(`src/pty_*.rs`).
- 에이전트: `src/sessions.rs`(세션 기록 찾기), `src/subagents.rs`, `src/agent_state.rs`, `src/ai_edits.rs`, `src/usage.rs`(statusLine으로 받은 사용량).
- Git: `src/workspace.rs`(상태·안전한 git 호출), `src/git_ops.rs`(그래프 동작), `src/graph*.rs`, `src/avatar.rs`.
- 브라우저: `src/browser*.rs`(WKWebView), 저장된 로그인 `src/logins*.rs`.
- 설정: `src/settings.rs`(사용자 파일 + 허용 목록만 받는 프로젝트 `.cozzle/settings.json`).
- 업데이트: `src/update.rs`, `src/update/install.rs`. CLI: `src/bin/cozzle-cli.rs`, 앱 제어 명령 `src/commands.rs`·`src/ipc.rs`.
- 화면 글: `src/i18n.rs` + `locales/*.json`(8개 언어).

## 코드

- 주석은 기존처럼 한국어 평서문으로, 왜 그렇게 하는지만 짧게 쓴다.
- 이미 있는 도우미·패턴을 먼저 찾아 쓴다. 요청하지 않은 기능·추상화는 더하지 않는다.
- 논리가 있는 변경에는 실패하면 드러나는 단위 테스트를 하나 남긴다.
- 사용자 앞에 보이는 동작을 바꾸면 위키(EN·KO)와 `docs/wiki/log.md`를 같은 커밋에서 고친다.
