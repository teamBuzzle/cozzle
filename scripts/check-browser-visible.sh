#!/bin/sh
# 보이는 브라우저 탭을 WebKit이 보이는 페이지로 여기는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-browser-visible.sh
#     디버그로 빌드해 임시 HOME으로 뒤에서 띄우고, tests/fixtures/visible을 127.0.0.1에서 내보낸다.
#     보이는 탭에서 document.visibilityState가 visible이고, rAF가 돌고, CSS 전환이 끝까지 가야 한다.
#     뒤에서 띄운 창은 대개 다른 창에 가려져 있어, 가려진 창에서도 그래야 한다는 것까지 본다.
#     보지 않는 탭(뒤에서 연 탭)도 같아야 한다(창 밖에 치워 두고 숨기지 않는다).
#     `device` changes the page's size in a covered window too.
#     띄운 앱과 웹 서버만 끈다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home/.config/cozzle" "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/tests/fixtures/visible" > "$tmp/http.log" 2>&1 &
server=$!

cat > "$tmp/run.sh" <<RUN
cd "$tmp/out"
cozzle browser open "http://127.0.0.1:$port/index.html" --split > open.txt 2>&1
sleep 1
cozzle browser eval 'state()' > before.txt 2>/dev/null
cozzle browser eval 'probe()' > probe.txt 2>/dev/null
sleep 1
cozzle browser eval 'state()' > after.txt 2>/dev/null
cozzle browser device mobile > device.txt 2>&1
cozzle browser eval innerWidth > mobile.txt 2>/dev/null
cozzle browser device fit >> device.txt 2>&1
cozzle browser eval innerWidth > fit.txt 2>/dev/null
cozzle browser open "http://127.0.0.1:$port/index.html" --new --name bg > bg-open.txt 2>&1
sleep 1
cozzle browser eval 'state()' --name bg > bg-before.txt 2>/dev/null
sleep 1
cozzle browser eval 'state()' --name bg > bg-after.txt 2>/dev/null
touch done
RUN
# 첫 cozzle 터미널(COZZLE_ADDR가 있는 셸)에서 한 번만 돌린다.
mkdir -p "$tmp/zdot"
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run ZDOTDIR=$tmp/zdot SHELL=/bin/zsh "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

n=0
until [ -e "$tmp/out/done" ]; do
  n=$((n + 1))
  [ $n -le 120 ] || { echo "check-browser-visible: 결과를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

cd "$tmp/out"
fail() {
  echo "check-browser-visible: $1" >&2
  for f in *.txt; do echo "--- $f" >&2; cat "$f" >&2; done
  exit 1
}
grep -q '"visibility":"visible"' before.txt || fail "보이는 탭이 hidden으로 보임"
frames() { sed -n 's/.*"frames":\([0-9]*\).*/\1/p' "$1"; }
[ "$(frames after.txt)" -gt "$(frames before.txt)" ] || fail "rAF가 돌지 않음"
grep -q '"ended":true' after.txt && grep -q '"height":100' after.txt || fail "CSS 전환이 끝나지 않음"
# Shrunk to fit the pane, the page is a few pixels off the device's 390. The pane is wider than that, and narrower
# than the size a page has before it was ever drawn.
between() { [ "$1" -gt "$2" ] 2>/dev/null && [ "$1" -lt "$3" ]; }
between "$(cat mobile.txt)" 379 401 || fail "device mobile did not give the page its width"
between "$(cat fit.txt)" 400 1000 || fail "device fit did not give the page the width of its pane"
# 보지 않는 탭(뒤에서 연 탭)도 숨기지 않고 창 밖에 두므로 보이는 페이지이고 rAF가 1초에 수십 번 돈다.
grep -q '"visibility":"visible"' bg-before.txt || fail "보지 않는 탭이 hidden으로 보임"
[ "$(frames bg-after.txt)" -gt "$(( $(frames bg-before.txt) + 20 ))" ] || fail "보지 않는 탭의 rAF가 느려짐"
echo "check-browser-visible: ok"
