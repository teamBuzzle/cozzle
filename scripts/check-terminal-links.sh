#!/bin/sh
# 터미널 주소 누르기를 디버그 앱으로 확인한다(화면을 찍지 않고, 브라우저를 띄우지 않는다).
#
#   scripts/check-terminal-links.sh
#     디버그로 빌드해 임시 HOME·XDG_RUNTIME_DIR로 뒤에서 띄우고 글 주소와 하이퍼링크(OSC 8)를 찍는다.
#     ⌘ 없이 누르면 메뉴가 뜨고, ⌘클릭과 메뉴의 "기본 브라우저"는 `dump-menu`의 `opened`에만 적히는지 본다.
#     마우스를 쓰는 프로그램이 도는 동안에도 같고, 그 프로그램에는 누름이 가지 않는지 본다. 띄운 앱만 끈다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-terminal-links: jq가 필요합니다" >&2; exit 1; }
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

send() { printf '%s\n' "$@" >> "$tmp/input"; }
dump() { send 'wait 400' 'draw' 'wait 400' 'draw' "dump-menu $tmp/out/$1.json"; wait_for "$1"; }
wait_for() {
  n=0
  until [ -s "$tmp/out/$1.json" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-terminal-links: $1 상태를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
fail=0
check() { # 이름 파일 jq식
  if jq -e "$3" "$tmp/out/$2.json" >/dev/null; then
    echo "ok   $1"
  else
    echo "FAIL $1" >&2
    jq -c '{menu, opened, mouse: [.terminals[].mouseReporting]}' "$tmp/out/$2.json" >&2
    fail=1
  fi
}
# 그 글로 시작하는 마지막 줄의 둘째 칸 가운데(창 좌표).
at() { # 파일 글
  jq -r --arg t "$2" '.terminals[0] as $s
    | ($s.rows | to_entries | map(select(.value | startswith($t))) | last | .key) as $r
    | "\($s.grid[0] + $s.grid[2] * 1.5) \($s.grid[1] + $s.grid[3] * ($r + 0.5))"' "$tmp/out/$1.json"
}
links="printf 'https://example.com/plain\\n\\033]8;;https://example.com/osc\\033\\\\osc-link\\033]8;;\\033\\\\\\n'"

# (a) 셸: 글 주소·하이퍼링크를 누르면 메뉴, 메뉴의 기본 브라우저와 ⌘클릭은 바로 연다.
send 'wait 3000' "type clear; $links" 'key enter' 'wait 1000'
dump a0
plain=$(at a0 https://example.com/plain) osc=$(at a0 osc-link)
send "down $plain" "up $plain"
dump a1
check "글 주소 누르면 메뉴" a1 '(.menu | length == 3) and (.opened == [])'
pick=$(jq -r '.menu[1].label' "$tmp/out/a1.json")
send "menu-pick $pick" "down $osc" "up $osc"
dump a2
check "메뉴의 기본 브라우저" a2 '.opened == ["https://example.com/plain"]'
check "하이퍼링크 누르면 메뉴" a2 '.menu | length == 3'
send "menu-pick $pick" "down $plain cmd" "up $plain cmd"
dump a3
check "⌘클릭은 메뉴 없이 연다" a3 \
  '(.menu == []) and (.opened == ["https://example.com/plain", "https://example.com/osc", "https://example.com/plain"])'

# (b) 마우스를 쓰는 프로그램: 주소 누름은 프로그램에 가지 않고 메뉴가 뜬다. 휠만 프로그램이 받는다.
send "type clear; $links" 'key enter' 'wait 500' \
  "type stty raw -echo; printf '\\033[?1000h'; dd bs=1 count=6 of=$tmp/out/mouse.bin 2>/dev/null; printf '\\033[?1000l'; stty sane" \
  'key enter' 'wait 1000'
dump b0
check "마우스 보고 켬" b0 '.terminals[0].mouseReporting'
plain=$(at b0 https://example.com/plain) osc=$(at b0 osc-link)
send "down $plain" "up $plain"
dump b1
check "마우스 모드 글 주소 메뉴" b1 '(.menu | length == 3) and (.opened | length == 3)'
send "menu-pick $pick" "down $osc" "up $osc"
dump b2
check "마우스 모드 하이퍼링크 메뉴" b2 '(.menu | length == 3) and (.opened[-1] == "https://example.com/plain") and (.opened | length == 4)'
send "menu-pick $pick" "down $osc cmd" "up $osc cmd"
dump b3
check "마우스 모드 ⌘클릭" b3 '(.menu == []) and (.opened[-1] == "https://example.com/osc") and (.opened | length == 6)'
# 프로그램이 처음 받는 보고가 휠(ESC [ M `)이어야 한다. 주소 누름이 갔으면 단추 보고(ESC [ M 공백)가 먼저 온다.
# 한 바이트씩 바로 적게 dd를 쓴다(head는 끝날 때까지 파일에 적지 않는다).
send "scroll $plain 1"
n=0
until [ "$(wc -c < "$tmp/out/mouse.bin")" -ge 6 ] || [ $n -ge 10 ]; do n=$((n + 1)); sleep 1; done
if od -An -c "$tmp/out/mouse.bin" | tr -d ' \n' | grep -q '^033\[M`..$'; then
  echo "ok   마우스 모드 프로그램에 주소 누름이 가지 않음"
else
  echo "FAIL 프로그램이 받은 것: $(od -An -c "$tmp/out/mouse.bin" 2>&1 | tr -s ' ')" >&2
  fail=1
fi

[ $fail -eq 0 ] || { echo "check-terminal-links: 실패" >&2; exit 1; }
echo "check-terminal-links: ok"
