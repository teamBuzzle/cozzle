# 이름 규칙

- 주석·커밋 메시지·문서·UI 글·릴리스 노트에 다른 제품·브랜드 이름을 비교나 참고로 쓰지 않는다. 다른 편집기·터미널·브라우저·Git 도구·ADE 이름이 모두 해당한다. "흔한 편집기처럼" "흔한 터미널 기본값"처럼 일반 표현으로 쓴다.
  - 왜: 공개 저장소라 다른 제품을 베낀 흔적으로 읽히고, 이력에서 지우려면 기록을 다시 써야 한다.
- 기능상 꼭 필요한 이름은 쓴다: Claude Code, Codex, GitHub, macOS·Linux·Windows, Ghostty(터미널 엔진·설정 읽기), Gravatar, 의존성 패키지 이름, 실제로 부르는 명령(`git`, `gh`, `curl`).
- 제품 이름은 소문자 `cozzle`이다. 앱은 `cozzle.app`. 바꾸지 않는 것: 키체인 서비스 "Cozzle Browser Login", Windows WebView2 폴더 "Cozzle", winget id `teamBuzzle.Cozzle`, Rust 타입 이름, 위키 파일 `Cozzle-CLI*`.
- 커밋 전에 `git diff --cached`에서 브랜드 이름이 새로 들어갔는지 확인한다.
