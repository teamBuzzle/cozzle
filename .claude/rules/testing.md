# 확인·테스트 규칙

- 화면 캡처는 쓰지 않는다(screencapture, ScreenCaptureKit, CGWindowListCreateImage, 화면 기록 권한 요청 모두). 대신:
  - 단위 테스트, 디버그 빌드의 `COZZLE_TEST_INPUT` 상태 덤프(JSON), 로그로 확인한다.
  - 화면 그림이 꼭 필요하면 `shot` 기능으로 앱이 자기 프레임을 PNG로 그리게 한다.
- 사용자가 띄운 cozzle 프로세스와 그 터미널 호스트는 절대 끄지 않는다. 이 개발 세션이 그 안에서 돌고 있을 수 있다. 직접 띄운 프로세스만 그 pid로 끈다.
- 시험 스크립트는 `scripts/check-lib.sh`를 읽어 실패·중단에도 띄운 앱·웹 서버·그 시험의 터미널 호스트(시험 XDG_RUNTIME_DIR 소켓 기준)를 끈다. 남은 것은 `scripts/clean-dev.sh`로 본다.
- 시험용 앱은 격리한 HOME·XDG_RUNTIME_DIR로 뒤에서 띄운다(`open -g -n` 또는 직접 실행). 앞으로 가져오지 않는다.
- 진짜 저장소에 커밋·푸시·fetch하지 않는다. 임시 저장소와 로컬 bare 원격을 쓴다.
- 실제 Claude 세션을 `--resume`하지 않는다. 소리·마이크 시험을 하지 않는다. 사용자 설정을 지우지 않고 `tccutil reset`을 하지 않는다.
- README·위키에 넣는 화면 사진은 영어 UI, 가짜 예제 프로젝트로 찍고, 올리기 전에 모든 사진에 민감한 정보(실제 경로·이메일·토큰·저장소 이름)가 없는지 직접 본다.
- 끝났다고 말하기 전에 `cargo build --release`와 `cargo test --release`가 통과해야 한다. 앱에서 직접 확인하지 못한 것은 그렇다고 적는다.
