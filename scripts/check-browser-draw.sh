#!/bin/sh
# `cozzle browser draw`가 대상 위에 정확히 그려지는지 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-browser-draw.sh
#     디버그로 빌드해 임시 HOME(확대 125%)으로 뒤에서 띄우고, tests/fixtures/draw를 127.0.0.1에서 내보낸다.
#     첫 cozzle 터미널에서 ZDOTDIR의 .zshrc가 스크롤한 페이지·변형된 상자·안쪽 스크롤·iframe·고정 요소에
#     그리고(앱 상자가 스크롤하는 페이지도), 그린 상자와 대상의 화면 영역 차이를 eval로 읽어 파일로 남긴다. 기기 맞춤과 모바일 두 번 본다.
#     차이가 모두 1px 미만이어야 한다. 띄운 앱과 웹 서버만 끈다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home/.config/cozzle" "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false, "browser": {"zoom": 1.25}}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/tests/fixtures/draw" > "$tmp/http.log" 2>&1 &
server=$!

echo "cd \"$tmp/out\"; port=$port" > "$tmp/run.sh"
cat >> "$tmp/run.sh" <<'RUN'
js() { cozzle browser eval "$1" 2>/dev/null; }
# 이름, 확인식, draw 인자: 지우고 그린 뒤 차이를 적는다.
check() {
  name=$1 expr=$2
  shift 2
  cozzle browser draw clear > /dev/null 2>&1
  cozzle browser draw "$@" >> draw.log 2>&1
  sleep 0.3
  echo "$prefix$name $(js "$expr")" >> results.txt
}
# 이름, 페이지를 움직이는 식, 확인식: 그린 뒤 스크롤해도 따라가는지 적는다.
follow() {
  js "$2" > /dev/null
  sleep 0.4
  echo "$prefix$1 $(js "$3")" >> results.txt
}
cases() {
  js 'scrollTo(0, 500); document.getElementById("scroller").scrollTop = 150; frame.contentWindow.scrollTo(0, 40); 1' > /dev/null
  sleep 0.3
  check plain 'diff("#plain", 6)' box '#plain' --label plain
  check moved 'diff("#inmoved", 6)' box '#inmoved'
  check highlight 'diff("#inmoved", 2)' highlight '#inmoved'
  check inscroll 'diff("#inscroll", 6)' box '#inscroll'
  follow inscroll-follow 'document.getElementById("scroller").scrollTop += 60; 1' 'diff("#inscroll", 6)'
  follow inscroll-page 'scrollBy(0, 80); 1' 'diff("#inscroll", 6)'
  check frame 'diff("#inframe", 6)' box '#inframe'
  follow frame-follow 'frame.contentWindow.scrollBy(0, 30); 1' 'diff("#inframe", 6)'
  check fixed 'diff("#fixed", 6)' box '#fixed'
  follow fixed-follow 'scrollBy(0, 120); 1' 'diff("#fixed", 6)'
  check label 'labelOut()' box '#edge' --label '로그인 버튼 아래에 있는 고객센터 링크를 눌러 문의 내역을 확인하세요'
  cozzle browser draw clear > /dev/null 2>&1
  for i in 0 1 2 3 4 5 6 7; do cozzle browser draw box "#g$i" --label "고객 문의 항목 $i 상세 보기" >> draw.log 2>&1; done
  sleep 0.3
  echo "${prefix}labels $(js 'labelsClash()')" >> results.txt
  check coords 'diffAt(100, 1000, 50, 40)' rect 100 1000 50 40
  follow coords-follow 'scrollBy(0, -200); 1' 'diffAt(100, 1000, 50, 40)'
  # snapshot ref도 같은 자리에 그린다(iframe 안 단추).
  ref=$(cozzle browser snapshot 2>&1 | grep 'frame button' | grep -o 'e[0-9][0-9]*' | head -1)
  check ref 'diff("#inframe", 6)' box "$ref"
  echo "$prefix $(js 'JSON.stringify({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio, vis: document.visibilityState })')" >> view.txt
}
cozzle browser open "http://127.0.0.1:$port/index.html" --focus > open.txt 2>&1
# 뒤에 띄운 창은 그리기가 미뤄져 확대·기기 크기가 웹뷰에 늦게 닿는다. 한 프레임씩 그리게 한다.
frame() { echo draw >> ../input; sleep 1; echo draw >> ../input; sleep 1; }
frame
prefix=fit/ cases
cozzle browser device mobile > device.txt 2>&1
frame
prefix=mobile/ cases
# 문서 대신 앱 상자가 스크롤하고 html에 zoom이 걸린 페이지.
cozzle browser open "http://127.0.0.1:$port/app.html" > open.txt 2>&1
sleep 2
prefix=app/
js 'document.getElementById("app").scrollTop = 1200; 1' > /dev/null
check deep 'diff("#deep", 6)' box '#deep' --label deep
follow deep-follow 'document.getElementById("app").scrollTop += 90; 1' 'diff("#deep", 6)'
# A drawing on a tab out of view stays in that tab: nothing is painted until the tab is seen.
# The CLI prints `key: value` lines.
tabid() { grep -E -o '^"?tab"?: *[0-9]+' | grep -o '[0-9]*$' | head -1; }
seen=$(cozzle browser info 2>&1 | tabid)
cozzle browser open "http://127.0.0.1:$port/index.html" --new --name hidden > hidden-open.txt 2>&1
hidden=$(cozzle browser info --name hidden 2>&1 | tabid)
cozzle browser info --tab "$seen" --focus > /dev/null 2>&1
frame
cozzle browser draw box '#plain' --label hidden-tab --tab "$hidden" > hidden-draw.txt 2>&1
sleep 0.3
layer='!!document.querySelector("#__cozzle_draw text")'
{
  echo "drawn $(grep -E -o '^"?shown"?: *[a-z]+' hidden-draw.txt | grep -o '[a-z]*$')"
  echo "hidden-layer $(cozzle browser eval "$layer" --tab "$hidden" 2>/dev/null)"
  echo "seen-label $(cozzle browser eval '[...document.querySelectorAll("#__cozzle_layer text")].some((t) => t.textContent === "hidden-tab")' --tab "$seen" 2>/dev/null)"
} > hidden.txt
cozzle browser info --tab "$hidden" --focus > /dev/null 2>&1
frame
echo "shown-layer $(cozzle browser eval "$layer" --tab "$hidden" 2>/dev/null)" >> hidden.txt
touch done
RUN
# 첫 cozzle 터미널(COZZLE_ADDR가 있는 셸)에서 한 번만 돌린다.
mkdir -p "$tmp/zdot"
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

