#!/bin/sh
# 나눠 보기 경계를 양쪽으로 끌면 몫이 따라 바뀌는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-split-resize.sh
#     디버그로 빌드해 임시 HOME·XDG_RUNTIME_DIR로 뒤에서 띄우고 `COZZLE_TEST_INPUT`으로 경계를 끈 뒤
#     `dump`의 `split.ratio`를 본다. 둘째 칸에는 마우스를 쓰는 프로그램을 띄워 두고, 경계 손잡이의
#     양쪽 반(첫 칸 쪽·둘째 칸 쪽)을 눌러 앞뒤로 끈다. 오른쪽으로 나눈 것과 아래로 나눈 것 모두 본다.
#     둘째 칸 쪽 반은 둘째 칸이 손잡이를 덮어 누름을 가져가던 자리다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-split-resize: jq가 필요합니다" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out"
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$root/target/debug/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
# 앱이 띄운 터미널 호스트는 앱이 끝나도 남는다. 이 임시 폴더의 소켓을 쥔 것만 끈다.
host() { lsof -U -F pn 2>/dev/null | awk -v s="$tmp/run/" '/^p/ { p = substr($0, 2) } /^n/ && index($0, s) { print p }' | sort -u; }
trap 'kill $pid 2>/dev/null || true; for h in $(host); do kill "$h" 2>/dev/null || true; done; rm -rf "$tmp"' EXIT

dump() { printf 'wait 400\ndraw\nwait 400\ndraw\ndump %s\n' "$tmp/out/$1.json" >> "$tmp/input"; }
send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_for() {
  n=0
  until [ -s "$tmp/out/$1.json" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-split-resize: $1 상태를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
fail=0
ratio() { jq '.split.ratio' "$tmp/out/$1.json"; }
check() { # 이름 jq식
  if jq -n -e "$2" >/dev/null; then echo "ok   $1"; else echo "FAIL $1 ($2)" >&2; fail=1; fi
}
# 경계 자리(창 좌표, 정수): 두 칸 전체 자리 + 몫. 오른쪽으로 나눴으면 x, 아래로 나눴으면 y.
edge() {
  jq -r '.split | if .down then .bounds[1] + .bounds[3] * .ratio else .bounds[0] + .bounds[2] * .ratio end | floor' \
    "$tmp/out/$1.json"
}
# 경계와 엇갈리는 축의 가운데.
across() {
  jq -r '.split | if .down then .bounds[0] + .bounds[2] / 2 else .bounds[1] + .bounds[3] / 2 end | floor' \
    "$tmp/out/$1.json"
}
# 상태 파일 $1의 경계에서 $2만큼 떨어진 자리를 눌러 $3만큼 끈 뒤 놓고 상태 $4를 적는다.
drag() {
  down=$(jq '.split.down' "$tmp/out/$1.json")
  a=$(($(edge "$1") + $2)) b=$(across "$1") to=$(($(edge "$1") + $2 + $3))
  if [ "$down" = true ]; then
    send "down $b $a" "drag $b $a $b $to 60" "up $b $to"
  else
    send "down $a $b" "drag $a $b $to $b 60" "up $to $b"
  fi
  dump "$4"
  wait_for "$4"
}
# 상태 $1에서 시작해 경계 양쪽 반을 눌러 앞(+)·뒤(-)로 끈다. 이름 앞에 $2를 붙인다.
both_ways() {
  for side in -2 2; do
    drag "$1" $side 150 "$2f$side"
    check "$2: 경계 $side 자리를 눌러 앞으로 끌면 첫 칸이 커진다" "$(ratio "$2f$side") > $(ratio "$1") + 0.05"
    drag "$2f$side" $side -300 "$2b$side"
    check "$2: 경계 $side 자리를 눌러 뒤로 끌면 첫 칸이 작아진다" "$(ratio "$2b$side") < $(ratio "$2f$side") - 0.1"
    set -- "$2b$side" "$2"
  done
}

# 처음 탭에서 마우스를 쓰는 프로그램(마우스 보고를 켜고 기다린다)을 띄우고 새 탭을 연다.
send 'wait 3000' "type printf '\\033[?1000h'; cat > /dev/null" 'key enter' 'wait 800' 'key cmd-t' 'wait 2000'

# (a) ⌘\로 오른쪽으로 나눈다. 처음 탭(마우스를 쓰는 프로그램)이 오른쪽 칸에 간다.
send 'key cmd-\' 'wait 1000'
dump a0
wait_for a0
[ "$(jq -c '[.terminals[] | select(.shown) | .mouse_reporting]' "$tmp/out/a0.json")" = '[false,true]' ] ||
  { echo "FAIL 오른쪽 칸에 마우스를 쓰는 프로그램이 없습니다" >&2; jq -c '.terminals' "$tmp/out/a0.json" >&2; exit 1; }
both_ways a0 "오른쪽으로 나눔"

# (b) 합친 뒤 보는 새 탭에서 처음 탭을 아래 칸에 나눠 보인다.
send 'key cmd-\' 'wait 500' 'dump-restore '"$tmp/out/ids.json"
wait_for ids
other=$(jq '[.workspaces[0].tabs[] | select(.foreground != null and (.foreground | index("cat")))][0].id' "$tmp/out/ids.json")
send "type $root/target/debug/cozzle-cli tab split $other --direction down" 'key enter' 'wait 1500'
dump b0
wait_for b0
[ "$(jq '.split.down' "$tmp/out/b0.json")" = true ] ||
  { echo "FAIL 아래로 나누지 못했습니다" >&2; jq -c '.split' "$tmp/out/b0.json" >&2; cat "$tmp/app.log" >&2; exit 1; }
both_ways b0 "아래로 나눔"

[ $fail -eq 0 ] || { echo "check-split-resize: 실패" >&2; exit 1; }
echo "check-split-resize: ok"
