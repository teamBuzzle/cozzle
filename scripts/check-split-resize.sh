#!/bin/sh
# 나눠 보기 경계를 양쪽으로 끌면 몫이 따라 바뀌는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-split-resize.sh
#     디버그로 빌드해 임시 HOME·XDG_RUNTIME_DIR로 뒤에서 띄우고 `COZZLE_TEST_INPUT`으로 경계를 끈 뒤
#     `dump`의 `split.ratio`를 본다. macOS에서는 운영체제 마우스 이벤트(`os-*`)를 앱 이벤트 대기열에 넣어
#     실제 마우스처럼 NSWindow `sendEvent:`가 웹뷰와 앱 뷰에 나누게 한다. 뷰에 바로 넣는 이벤트는 그 단계를
#     건너뛰어, 브라우저 칸 위로 끌면 끌기가 멈추던 것을 놓쳤다.
#     브라우저 칸: 왼쪽·오른쪽·아래·둘 나란히에서 경계를 양쪽으로 끌고, 다른 칸 페이지 누르기, 탭을 브라우저 칸·
#     본문 가장자리에 끌어 놓기, 사이드바 접기, 브라우저 탭 닫기 뒤에 웹뷰가 제 칸에 꼭 맞는지 본다.
#     마우스를 쓰는 프로그램을 띄운 터미널을 둘째 칸(오른쪽으로 나눔)·첫 칸(아래로 나눔)에 두고, 브라우저 탭 옆 경계도 본다.
#     경계 손잡이의 양쪽 반을 눌러 앞뒤로 끌고, 포인터를 올리면 손잡이가 맨 위에서 받는지(끌기 커서)도 본다.
#     칸 트리: ⌘D·⇧⌘D로 칸을 셋·넷으로 늘려 칸 자리가 정수 픽셀로 맞물리는지, 둘째 손잡이를 끌면 그 양옆만 바뀌는지,
#     다음·이전 칸(⌥⌘→·⌥⌘←)이 읽는 순서로 도는지, ⌘\로 합치면 탭을 닫지 않고 한 칸에 모으는지 본다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-split-resize: jq가 필요합니다" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out"
# The first terminal tab leaves its number and key: commands that change something need them.
mkdir -p "$tmp/zdot"
cat > "$tmp/zdot/.zshrc" <<RC
if [ -n "\${COZZLE_TAB_KEY:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  print -r -- "\$COZZLE_TAB \$COZZLE_TAB_KEY" > "$tmp/key.tmp" && mv "$tmp/key.tmp" "$tmp/key"
fi
RC
: > "$tmp/input"
HOME=$tmp/home SHELL=/bin/zsh XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
# 앱이 띄운 터미널 호스트는 앱이 끝나도 남는다. 이 임시 폴더의 소켓을 쥔 것만 끈다.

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
# 첫 손잡이 앞 끝 자리(창 좌표, 정수). 오른쪽으로 나눴으면 x, 아래로 나눴으면 y.
# 손잡이는 여기서 6포인트 두께이고 가운데에 구분선이 있다.
edge() {
  jq -r '.split | if .down then .handle[1] else .handle[0] end | floor' "$tmp/out/$1.json"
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
# 우측 패널은 접어 둔다: 에이전트가 여는 옆 칸은 440포인트보다 좁게 자르지 않아, 기본 창에서 두 패널을 다 펴면
# 메인 칸을 자르지 못하고 목록에만 넣는다.
send 'wait 3000' 'key cmd-alt-b' 'wait 300' "type printf '\\033[?1000h'; cat > /dev/null" 'key enter' 'wait 800' 'key cmd-t' 'wait 2000'

# (a) ⌘\로 오른쪽으로 나눈다. 처음 탭(마우스를 쓰는 프로그램)이 오른쪽 칸에 간다.
send 'key cmd-\' 'wait 1000'
dump a0
wait_for a0
[ "$(jq -c '[.terminals[] | select(.shown) | .mouse_reporting]' "$tmp/out/a0.json")" = '[false,true]' ] ||
  { echo "FAIL 오른쪽 칸에 마우스를 쓰는 프로그램이 없습니다" >&2; jq -c '.terminals' "$tmp/out/a0.json" >&2; exit 1; }
both_ways a0 "오른쪽으로 나눔"

# (b) 합친 뒤 보는 셸 탭을 아래로 나눈다(탭 메뉴). 셸 탭이 아래 칸, 마우스를 쓰는 프로그램이 위 칸에 간다.
send 'key cmd-\' 'wait 500' 'dump-restore '"$tmp/out/ids.json"
wait_for ids
other=$(jq '[.workspaces[0].tabs[] | select((.foreground // "") | index("cat") | not)][0].id' "$tmp/out/ids.json")
send "split-tab $other down" 'wait 1500'
dump b0
wait_for b0
[ "$(jq '.split.down' "$tmp/out/b0.json")" = true ] ||
  { echo "FAIL 아래로 나누지 못했습니다" >&2; jq -c '.split' "$tmp/out/b0.json" >&2; cat "$tmp/app.log" >&2; exit 1; }
[ "$(jq -c '[.terminals[] | select(.shown) | .mouse_reporting]' "$tmp/out/b0.json")" = '[true,false]' ] ||
  { echo "FAIL 위 칸에 마우스를 쓰는 프로그램이 없습니다" >&2; jq -c '.terminals' "$tmp/out/b0.json" >&2; exit 1; }
both_ways b0 "아래로 나눔"

# App control commands, with the address and token this test's app wrote.
cli() {
  n=0
  until [ -s "$tmp/key" ]; do
    n=$((n + 1))
    [ $n -le 30 ] || { echo "check-split-resize: the terminal left no key" >&2; exit 1; }
    sleep 1
  done
  read -r tab key < "$tmp/key"
  ep=$tmp/run/cozzle/app-$pid.json
  COZZLE_ADDR=$(jq -r .addr "$ep") COZZLE_TOKEN=$(jq -r .token "$ep") COZZLE_PID=$pid \
    COZZLE_TAB=$tab COZZLE_TAB_KEY=$key "$app_cli" "$@" > /dev/null
}
state() { dump "$1"; wait_for "$1"; }
browsers() { jq -c '[.tabs[] | select(.kind == "browser") | .id]' "$tmp/out/$1.json"; }
# 보이는 웹뷰가 gpui가 그린 자리·제 칸과 꼭 맞고, 보지 않는 웹뷰는 숨었는지. 어긋난 것을 줄마다 낸다.
frames() {
  jq -r '. as $s | .tabs[] | select(.page.native != null) | . as $t | .page as $p |
    if $p.shown then
      (if $p.native.hidden then "\($t.id): 보여야 할 웹뷰가 숨었다" else empty end),
      (if ([$p.native.frame, $p.bounds] | transpose | any(.[0] - .[1] | fabs > 1.5))
        then "\($t.id): 웹뷰 자리 \($p.native.frame) != 그린 자리 \($p.bounds)" else empty end),
      (if $s.split then
        ([$s.split.panes[] | select(.active == $t.id) | .rect][0]) as $r |
        $p.native.frame as $f |
        if $r == null then "\($t.id): 보이는데 어느 칸에도 없다"
        elif $f[0] < $r[0] - 1.5 or $f[0] + $f[2] > $r[0] + $r[2] + 1.5
          or $f[1] < $r[1] - 1.5 or $f[1] + $f[3] > $r[1] + $r[3] + 1.5 then "\($t.id): 웹뷰 \($f)가 칸 \($r) 밖에 있다"
        elif $f[2] < $r[2] - 3 then "\($t.id): 웹뷰가 칸 넓이 \($r)를 채우지 않는다"
        else empty end
      else empty end)
    elif $p.native.hidden then empty
    else "\($t.id): 보지 않는 웹뷰가 보인다" end' "$tmp/out/$1.json"
}
check_frames() { # 상태 이름표
  bad=$(frames "$1")
  if [ -z "$bad" ]; then echo "ok   $2: 웹뷰가 제 칸에 꼭 맞는다"; else echo "FAIL $2: $bad" >&2; fail=1; fi
}
# 상태 $1의 칸 $2 본문 안쪽 한 점(창 좌표 x y). 칸 위 탭 줄·주소 줄을 피해 아래쪽을 잡는다.
pane_mid() {
  jq -r --argjson k "$2" '.split.panes[$k].rect as $r |
    "\($r[0] + $r[2] / 2 | floor) \($r[1] + $r[3] * 0.7 | floor)"' "$tmp/out/$1.json"
}
click() { send "${os}move $1" 'wait 100' "${os}down $1" 'wait 50' "${os}up $1" 'wait 300'; }
resplit() { # 탭 id, 방향: 나누기를 풀고 탭 메뉴의 나눠 보기로 그 탭을 둘째 칸에 둔다
  cli tab unsplit
  send "split-tab $1 $2" 'wait 1000'
}

# (c) 합치고 브라우저 탭을 열어 ⌘\로 나눈다. 브라우저(운영체제 웹뷰)가 왼쪽 칸, 경계 바로 옆에 온다.
send 'key cmd-\' 'wait 500' 'key cmd-shift-b' 'wait 2000' 'key cmd-\' 'wait 1500'
state c0
check_frames c0 "브라우저 왼쪽"
both_ways c0 "브라우저 왼쪽 경계"
check_frames "브라우저 왼쪽 경계b4" "브라우저 왼쪽 경계를 끈 뒤"
web=$(browsers c0 | jq '.[0]')

# (d) 브라우저를 오른쪽 칸에(에이전트의 tab split). 메인 칸을 한 번 잘라 60%를 남기고 옆 칸에 둔다.
# 오른쪽으로 끌면 포인터가 웹뷰 위로 간다.
cli tab unsplit
cli tab split "$web" --direction down
send 'wait 1000'
state d0
check "tab split: 브라우저가 오른쪽 칸에 온다(좌우가 먼저)" \
  "$(jq --argjson id "$web" '.split.shown[1] == $id and (.split.down | not)' "$tmp/out/d0.json")"
check "tab split: 메인 칸이 60%를 갖는다" "$(jq '.split.ratio - 0.6 | fabs < 0.01' "$tmp/out/d0.json")"
check_frames d0 "tab split 오른쪽"
both_ways d0 "브라우저 오른쪽 경계"
check_frames "브라우저 오른쪽 경계b4" "브라우저 오른쪽 경계를 끈 뒤"

# (e) 브라우저를 아래 칸에.
resplit "$web" down
state e0
check_frames e0 "tab split 아래"
both_ways e0 "브라우저 아래 경계"
check_frames "브라우저 아래 경계b4" "브라우저 아래 경계를 끈 뒤"

# (f) 브라우저 둘을 나란히(browser open --split). 보는 브라우저 옆 둘째 칸에 새 브라우저가 온다.
cli tab unsplit
cli tab select "$web"
cli browser open about:blank --new --split
send 'wait 1500'
state f0
check "browser open --split: 두 칸 모두 브라우저다" \
  "$(jq '[.split.shown[] as $id | .tabs[] | select(.id == $id) | .kind] == ["browser","browser"]' "$tmp/out/f0.json")"
check_frames f0 "브라우저 둘"
both_ways f0 "브라우저 둘 사이 경계"
check_frames "브라우저 둘 사이 경계b4" "브라우저 둘 사이 경계를 끈 뒤"

if [ -n "$os" ]; then
  # 손잡이 누름을 gpui 뷰가 받았는지(웹뷰가 가져가지 않았는지). 여기까지의 누름은 모두 손잡이다.
  if grep '^os-down' "$tmp/app.log" | grep -qv 'GPUIView$'; then
    echo "FAIL 손잡이 누름을 다른 뷰가 받았습니다" >&2; grep '^os-down' "$tmp/app.log" | grep -v 'GPUIView$' >&2; fail=1
  else
    echo "ok   손잡이 누름은 모두 앱 뷰가 받는다"
  fi
fi

# (g) 다른 칸(브라우저) 페이지를 누르면 그 칸으로 옮겨 간다: 보는 칸·보는 탭·앱 포커스.
# 운영체제 키 입력 자리(웹뷰)는 보지 않는다. 뒤에 띄운 시험 앱은 활성화되지 않아 AppKit이 누른 뷰에 넘기지 않는다.
# 보지 않는 칸부터 번갈아 누른다. 경계를 끈 뒤의 몫으로 자리를 잡는다.
state g0
k=$(jq '1 - .split.active' "$tmp/out/g0.json")
for g in g1 g2 g3; do
  click "$(pane_mid g0 $k)"
  state "$g"
  check "브라우저 칸 $k 누름: 보는 칸이 바뀐다" "$(jq --argjson k $k '.split.active == $k' "$tmp/out/$g.json")"
  check "브라우저 칸 $k 누름: 그 탭이 보는 탭이고 포커스를 받는다" \
    "$(jq --argjson k $k '.split.shown[$k] as $id | .tabs[] | select(.id == $id) | .active and .page.focused' "$tmp/out/$g.json")"
  k=$((1 - k))
done

# (h) 탭 끌기: 왼쪽 칸 탭을 오른쪽 칸(브라우저) 본문에 놓으면 그 칸으로 옮긴다.
cli tab close "$(jq '.split.shown[1]' "$tmp/out/f0.json")"
resplit "$web" right
state h0
# 왼쪽 칸에는 터미널 탭 둘이 있다. 탭 줄을 고르게 나누므로 칸 넓이 1/4 자리가 첫 탭이다.
moved=$(jq '.tabs[0].id' "$tmp/out/h0.json")
from=$(jq -r '.split.panes[0].rect | "\(.[0] + .[2] / 4 | floor) \(.[1] + 15 | floor)"' "$tmp/out/h0.json")
to=$(pane_mid h0 1)
send "${os}move $from" 'wait 100' "${os}down $from" "${os}drag $from $to 30" 'wait 200' "${os}up $to" 'wait 500'
state h1
check "왼쪽 칸 탭을 브라우저 칸에 끌어 놓으면 그 칸에 보인다" "$(jq --argjson id "$moved" '.split.shown[1] == $id' "$tmp/out/h1.json")"
check_frames h1 "탭을 브라우저 칸으로 옮긴 뒤"
# 나누지 않은 브라우저 본문 오른쪽 가장자리에 탭을 놓으면 그쪽으로 나눈다.
cli tab unsplit
cli tab select "$web"
send 'wait 800'
state h2
other=$(jq --argjson web "$web" '[.tabs[] | select(.id != $web)][0].id' "$tmp/out/h2.json")
index=$(jq --argjson id "$other" '[.tabs[].id] | index($id)' "$tmp/out/h2.json")
from=$(jq -r --argjson i "$index" '(.tabs | length) as $n | (.tabs[] | select(.kind == "browser" and .active) | .page.bounds) as $b |
  "\($b[0] + $b[2] / $n * ($i + 0.5) | floor) \($b[1] - 45 | floor)"' "$tmp/out/h2.json")
to=$(jq -r '.tabs[] | select(.kind == "browser" and .active) | .page.bounds | "\(.[0] + .[2] - 20 | floor) \(.[1] + .[3] / 2 | floor)"' "$tmp/out/h2.json")
send "${os}move $from" 'wait 100' "${os}down $from" "${os}drag $from $to 30" 'wait 200' "${os}up $to" 'wait 500'
state h3
check "브라우저 본문 오른쪽 가장자리에 탭을 놓으면 그 탭이 오른쪽 칸에 온다" \
  "$(jq --argjson id "$other" '.split != null and .split.shown[1] == $id and (.split.down | not)' "$tmp/out/h3.json")"
check_frames h3 "브라우저 본문에 놓아 나눈 뒤"

# (i) 사이드바·오른쪽 패널을 접었다 펴도 웹뷰가 칸을 따라간다.
resplit "$web" right
send 'key cmd-b' 'wait 800'
state i0
check_frames i0 "사이드바를 접은 뒤"
send 'key cmd-b' 'wait 800' 'key cmd-alt-b' 'wait 800'
state i1
check_frames i1 "오른쪽 패널을 바꾼 뒤"
send 'key cmd-alt-b' 'wait 800'

# (j) 한 칸의 브라우저 탭을 닫는다(그 칸을 누르고 ⌘W). 칸이 비면 나누기가 풀리고 남은 웹뷰가 본문에 맞는다.
cli tab unsplit
cli tab select "$web"
cli browser open about:blank --new --split
send 'wait 1500'
state j0
gone=$(jq '.split.shown[1]' "$tmp/out/j0.json")
click "$(pane_mid j0 1)"
send 'key cmd-w' 'wait 1000'
state j1
check "옆 칸 브라우저 탭을 닫으면 그 탭이 없어진다" "$(jq --argjson id "$gone" '[.tabs[].id] | index($id) == null' "$tmp/out/j1.json")"
check_frames j1 "옆 칸 브라우저 탭을 닫은 뒤"

# (k) 칸 트리: 한 칸에서 ⌘D 두 번이면 좌우로 고른 세 칸, ⇧⌘D면 보는 칸 아래에 넷째 칸.
cli tab unsplit
send 'wait 500' 'key cmd-d' 'wait 1000' 'key cmd-d' 'wait 1000'
state k0
check "⌘D 두 번: 좌우로 세 칸" "$(jq '(.split.panes | length) == 3 and (.split.down | not)' "$tmp/out/k0.json")"
check "세 칸이 정수 픽셀로 이어 붙는다(손잡이 6)" "$(jq '.split.panes | map(.rect) as $r |
  all($r[]; (.[0] | floor) == .[0] and (.[2] | floor) == .[2]) and $r[1][0] == $r[0][0] + $r[0][2] + 6 and $r[2][0] == $r[1][0] + $r[1][2] + 6' "$tmp/out/k0.json")"
check "세 칸 넓이가 고르다" "$(jq '.split.panes | map(.rect[2]) | (max - min) <= 1' "$tmp/out/k0.json")"
check "포커스는 새로 연 셋째 칸" "$(jq '.split.active == 2' "$tmp/out/k0.json")"
# 둘째 손잡이(둘째·셋째 칸 사이)를 왼쪽으로 끌면 첫 칸은 그대로다.
x=$(jq -r '.split.panes[2].rect[0] - 3 | floor' "$tmp/out/k0.json")
y=$(jq -r '.split.panes[2].rect | .[1] + .[3] / 2 | floor' "$tmp/out/k0.json")
send "${os}move $x $y" 'wait 100' "${os}down $x $y" "${os}drag $x $y $((x - 120)) $y 20" "${os}up $((x - 120)) $y"
state k1
check "둘째 손잡이를 끌면 둘째 칸만 줄고 셋째 칸이 는다" "$(jq -n --slurpfile a "$tmp/out/k0.json" --slurpfile b "$tmp/out/k1.json" \
  '($a[0].split.panes | map(.rect[2])) as $p | ($b[0].split.panes | map(.rect[2])) as $q |
   $q[0] == $p[0] and $q[1] < $p[1] - 60 and $q[2] > $p[2] + 60')"
send 'key cmd-shift-d' 'wait 1000'
state k2
check "⇧⌘D: 보는 칸 아래에 넷째 칸" "$(jq '(.split.panes | length) == 4 and .split.panes[2].rect[0] == .split.panes[3].rect[0] and .split.panes[3].rect[1] > .split.panes[2].rect[1]' "$tmp/out/k2.json")"
send 'key cmd-alt-right' 'wait 300'
state k3
check "다음 칸(⌥⌘→)은 끝에서 첫 칸으로 돈다" "$(jq '.split.active == 0' "$tmp/out/k3.json")"
send 'key cmd-alt-left' 'wait 300'
state k4
check "이전 칸(⌥⌘←)은 첫 칸에서 끝 칸으로 돈다" "$(jq '.split.active == 3' "$tmp/out/k4.json")"
tabs=$(jq '.tabs | length' "$tmp/out/k4.json")
send 'key cmd-\' 'wait 800'
state k5
check "⌘\\: 한 칸으로 모으고 탭은 닫지 않는다" "$(jq --argjson n "$tabs" '.split == null and (.tabs | length) == $n' "$tmp/out/k5.json")"

[ $fail -eq 0 ] || { echo "check-split-resize: 실패" >&2; exit 1; }
echo "check-split-resize: ok"
