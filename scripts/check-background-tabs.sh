#!/bin/sh
# 뒤에서 여닫는 탭·브라우저 명령이 사용자 화면과 키 입력을 건드리지 않는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-background-tabs.sh
#     디버그로 빌드해 임시 HOME·XDG_RUNTIME_DIR로 뒤에서 띄운다. 첫 터미널의 .zshrc가 cozzle CLI 환경을
#     파일로 남기면 `COZZLE_TEST_INPUT`의 `sh`가 그 환경으로 CLI를 뒤에서 부른다.
#     (a) 브라우저 탭을 보며 탭 줄을 우클릭해도 웹뷰가 보이고 자리가 그대로인지, 메뉴를 닫으면 그대로인지
#     (b) 터미널에 치는 도중 CLI가 터미널·브라우저 탭을 뒤에서 만들고 숨은 탭에 click·draw해도
#         친 글이 그 터미널로 가고 키 입력 자리(gpui·운영체제)가 그대로인지
#     (c) 보는 탭 앞뒤의 탭을 열고 닫고 숨은 탭에 draw해도 보는 탭과 나눠 보기 칸이 그대로인지
#     (d) web views made in the background never bring the app to the front
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-background-tabs: jq가 필요합니다" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home/.config/cozzle" "$tmp/run" "$tmp/ws" "$tmp/out" "$tmp/www" "$tmp/zdot"
check_settings '{"systemNotifications": false}'
cat > "$tmp/www/page.html" <<'HTML'
<!doctype html><title>bg</title>
<input id="q"><button id="pop" onclick="window.open('page.html')">pop</button>
HTML
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$tmp/www" > "$tmp/http.log" 2>&1 &
server=$!
page="http://127.0.0.1:$port/page.html"

# 첫 cozzle 터미널(COZZLE_ADDR가 있는 셸)에서 한 번만 CLI 환경을 남긴다.
cat > "$tmp/zdot/.zshrc" <<RC
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run ZDOTDIR=$tmp/zdot SHELL=/bin/zsh COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-background-tabs: $1을 받지 못했습니다" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
dump() { send 'wait 300' 'draw' 'wait 300' 'draw' "dump $tmp/out/$1.json"; wait_file "$tmp/out/$1.json"; }
# CLI를 그 터미널 탭이 부른 것처럼 뒤에서 부르고 끝날 때까지 기다린다. 답은 out/<이름>.txt.
cli() {
  name=$1
  shift
  printf '%s\n' "$@" > "$tmp/out/$name.args"
  # `sh`는 앱 화면 줄에서 돌아 끝날 때까지 앱이 멈추므로 CLI는 뒤에서 돌린다.
  send "sh . $tmp/env; ( tr '\n' '\0' < $tmp/out/$name.args | xargs -0 \"$app_cli\" > $tmp/out/$name.txt 2>&1; touch $tmp/out/$name.done ) &"
  n=0
  until [ -e "$tmp/out/$name.done" ]; do
    n=$((n + 1))
    [ $n -le 60 ] || { echo "check-background-tabs: $name 답이 없습니다" >&2; exit 1; }
    sleep 1
  done
}
fail=0
check() { # 이름 jq식 [파일]
  if jq -e "$2" "$tmp/out/$3.json" >/dev/null; then echo "ok   $1"; else echo "FAIL $1 ($2)" >&2; fail=1; fi
}
same() { # 이름 jq식 앞상태 뒤상태
  a=$(jq -c "$2" "$tmp/out/$3.json") b=$(jq -c "$2" "$tmp/out/$4.json")
  if [ "$a" = "$b" ]; then echo "ok   $1"; else echo "FAIL $1: $a -> $b" >&2; fail=1; fi
}

send 'wait 2500'
wait_file "$tmp/env"

# (a) 브라우저 탭을 보며 탭 줄을 우클릭한다.
cli open browser open "$page" --focus
dump a0
check "a: 브라우저 탭 페이지가 보인다" '[.tabs[] | select(.active) | .page.shown, .page.visible] == [true, true]' a0
# 탭 줄은 브라우저 도구 줄(32) 위에 있다. 페이지 칸 왼쪽 위에서 위로 올라가며 메뉴가 열리는 자리를 찾는다.
px=$(jq -r '[.tabs[] | select(.active) | .page.bounds[0]][0] + 40 | floor' "$tmp/out/a0.json")
py=$(jq -r '[.tabs[] | select(.active) | .page.bounds[1]][0] | floor' "$tmp/out/a0.json")
opened=
for up in 48 44 52 56 40 60; do
  y=$((py - up))
  send "rdown $px $y" "rup $px $y"
  dump "a1-$up"
  if jq -e '.menu_open' "$tmp/out/a1-$up.json" >/dev/null; then opened=$up; break; fi
done
[ -n "$opened" ] || { echo "FAIL a: 탭 줄 우클릭 메뉴가 열리지 않았습니다" >&2; exit 1; }
cp "$tmp/out/a1-$opened.json" "$tmp/out/a1.json"
check "a: 메뉴가 열려도 웹뷰가 보인다" '[.tabs[] | select(.active) | .page.shown, .page.visible] == [true, true]' a1
same "a: 메뉴가 열려도 웹뷰 자리가 그대로다" '[.tabs[] | select(.active) | .page.bounds]' a0 a1
same "a: 메뉴가 열려도 보는 탭이 그대로다" '[.tabs[] | select(.active) | .id]' a0 a1
send 'key escape'
dump a2
check "a: Esc로 메뉴가 닫힌다" '.menu_open == false' a2
check "a: 메뉴를 닫아도 웹뷰가 보인다" '[.tabs[] | select(.active) | .page.shown, .page.visible] == [true, true]' a2
same "a: 메뉴를 닫아도 웹뷰 자리가 그대로다" '[.tabs[] | select(.active) | .page.bounds]' a0 a2

