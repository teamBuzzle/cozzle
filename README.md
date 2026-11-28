# Cozzle

버즐 팀을 위한 에이전트 개발 환경(ADE). 이름은 code + puzzle.

- 좌측: 워크스페이스와 탭 목록
- 가운데: 터미널, 브라우저, Git 그래프 탭
- 우측: 파일·소스 제어·검색·세션, 알림·설정
- 하단: Claude·Codex 모델과 사용량, 현재 탭의 작업 디렉터리

Rust + [gpui](https://www.gpui.rs/). macOS·Windows·Linux 지원 목표.

```sh
cargo run -- <폴더> [<폴더> ...]
```

배포용 macOS 앱은 `cargo install cargo-bundle` 후 `cargo bundle --release`로 만든다(`target/release/bundle/osx/Cozzle.app`).

## 라이선스

MIT. [LICENSE](LICENSE) 참고.
