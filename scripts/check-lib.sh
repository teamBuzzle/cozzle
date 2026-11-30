# scripts/check-*.sh가 함께 쓰는 정리. `tmp=$(mktemp -d)` 바로 뒤에 `. "$root/scripts/check-lib.sh"`로 읽는다.
# 띄운 앱(`pid`), 웹 서버(`server`), 터미널 호스트를 스크립트가 끝나거나 실패·중단돼도 끄고 `tmp`를 지운다.
# 터미널 호스트는 앱의 자식으로 남지 않으므로(앱이 끝나면 부모가 1이 된다), 이 시험의 XDG_RUNTIME_DIR(`$tmp/run`)에
# 소켓을 연 프로세스만 찾아 끈다. 사용자가 띄운 cozzle과 그 호스트는 소켓 자리가 달라 걸리지 않는다.

# 이 시험의 `$tmp/run` 아래 유닉스 소켓을 쥔 프로세스.
host() { lsof -U -F pn 2>/dev/null | awk -v s="$tmp/run/" '/^p/ { p = substr($0, 2) } /^n/ && index($0, s) { print p }' | sort -u; }

check_cleanup() {
  trap - EXIT HUP INT TERM
  if [ -n "${pid-}" ]; then
    pkill -P "$pid" 2>/dev/null || true
    kill "$pid" 2>/dev/null || true
  fi
  if [ -n "${server-}" ]; then kill "$server" 2>/dev/null || true; fi
  for h in $(host); do kill "$h" 2>/dev/null || true; done
  rm -rf "$tmp"
}
trap check_cleanup EXIT
# 신호로 끝나도 EXIT 정리가 돌도록 exit로 바꾼다.
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
