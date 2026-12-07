#!/bin/sh
# Checks the passkey bar of a build without the passkey entitlement in a debug app (no screen capture).
#
#   scripts/check-browser-passkey.sh
#     Builds debug, starts it in the background with a temp HOME and serves tests/fixtures/passkey on
#     127.0.0.1. The page asks for a passkey on load: the request must be refused and the bar shown.
#     A click on the bar's close button, sent through AppKit like a real mouse (os-down/os-up), must
#     close it. Stops only the app and web server it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/tests/fixtures/passkey" > "$tmp/http.log" 2>&1 &
server=$!

cat > "$tmp/run.sh" <<RUN
cd "$tmp/out"
cozzle browser open "http://127.0.0.1:$port/index.html" --focus > open.txt 2>&1
sleep 2
touch opened
RUN
# Run once, from the first cozzle terminal (the shell that has COZZLE_ADDR).
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

touch "$tmp/input"
COZZLE_TEST_INPUT=$tmp/input HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

n=0
until [ -e "$tmp/out/opened" ]; do
  n=$((n + 1))
  [ $n -le 120 ] || { echo "check-browser-passkey: the page did not open" >&2; cat "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

put() { printf '%s\n' "$@" >> "$tmp/input"; }
page() { jq -c '[.. | objects | select(has("passkey_notice"))][0]' "$tmp/out/$1.json"; }
# A window started in the background defers drawing; draw so the bar takes its place.
put draw; sleep 1; put draw; sleep 1
put "dump $tmp/out/before.json"; sleep 2
before=$(page before)
[ "$(echo "$before" | jq -r .passkey_notice)" = Unsigned ] || { echo "check-browser-passkey: no passkey bar: $before" >&2; exit 1; }
# The close button sits at the right end of the 32 px bar right above the page.
x=$(echo "$before" | jq '.bounds[0] + .bounds[2] - 18')
y=$(echo "$before" | jq '.bounds[1] - 16')
put "os-move $x $y" "os-down $x $y" "wait 100" "os-up $x $y" "wait 300" draw; sleep 2
put "dump $tmp/out/after.json"; sleep 2
after=$(page after)
[ "$(echo "$after" | jq -r .passkey_notice)" = null ] || { echo "check-browser-passkey: the bar did not close: $after" >&2; grep os-down "$tmp/app.log" >&2; exit 1; }
echo "check-browser-passkey: ok"
