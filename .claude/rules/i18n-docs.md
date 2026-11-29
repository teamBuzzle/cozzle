# 화면 글·문서 규칙

- 화면에 보이는 글은 모두 `locales/*.json` 8개 언어에 같은 키로 넣는다(테스트가 빠진 키를 잡는다). 코드에 글을 박지 않는다.
- 화면 글은 짧고 간결하게. 줄글 설명은 넣지 않고, 꼭 필요한 말만 한두 마디로 쓴다.
- 에이전트에게 주입되는 `src/agent_guide.md`는 영어로, `.claude/skills/agent-prompt/SKILL.md`를 따른다. 에이전트가 쓰는 기능(CLI 명령·동작)을 바꾸면 같은 커밋에서 고친다.
- 위키는 `docs/wiki`에 영어·한국어(`*-ko.md`) 두 쪽을 함께 고치고 `docs/wiki/log.md`에 적는다. 올리기는 `.claude/skills/cozzle-wiki/scripts/publish.py docs/wiki <wiki-checkout>`.
- README는 8개 언어(`README*.md`)를 함께 고친다. 설치 스크립트(`scripts/install.sh`) 출력은 영어다.