# 에이전트가 보는 페이지에서 새 창을 열어도 보는 탭은 그대로다(새 창은 뒤의 탭이 된다).
cli popa browser click '#pop'
dump a3
same "a: 에이전트 click이 연 새 창이 보는 탭을 바꾸지 않는다" '[.tabs[] | select(.active) | .id]' a0 a3
check "a: 새 창 탭이 생겼다" '[.tabs[] | select(.kind == "browser")] | length == 2' a3

# (d) Each new web view asks for the front. Without the guard about one run in three got it.
is_front() { lsappinfo info -only pid "$(lsappinfo front)" | grep -q "[^0-9]$pid[^0-9]"; }
for t in 1 2 3 4 5 6; do
  cli "front$t" browser open "$page" --new --name "front$t"
  if is_front; then echo "FAIL d: tab $t brought the app to the front" >&2; fail=1; break; fi
  cli "back$t" tab close "$(sed -n 's/^tab: //p' "$tmp/out/front$t.txt")"
done
[ "$fail" = 1 ] || echo "ok   d: six tabs opened in the background, and the app stayed there"

# (b) 첫 터미널로 돌아가 치는 도중 CLI가 탭을 뒤에서 만든다.
first=$(jq -r '.tabs[0].id' "$tmp/out/a0.json")
browser=$(jq -r '[.tabs[] | select(.active) | .id][0]' "$tmp/out/a0.json")
cli select tab select "$first"
send 'type echo AAA'
dump b0
check "b: 첫 터미널이 키 입력을 쥐고 있다" ".tabs[] | select(.id == $first) | .focused" b0
# 단계마다 운영체제 키 입력 자리(first responder)가 그대로인지 본다. 숨은 웹뷰가 가져가면 실제 키 입력이 그리로 간다.
step() {
  name=$1
  shift
  cli "$name" "$@"
  dump "b-$name"
  same "b: $name 뒤에도 운영체제 키 입력 자리가 그대로다" '.first_responder' b0 "b-$name"
}
step newterm tab new terminal --name bg1
step newweb browser open "$page" --new --name bgweb
step newblank tab new browser --name bgblank
step click browser click '#q' --name bgweb
step pop browser click '#pop' --name bgweb
step draw browser draw rect 10 10 50 50 --name bgweb
send 'wait 800' 'type BBB' 'key enter'
dump b1
same "b: 보는 탭이 그대로다" '[.tabs[] | select(.active) | .id]' b0 b1
check "b: 첫 터미널이 여전히 키 입력을 쥐고 있다" ".tabs[] | select(.id == $first) | .focused" b1
same "b: 운영체제 키 입력 자리가 그대로다" '.first_responder' b0 b1
check "b: 친 글이 모두 첫 터미널로 갔다" '.terminal | test("AAABBB")' b1
check "b: 뒤에서 만든 탭은 숨어 있다" '[.tabs[] | select(.active | not) | .shown] | all(. == false)' b1
check "b: 숨은 브라우저 웹뷰는 보이지 않는다" '[.tabs[] | select(.active | not) | .page | select(.) | .visible] | all(. == false)' b1
grep -q 'popup' "$tmp/out/pop.txt" && echo "ok   b: 에이전트 click이 연 새 창이 탭이 됐다" ||
  { echo "FAIL b: popup 답이 없습니다: $(cat "$tmp/out/pop.txt")" >&2; fail=1; }

# (c) 보는 탭(bg1) 앞뒤의 탭을 열고 닫고, 나눠 보며 숨은 탭에 draw한다.
bg1=$(jq -r '.tabs[] | select(.kind == "terminal" and .id != '"$first"') | .id' "$tmp/out/b1.json" | head -1)
cli selbg tab select "$bg1"
dump c0
check "c: bg1을 본다" ".tabs[] | select(.id == $bg1) | .active" c0
cli closebefore tab close "$browser"
cli newafter tab new terminal --name after --new
dump c1
same "c: 앞 탭을 닫고 뒤에 열어도 보는 탭이 그대로다" '[.tabs[] | select(.active) | .id]' c0 c1
cli split tab split "$first"
dump c2
check "c: 나눠 본다" '.split != null' c2
web=$(jq -r '[.tabs[] | select(.kind == "browser" and (.shown | not)) | .id][0]' "$tmp/out/c2.json")
cli draw2 browser draw rect 1 1 20 20 --tab "$web"
cli eval2 browser eval '1 + 1' --tab "$web"
cli new2 tab new terminal --name later --new
before=$(jq -r '[.tabs[] | select(.shown | not) | .id][0]' "$tmp/out/c2.json")
cli close2 tab close "$before"
dump c3
same "c: 숨은 탭에 draw·eval하고 탭을 여닫아도 보는 탭이 그대로다" '[.tabs[] | select(.active) | .id]' c2 c3
same "c: 나눠 보기 칸이 그대로다" '.split.shown' c2 c3
same "c: 보는 칸이 그대로다" '.split.active' c2 c3

[ $fail = 0 ] && echo "check-background-tabs: ok" || exit 1
