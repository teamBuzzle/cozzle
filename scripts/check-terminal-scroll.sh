#!/bin/sh
# 터미널 휠 스크롤이 보는 터미널에 가는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-terminal-scroll.sh
#     디버그로 빌드해 임시 HOME·XDG_RUNTIME_DIR로 뒤에서 띄우고(터미널 호스트도 그 안에서 뜬다)
#     `COZZLE_TEST_INPUT`의 `dump`에 든 탭별 스크롤 자리(`terminals[].offset`)를 검사한 뒤 띄운 앱만 끈다.
#     한 터미널, 보지 않는 터미널이 뒤에 있을 때, 편집 탭에서 돌아왔을 때, 나눠 볼 때 두 칸,
#     마우스를 쓰는 프로그램(휠이 프로그램으로 간다), 대체 화면(휠이 화살표 키가 된다)을 본다.
#     좌표는 기본 창 크기(1440×900) 기준이다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-terminal-scroll: jq가 필요합니다" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out"
echo hello > "$tmp/ws/a.txt"
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$root/target/debug/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
# 앱이 띄운 터미널 호스트는 앱이 끝나도 남는다. 이 임시 폴더의 소켓을 쥔 것만 끈다.
host() { lsof -U -F pn 2>/dev/null | awk -v s="$tmp/run/" '/^p/ { p = substr($0, 2) } /^n/ && index($0, s) { print p }' | sort -u; }
trap 'kill $pid 2>/dev/null || true; for h in $(host); do kill "$h" 2>/dev/null || true; done; rm -rf "$tmp"' EXIT

# 터미널은 그릴 때 다음 화면을 받아 온다. 뒤에 띄운 창은 그리지 않아서 두 번 그린 뒤 적는다.
dump() { printf 'wait 400\ndraw\nwait 400\ndraw\ndump %s\n' "$tmp/out/$1.json" >> "$tmp/input"; }
send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_for() {
  n=0
  until [ -s "$tmp/out/$1.json" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-terminal-scroll: $1 상태를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
fail=0
check() { # 이름 파일 jq식
  if jq -e "$3" "$tmp/out/$2.json" >/dev/null; then
    echo "ok   $1"
  else
    echo "FAIL $1" >&2
    jq -c '.terminals' "$tmp/out/$2.json" >&2
    fail=1
  fi
}
off() { jq ".terminals[] | select(.tab == $2) | .offset" "$tmp/out/$1.json"; }

# (a) 한 터미널: 휠 한 칸에 세 줄, 트랙패드 픽셀은 칸 높이로 나눠 모은다.
send 'wait 3000' 'type seq 1 500' 'key enter' 'wait 1500'
dump a0
send 'scroll 600 400 2'
dump a1
send 'scroll 600 400 -1' 'pan 600 400 4' 'pan 600 400 4' 'pan 600 400 4' 'pan 600 400 4' 'pan 600 400 4'
dump a2
wait_for a2
check "한 터미널 휠" a1 "$(off a0 0) - 6 == $(off a1 0)"
check "한 터미널 휠 아래·트랙패드 조각" a2 "$(off a1 0) + 3 - 1 == $(off a2 0)"

# (b) 처음 터미널이 보지 않는 터미널로 본문 뒤에 그려진 채 새 터미널을 굴린다.
send 'key cmd-t' 'wait 2000' 'type seq 1 500' 'key enter' 'wait 1500'
dump b0
send 'scroll 600 400 3'
dump b1
wait_for b1
check "보지 않는 터미널이 뒤에 있을 때 보는 터미널" b1 \
  "($(off b0 1) - 9 == $(off b1 1)) and ($(off b0 0) == $(off b1 0))"

# (e) 편집 탭을 열었다가 터미널 탭으로 돌아와 굴린다.
send 'down 1220 45' 'up 1220 45' 'wait 1000' 'key cmd-shift-[' 'wait 500'
dump e0
send 'scroll 600 400 1'
dump e1
wait_for e1
check "편집 탭에서 돌아온 터미널" e1 \
  "(.tabs[1].active) and ($(off e0 1) - 3 == $(off e1 1))"

# (c) 나눠 보기: 두 칸의 터미널이 저마다 굴러야 한다.
# 편집 탭을 닫아 두 터미널만 남기고 나눈다.
send 'key cmd-shift-]' 'wait 300' 'key cmd-w' 'wait 500' 'key cmd-\' 'wait 1000'
dump c0
wait_for c0
shown=$(jq -c '[.terminals[] | select(.shown) | .tab]' "$tmp/out/c0.json")
[ "$shown" = "[0,1]" ] || { echo "FAIL 나눠 보기에 두 터미널이 보이지 않습니다: $shown" >&2; exit 1; }
# 칸마다 격자 가운데(창 좌표)를 덤프에서 읽는다.
mid() { jq -r ".terminals[] | select(.tab == $1) | .grid | \"\(.[0] + 200) \(.[1] + 200)\"" "$tmp/out/c0.json"; }
send "scroll $(mid 0) 2"
dump c1
send "scroll $(mid 1) 1"
dump c2
wait_for c2
check "나눠 보기 왼쪽 칸" c1 "($(off c0 0) - 6 == $(off c1 0)) and ($(off c0 1) == $(off c1 1))"
check "나눠 보기 오른쪽 칸" c2 "($(off c1 1) - 3 == $(off c2 1)) and ($(off c1 0) == $(off c2 0))"
send 'key cmd-\' 'wait 500'
dump g0
wait_for g0
t=$(jq '[.tabs[] | .active] | index(true)' "$tmp/out/g0.json")

# (d) 마우스를 쓰는 프로그램: 휠 한 칸이 세 번의 바퀴-위 보고(ESC [ M `)로 프로그램에 가고 스크롤은 그대로다.
send "type stty raw -echo; printf '\\033[?1000h'; head -c 18 > $tmp/out/mouse.bin; printf '\\033[?1000l'; stty sane" \
  'key enter' 'wait 1000'
dump d0
send 'scroll 600 400 1'
dump d1
wait_for d1
check "마우스 보고 켬" d0 '.terminals[] | select(.tab == '"$t"') | .mouse_reporting'
check "마우스 보고 중 스크롤 자리 그대로" d1 "$(off d0 $t) == $(off d1 $t)"
sleep 1
if od -An -c "$tmp/out/mouse.bin" | tr -d ' \n' | grep -q '^033\[M`..033\[M`..033\[M`..$'; then
  echo "ok   마우스 보고 세 번"
else
  echo "FAIL 마우스 보고: $(od -An -c "$tmp/out/mouse.bin" 2>&1 | tr -s ' ')" >&2
  fail=1
fi

# (f) 대체 화면: 휠이 화살표 키(세 번)로 프로그램에 간다.
send "type stty raw -echo; printf '\\033[?1049h'; head -c 9 > $tmp/out/alt.bin; printf '\\033[?1049l'; stty sane" \
  'key enter' 'wait 1000'
dump f0
send 'scroll 600 400 1'
dump f1
wait_for f1
check "대체 화면 켬" f0 '.terminals[] | select(.tab == '"$t"') | .alternate_screen'
sleep 1
if od -An -c "$tmp/out/alt.bin" | tr -d ' \n' | grep -q '^\(033[[O]A\)\{3\}$'; then
  echo "ok   대체 화면 화살표 세 번"
else
  echo "FAIL 대체 화면: $(od -An -c "$tmp/out/alt.bin" 2>&1 | tr -s ' ')" >&2
  fail=1
fi

[ $fail -eq 0 ] || { echo "check-terminal-scroll: 실패" >&2; exit 1; }
echo "check-terminal-scroll: ok"
