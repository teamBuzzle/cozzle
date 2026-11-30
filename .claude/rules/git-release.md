# Git·릴리스 규칙

- 이 저장소는 PR 없이 main에 바로 병합하고 푸시한다. 푸시 전에 `git pull --rebase`로 원격을 받는다.
- 커밋 메시지는 Conventional Commits 형식에 한국어 설명(`feat(files): ...`, `fix(terminal): ...`). `Co-Authored-By` 줄은 넣지 않는다.
- 훅을 우회하지 않는다(`--no-verify`, `core.hooksPath`, 환경 변수로 끄기 모두 금지).
- 서브에이전트는 워크트리에서 커밋만 하고, 병합(cherry-pick)·푸시는 한 곳에서 한다. 병합 뒤 빌드·테스트를 다시 돌린다.
- 서브에이전트 worktree는 main에 합친 직후 지운다(`scripts/clean-dev.sh`로 확인 뒤 `--yes`). 바뀐 파일이 있거나 쓰는 중인 worktree는 지우지 않는다.
- 릴리스는 `gh workflow run release.yml -R teamBuzzle/cozzle`. 워크플로가 커밋 종류로 버전을 올리고 태그·빌드(macOS·Linux·Windows)·게시를 한다. 원격 main이 최신인지 확인한 뒤 돌리고, 끝날 때까지 지켜본다.
- 이 저장소에는 Linear 이슈 규칙을 쓰지 않는다.
