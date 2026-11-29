#!/bin/sh
# 나눠 보기 경계를 양쪽으로 끌면 몫이 따라 바뀌는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-split-resize.sh
#     디버그로 빌드해 임시 HOME·XDG_RUNTIME_DIR로 뒤에서 띄우고 `COZZLE_TEST_INPUT`으로 경계를 끈 뒤
#     `dump`의 `split.ratio`를 본다. macOS에서는 운영체제 마우스 이벤트(`os-*`)를 창의 뷰 계층에 넣어
#     실제 마우스처럼 AppKit이 받을 뷰를 고르게 한다. 창에 바로 넣는 이벤트는 브라우저 웹뷰 같은
#     운영체제 뷰를 건너뛰어, 웹뷰가 손잡이를 덮어 끌기가 안 되던 것을 놓쳤다.
#     마우스를 쓰는 프로그램을 띄운 터미널을 둘째 칸(오른쪽으로 나눔)·첫 칸(아래로 나눔)에 두고, 브라우저 탭 옆 경계도 본다.
#     경계 손잡이의 양쪽 반을 눌러 앞뒤로 끌고, 포인터를 올리면 손잡이가 맨 위에서 받는지(끌기 커서)도 본다.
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

# macOS는 운영체제 이벤트, 그 밖은 창에 바로 넣는 이벤트.
if [ "$(uname)" = Darwin ]; then os=os-; else os=; fi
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
# 손잡이 앞 끝 자리(창 좌표, 정수): 두 칸 전체 자리 + 몫. 오른쪽으로 나눴으면 x, 아래로 나눴으면 y.
# 손잡이는 여기서 6포인트 두께이고 가운데에 구분선이 있다.
edge() {
  jq -r '.split | if .down then .bounds[1] + .bounds[3] * .ratio else .bounds[0] + .bounds[2] * .ratio end | floor' \
    "$tmp/out/$1.json"
}
# 경계와 엇갈리는 축의 가운데.
across() {
  jq -r '.split | if .down then .bounds[0] + .bounds[2] / 2 else .bounds[1] + .bounds[3] / 2 end | floor' \
    "$tmp/out/$1.json"
}
# 상태 파일 $1의 경계에서 $2만큼 떨어진 자리(창 좌표 x y)를 낸다.
spot() {
  a=$(($(edge "$1") + $2)) b=$(across "$1")
  if [ "$(jq '.split.down' "$tmp/out/$1.json")" = true ]; then echo "$b $a"; else echo "$a $b"; fi
}
# 상태 $1의 경계에서 $2만큼 떨어진 자리에 포인터를 올려 두고 상태 $3을 적는다.
hover() {
  send "${os}move $(spot "$1" -40)" 'wait 100' "${os}move $(spot "$1" "$2")" 'wait 200'
  dump "$3"
  wait_for "$3"
}
# 상태 파일 $1의 경계에서 $2만큼 떨어진 자리를 눌러 $3만큼 끈 뒤 놓고 상태 $4를 적는다.
drag() {
  from=$(spot "$1" "$2") to=$(spot "$1" $(($2 + $3)))
  send "${os}move $from" 'wait 100' "${os}down $from" "${os}drag $from $to 30" "${os}up $to"
  dump "$4"
  wait_for "$4"
}
# 상태 $1에서 시작해 손잡이 양쪽 반(첫 칸 쪽 1, 둘째 칸 쪽 4)을 눌러 앞(+)·뒤(-)로 끈다. 이름 앞에 $2를 붙인다.
both_ways() {
  hover "$1" 3 "$2h"
  check "$2: 손잡이에 포인터를 올리면 손잡이가 받는다(끌기 커서)" "$(jq '.split.handle_hovered' "$tmp/out/$2h.json")"
  for side in 1 4; do
    drag "$1" $side 150 "$2f$side"
    check "$2: 손잡이 $side 자리를 눌러 앞으로 끌면 첫 칸이 커진다" "$(ratio "$2f$side") > $(ratio "$1") + 0.05"
    drag "$2f$side" $side -300 "$2b$side"
    check "$2: 손잡이 $side 자리를 눌러 뒤로 끌면 첫 칸이 작아진다" "$(ratio "$2b$side") < $(ratio "$2f$side") - 0.1"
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

# (b) 합친 뒤 보는 셸 탭을 아래로 나눈다. 셸 탭이 아래 칸, 마우스를 쓰는 프로그램이 위 칸에 간다.
send 'key cmd-\' 'wait 500' 'dump-restore '"$tmp/out/ids.json"
wait_for ids
other=$(jq '[.workspaces[0].tabs[] | select((.foreground // "") | index("cat") | not)][0].id' "$tmp/out/ids.json")
send "type $root/target/debug/cozzle-cli tab split $other --direction down" 'key enter' 'wait 1500'
dump b0
wait_for b0
[ "$(jq '.split.down' "$tmp/out/b0.json")" = true ] ||
  { echo "FAIL 아래로 나누지 못했습니다" >&2; jq -c '.split' "$tmp/out/b0.json" >&2; cat "$tmp/app.log" >&2; exit 1; }
[ "$(jq -c '[.terminals[] | select(.shown) | .mouse_reporting]' "$tmp/out/b0.json")" = '[true,false]' ] ||
  { echo "FAIL 위 칸에 마우스를 쓰는 프로그램이 없습니다" >&2; jq -c '.terminals' "$tmp/out/b0.json" >&2; exit 1; }
both_ways b0 "아래로 나눔"

# (c) 합치고 브라우저 탭을 열어 ⌘\로 나눈다. 브라우저(운영체제 웹뷰)가 왼쪽 칸, 경계 바로 옆에 온다.
send 'key cmd-\' 'wait 500' 'key cmd-shift-b' 'wait 2000' 'key cmd-\' 'wait 1500'
dump c0
wait_for c0
both_ways c0 "브라우저 옆 경계"

if [ -n "$os" ]; then
  # 누름을 gpui 뷰가 받았는지(웹뷰가 가져가지 않았는지).
  if grep '^os-down' "$tmp/app.log" | grep -qv 'GPUIView$'; then
    echo "FAIL 손잡이 누름을 다른 뷰가 받았습니다" >&2; grep '^os-down' "$tmp/app.log" | grep -v 'GPUIView$' >&2; fail=1
  else
    echo "ok   손잡이 누름은 모두 앱 뷰가 받는다"
  fi
fi

[ $fail -eq 0 ] || { echo "check-split-resize: 실패" >&2; exit 1; }
echo "check-split-resize: ok"
