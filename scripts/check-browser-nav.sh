#!/bin/sh
# 브라우저 이동(`cozzle browser open`·back·forward)이 실제 문서와 주소를 맞게 남기는지 디버그 앱으로 확인한다.
#
#   scripts/check-browser-nav.sh
#     디버그로 빌드해 임시 HOME으로 뒤에서 띄우고, tests/fixtures/browser-nav/server.py를 127.0.0.1에서 연다.
#     첫 cozzle 터미널이 zshrc에서 run.sh를 돌려 결과를 파일로 남기면 검사하고, 띄운 앱과 서버만 끈다.
#     각 경우마다 `browser info`의 url이 문서의 location.href와 같고 본문이 기대한 페이지인지 본다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home/.config/cozzle" "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 "$root/tests/fixtures/browser-nav/server.py" "$port" > "$tmp/http.log" 2>&1 &
server=$!
u="http://127.0.0.1:$port"

cat > "$tmp/run.sh" <<RUN
cd "$tmp/out"
# 이름: info의 url | location.href | 본문 id
state() {
  info=\$(cozzle browser info \$2 2>&1 | tr -d '\n')
  href=\$(cozzle browser eval 'location.href' \$2 2>/dev/null | tr -d '\n')
  body=\$(cozzle browser eval 'document.body && document.body.id' \$2 2>/dev/null | tr -d '\n')
  echo "\$info|\$href|\$body" > "\$1.state"
}
cozzle browser open "$u/page/a" > open-a.txt 2>&1; echo \$? > open-a.code
state a

# 빠르게 이어 연 open: 마지막 페이지가 남아야 한다.
cozzle browser open "$u/slow/b?ms=1500" > rapid-b.txt 2>&1 &
sleep 0.2
cozzle browser open "$u/page/c" > rapid-c.txt 2>&1; echo \$? > rapid-c.code
wait
state rapid

# 느린 페이지를 여는 중의 info는 아직 옛 문서 주소다. 도중에 다른 open을 하면 마지막 것이 남는다.
cozzle browser open "$u/slow/d?ms=3000" > slow-d.txt 2>&1 &
d=\$!
sleep 0.5
state loading
cozzle browser open "$u/page/e" > slow-e.txt 2>&1; echo \$? > slow-e.code
wait \$d; echo \$? > slow-d.code
state slow

# 문서가 바뀌지 않는 이동(204)·연결 실패: 오류로 답하고 주소는 그대로다.
cozzle browser open "$u/nocontent" > nocontent.txt 2>&1; echo \$? > nocontent.code
state nocontent
cozzle browser open "$u/refuse" > refuse.txt 2>&1; echo \$? > refuse.code
state refuse

# back·forward는 실제로 옮겨 간 문서를 답한다.
cozzle browser back > back.txt 2>&1; echo \$? > back.code
state back
cozzle browser forward > forward.txt 2>&1; echo \$? > forward.code
state forward

# 같은 문서 안 이동(#)은 기다리지 않고 끝난다.
cozzle browser open "$u/page/e#x" > hash.txt 2>&1; echo \$? > hash.code
state hash

# 보이지 않는(뒤에 만든) 이름 탭을 다시 쓴다.
cozzle browser open "$u/page/f" --name bg > bg1.txt 2>&1
cozzle browser open "$u/page/g" --name bg > bg2.txt 2>&1; echo \$? > bg2.code
state bg "--name bg"
state fg "--tab 1"
cozzle browser tabs > tabs.txt 2>&1
touch done
RUN
mkdir -p "$tmp/zdot"
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run ZDOTDIR=$tmp/zdot SHELL=/bin/zsh "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

n=0
until [ -e "$tmp/out/done" ]; do
  n=$((n + 1))
  [ $n -le 180 ] || { echo "check-browser-nav: 결과를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

cd "$tmp/out"
fail() {
  echo "check-browser-nav: $1" >&2
  for f in *.txt *.code *.state; do echo "--- $f" >&2; cat "$f" >&2; done
  exit 1
}
# 상태 파일이 info url = location.href, 본문 = 기대한 id인지.
expect() {
  s=$(cat "$1.state")
  info=${s%%|*}; rest=${s#*|}; href=${rest%%|*}; body=${rest#*|}
  case "$info" in *"\"url\": \"$href\""* | *"url: $href"* | *"$href"*) ;; *) fail "$1: info 주소와 문서 주소가 다름" ;; esac
  case "$href" in *"$2"*) ;; *) fail "$1: 주소가 $2가 아님" ;; esac
  case "$body" in *"$3"*) ;; *) fail "$1: 본문이 $3이 아님" ;; esac
}
[ "${CHECK_DUMP:-}" ] && for f in *.txt *.code *.state; do echo "--- $f"; cat "$f"; done
[ "$(cat open-a.code)" = 0 ] || fail "open a"
expect a /page/a a
expect rapid /page/c c
# Chromium answers an eval sent while a page loads in the new document, and shows its own error page
# under the address that failed, so the old document is not what these checks show there.
[ -n "${CHECK_CHROMIUM:-}" ] || expect loading /page/c c
expect slow /page/e e
[ "$(cat slow-e.code)" = 0 ] || fail "slow 도중 open"
[ -n "${CHECK_CHROMIUM:-}" ] || { [ "$(cat slow-d.code)" != 0 ] && grep -qi 'cancel\|취소' slow-d.txt; } || fail "가로챈 open이 오류로 답하지 않음"
[ "$(cat nocontent.code)" != 0 ] || fail "204 open이 오류로 답하지 않음"
expect nocontent /page/e e
[ "$(cat refuse.code)" != 0 ] || fail "끊긴 open이 오류로 답하지 않음"
[ -n "${CHECK_CHROMIUM:-}" ] || expect refuse /page/e e
[ "$(cat hash.code)" = 0 ] || fail "# 이동"
expect hash '/page/e#x' e
# The failed address is in Chromium's history, so one step back is the page before it.
if [ -n "${CHECK_CHROMIUM:-}" ]; then expect back /page/e e; else expect back /page/c c; fi
[ -n "${CHECK_CHROMIUM:-}" ] || expect forward /page/e e
[ "$(cat bg2.code)" = 0 ] || fail "뒤 탭 open"
expect bg /page/g g
expect fg /page/e e
echo "check-browser-nav: ok"
