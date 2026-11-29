#!/bin/sh
# 브라우저 탭의 WebMCP(`cozzle browser tools`·`call`)를 디버그 앱으로 확인한다(화면을 찍지 않는다).
#
#   scripts/check-webmcp.sh
#     디버그로 빌드해 임시 HOME으로 뒤에서 띄우고, tests/fixtures/webmcp를 127.0.0.1에서 내보낸다.
#     셸은 login으로 떠서 HOME이 실제 홈으로 돌아가므로 ZDOTDIR의 .zshrc가 첫 cozzle 터미널에서
#     cozzle 명령을 돌려 결과를 파일로 남긴다. 그 결과를 검사하고,
#     띄운 앱과 웹 서버만 끈다. 다른 origin iframe은 같은 포트의 localhost로 연다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
mkdir -p "$tmp/home/.config/cozzle" "$tmp/run" "$tmp/ws" "$tmp/out"
echo '{"systemNotifications": false}' > "$tmp/home/.config/cozzle/settings.json"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/tests/fixtures/webmcp" > "$tmp/http.log" 2>&1 &
server=$!

cat > "$tmp/run.sh" <<RUN
cd "$tmp/out"
cozzle browser open "http://127.0.0.1:$port/index.html?other=http://localhost:$port" > open.txt 2>&1
sleep 2
cozzle browser tools > tools.txt 2>&1
cozzle browser call add '{"a":2,"b":3}' > add.txt 2>&1; echo \$? > add.code
cozzle browser call add '{"a":"x","b":1}' > bad.txt 2>&1; echo \$? > bad.code
cozzle browser call fails > fails.txt 2>&1; echo \$? > fails.code
cozzle browser call slow --timeout 1000 > slow.txt 2>&1; echo \$? > slow.code
cozzle browser call ask --timeout 1000 > ask.txt 2>&1; echo \$? > ask.code
cozzle browser call frame_echo '{"x":1}' > echo.txt 2>&1
cozzle browser call cross_origin_tool > cross.txt 2>&1; echo \$? > cross.code
cozzle browser eval 'JSON.stringify(window.checks)' > checks.txt 2>&1
# JSON으로 못 바꾸는 값을 돌려도 앱이 꺼지지 않는다(예전에는 패닉으로 앱이 끝났다).
cozzle browser eval 'NaN' > nan.txt 2>&1
cozzle browser eval 'new Date(0)' > date.txt 2>&1
cozzle browser eval '[1, NaN, Infinity]' > arr.txt 2>&1
cozzle browser eval '(() => { const o = {}; o.o = o; return o; })()' > cyc.txt 2>&1
# 아주 깊게 중첩한 값도 앱을 끝내지 않는다.
cozzle browser eval '(() => { let o = 1; for (let i = 0; i < 100000; i++) o = [o]; return o; })()' > deep.txt 2>&1
# 큰 결과는 앞부분과 전체 파일 경로를 돌려주고, --max를 늘리면 그대로 받는다.
cozzle browser call big '{"n":300000}' > big.txt 2>&1
# 결과 파일은 50개만 남아 아래 잇단 호출이 지우므로 지금 크기를 적어 둔다.
wc -c < "\$(sed -n 's/^path: "*\([^"]*\)"*\$/\1/p' big.txt)" > bigsize.txt 2>&1
cozzle browser call big '{"n":300000}' --max 400000 > bigmax.txt 2>&1
# 큰 결과를 잇달아 불러도 앱이 살아 있다.
i=0; while [ \$i -lt 120 ]; do cozzle browser call big '{"n":200000}' > /dev/null 2>&1 || echo \$i >> many.fail; i=\$((i + 1)); done
cozzle browser eval '1 + 1' > alive.txt 2>&1
cozzle browser console > console.txt 2>&1
touch done
RUN
# 첫 cozzle 터미널(COZZLE_ADDR가 있는 셸)에서 한 번만 돌린다.
mkdir -p "$tmp/zdot"
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run ZDOTDIR=$tmp/zdot SHELL=/bin/zsh "$root/target/debug/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
# 띄운 앱이 연 터미널 호스트(자식)도 함께 끈다.
trap 'pkill -P $pid 2>/dev/null; kill $pid $server 2>/dev/null || true; rm -rf "$tmp"' EXIT

n=0
until [ -e "$tmp/out/done" ]; do
  n=$((n + 1))
  [ $n -le 120 ] || { echo "check-webmcp: 결과를 받지 못했습니다" >&2; cat "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

cd "$tmp/out"
fail() {
  echo "check-webmcp: $1" >&2
  for f in *.txt *.code; do echo "--- $f" >&2; cat "$f" >&2; done
  exit 1
}
grep -q 'add' tools.txt && grep -q 'frame_echo' tools.txt && grep -q 'untrusted' tools.txt || fail "tools 목록"
grep -q 'readOnlyHint: true' tools.txt || fail "annotations"
! grep -q 'cross_origin_tool\|bad name\|gone' tools.txt || fail "보이면 안 되는 도구"
grep -q 'text,"5"' add.txt && [ "$(cat add.code)" = 0 ] || fail "add 결과"
[ "$(cat bad.code)" = 1 ] && grep -q 'input.a' bad.txt || fail "스키마 검사"
[ "$(cat fails.code)" = 1 ] && grep -q 'boom' fails.txt || fail "던진 오류"
[ "$(cat slow.code)" = 1 ] || fail "시간 초과"
[ "$(cat ask.code)" = 0 ] && grep -q 'answered' ask.txt || fail "requestUserInteraction"
grep -q 'x: 1' echo.txt || fail "같은 origin 프레임 도구"
[ "$(cat cross.code)" = 1 ] || fail "다른 origin 프레임 도구"
grep -q '"sameObject":true' checks.txt && grep -q '"badName":"InvalidStateError"' checks.txt \
  && grep -q '"duplicate":"InvalidStateError"' checks.txt && grep -q '"aborted":true' checks.txt || fail "페이지 쪽 API"
grep -q '\[webmcp\] call add' console.txt || fail "console 기록"
grep -q 'truncated: true' big.txt && grep -q 'bytes: ' big.txt && [ "$(cat bigsize.txt)" -gt 300000 ] || fail "큰 결과 파일"
! grep -q 'truncated' bigmax.txt && [ "$(wc -c < bigmax.txt)" -gt 300000 ] || fail "--max"
[ ! -e many.fail ] || fail "잇단 큰 결과 호출"
grep -q '2' alive.txt && kill -0 $pid 2>/dev/null || fail "JSON으로 못 바꾸는 eval 결과 뒤 앱이 살아 있지 않음"
echo "check-webmcp: ok"
