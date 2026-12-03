#!/bin/sh
# Checks browser Design Mode in a debug app (macOS, no screen capture).
#
#   scripts/check-browser-design.sh [shot-dir]
#     Builds the debug app (with the `shot` feature when shot-dir is given), starts it in the
#     background with a temp HOME and XDG_RUNTIME_DIR, serves tests/fixtures/design on 127.0.0.1 and
#     opens a terminal tab whose stub `claude` writes what it receives to a file. Turns Design Mode on,
#     clicks the link through OS mouse events, types an instruction and presses Enter, then checks
#     that the page saw no click and did not navigate, and that the agent got the fenced note with
#     the selector, source attribute, instruction and an existing screenshot file.
#     With shot-dir, the app draws its own frame to design-on.png and design-card.png there, and the
#     element screenshot is copied to element.png.
#     Stops only the app, web server and terminal host it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-browser-design: needs jq" >&2; exit 1; }
[ "$(uname)" = Darwin ] || { echo "check-browser-design: macOS only" >&2; exit 0; }
shots=${1:-}
if [ -n "$shots" ]; then
  mkdir -p "$shots"
  shots=$(cd "$shots" && pwd)
  cargo build --manifest-path "$root/Cargo.toml" --bins --features shot
else
  cargo build --manifest-path "$root/Cargo.toml" --bins
fi
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out" "$tmp/agent"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/tests/fixtures/design" > "$tmp/http.log" 2>&1 &
server=$!
# A long-running "claude" in front of a terminal tab: cozzle sends the note to it.
printf '#!/bin/sh\ncat >> "%s"\n' "$tmp/out/agent.txt" > "$tmp/agent/claude"
chmod +x "$tmp/agent/claude"

: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 60 ] || { echo "check-browser-design: no $1" >&2; cat "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
state() { send 'draw' 'wait 300' 'draw' "dump $tmp/out/$1.json"; wait_file "$tmp/out/$1.json"; }
ep=$tmp/run/cozzle/app.json
wait_file "$ep"
cli() {
  COZZLE_ADDR=$(jq -r .addr "$ep") COZZLE_TOKEN=$(jq -r .token "$ep") COZZLE_PID=$pid \
    "$bin/cozzle-cli" "$@"
}
fail=0
check() { # name, condition
  if [ "$2" = true ]; then echo "ok   $1"; else echo "FAIL $1" >&2; fail=1; fi
}

cli tab new terminal --run "$tmp/agent/claude" > /dev/null
sleep 2
cli browser open "http://127.0.0.1:$port/index.html" --focus > /dev/null
cli browser wait .buy > /dev/null
cli browser design on > /dev/null
state on
[ -n "$shots" ] && send "shot $shots/design-on.png"
check "agent tab is detected" "$(jq '[.tabs[] | select(.agent == "claude")] | length == 1' "$tmp/out/on.json")"

# Window point of the link: web view frame plus the element's place in the page.
rect=$(cli browser eval 'JSON.stringify(document.querySelector(".buy.primary").getBoundingClientRect())' | tr -d '\\' | sed 's/^"//; s/"$//')
frame=$(jq -c '[.tabs[] | select(.kind == "browser") | .page.native.frame][0]' "$tmp/out/on.json")
x=$(jq -n --argjson r "$rect" --argjson f "$frame" '$f[0] + $r.x + $r.width / 2 | floor')
y=$(jq -n --argjson r "$rect" --argjson f "$frame" '$f[1] + $r.y + $r.height / 2 | floor')
send "os-move $x $y" 'wait 300' "os-down $x $y" 'wait 100' "os-up $x $y" 'wait 1500'
state card
[ -n "$shots" ] && send "shot $shots/design-card.png"
send 'wait 300' 'type make it blue' 'wait 300' 'key enter'
wait_file "$tmp/out/agent.txt"
sleep 1

clicks=$(cli browser eval 'window.pageClicks')
url=$(cli browser eval 'location.pathname')
note=$tmp/out/agent.txt
check "the page saw no click" "$(echo "$clicks" | grep -q '0' && echo true || echo false)"
check "the page did not navigate" "$(echo "$url" | grep -q 'index.html' && echo true || echo false)"
check "note header" "$(grep -q '^\[cozzle Design Mode\]' "$note" && echo true || echo false)"
check "selector" "$(grep -q '^selector: #shop > div > a:nth-of-type(1)' "$note" && echo true || echo false)"
check "source attribute" "$(grep -q '^source: data-source=src/Shop.tsx:12' "$note" && echo true || echo false)"
check "styles" "$(grep -q '^background: rgb(30, 120, 255)' "$note" && echo true || echo false)"
check "instruction last" "$(grep -q 'asks: make it blue$' "$note" && echo true || echo false)"
shot=$(sed -n 's/^Element screenshot: //p' "$note" | tr -d '\r')
check "screenshot file" "$([ -n "$shot" ] && [ -s "$shot" ] && echo true || echo false)"
check "design off" "$(cli browser design off | grep -q false && echo true || echo false)"
[ -n "$shot" ] && [ -n "$shots" ] && cp "$shot" "$shots/element.png"
if [ $fail -ne 0 ]; then
  echo "--- note" >&2; cat "$note" >&2
  echo "--- app log" >&2; tail -40 "$tmp/app.log" >&2
  exit 1
fi
echo "check-browser-design: ok"