touch "$tmp/input"
COZZLE_TEST_INPUT=$tmp/input HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run ZDOTDIR=$tmp/zdot SHELL=/bin/zsh "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

n=0
until [ -e "$tmp/out/done" ]; do
  n=$((n + 1))
  [ $n -le 180 ] || { echo "check-browser-draw: 결과를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

cd "$tmp/out"
cat results.txt view.txt
[ "$(wc -l < results.txt)" -eq 32 ] || { cat draw.log open.txt device.txt >&2; echo "check-browser-draw: 결과가 모자랍니다" >&2; exit 1; }
# 값은 따옴표가 붙어 나올 수 있다. 숫자가 아니거나 1px 이상이면 실패.
bad=$(tr -d '"' < results.txt | awk '$2 !~ /^[0-9.]+$/ || $2 + 0 >= 1')
[ -z "$bad" ] || { echo "check-browser-draw: 어긋남" >&2; echo "$bad" >&2; cat draw.log >&2; exit 1; }
# 모바일로 바꾼 뒤 웹뷰 크기가 실제로 바뀌어야 모바일에서 본 것이다.
[ "$(sed -n 1p view.txt | cut -d' ' -f2-)" != "$(sed -n 2p view.txt | cut -d' ' -f2-)" ] || { echo "check-browser-draw: 기기 크기가 바뀌지 않았습니다" >&2; exit 1; }
printf 'drawn false\nhidden-layer false\nseen-label false\nshown-layer true\n' > hidden-want.txt
tr -d '"' < hidden.txt | diff hidden-want.txt - || { echo "check-browser-draw: a hidden tab's drawing showed, or did not come back" >&2; cat hidden-open.txt hidden-draw.txt >&2; exit 1; }
echo "check-browser-draw: ok"
