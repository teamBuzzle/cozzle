#!/bin/sh
# Checks in a debug app that a terminal reached by shortcut takes the system keyboard back from the page
# clicked before, and that the first key is typed once (macOS, no screen capture).
#
#   scripts/check-page-keyboard.sh
#     Builds debug and starts it in the background with a temp HOME. Keys go through the app's own event queue.
#     An app in the background composes no Korean, so this checks who gets the keys, not the composed text.
#     Stops only the app it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false}'
fail() { echo "check-page-keyboard: $1" >&2; exit 1; }

cat > "$tmp/run.sh" <<RUN
cd "$tmp/out"
"$app_cli" browser open about:blank --split > open.txt 2>&1
touch opened
( until [ -e close ]; do sleep 0.2; done; "$app_cli" tab close 1 > close.txt 2>&1; touch closed ) &
stty -icanon -echo
exec cat > typed.txt
RUN
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

touch "$tmp/input"
COZZLE_TEST_INPUT=$tmp/input HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

put() { printf '%s\n' "$@" >> "$tmp/input"; }
state() {
  rm -f "$tmp/out/state.json"
  put draw "dump $tmp/out/state.json"
  until jq -ce '{responder: .first_responder, limited: .input_method.sources_limited,
    terminal: ([.. | objects | select(.kind? == "terminal")][0].focused),
    page: ([.. | objects | select(.page? != null)][0].page.bounds)}' "$tmp/out/state.json" 2> /dev/null; do sleep 0.2; done
}
# until_state '<jq condition>' '<what>': waits up to 60 s.
until_state() {
  n=0
  until now=$(state) && echo "$now" | jq -e "$1" > /dev/null; do
    n=$((n + 1))
    [ $n -le 60 ] || fail "$2: $now"
    sleep 1
  done
}
typed() { tail -n 1 "$tmp/out/typed.txt" 2> /dev/null; }

n=0
until [ -e "$tmp/out/opened" ]; do
  n=$((n + 1))
  [ $n -le 120 ] || { cat "$tmp/app.log" >&2; fail "the page did not open"; }
  sleep 1
done
before_split=$(state | jq -c .page)
put "split-tab 1 right"
until_state ".page != null and .page != $before_split" "the page did not move beside the terminal"
at=$(state | jq -r '.page | "\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)"')

put "os-down $at" "os-up $at" "page-keyboard $at"
until_state '(.responder | test("WebView")) and .terminal == false' "the page did not get the keyboard"
put "key cmd-alt-left"
until_state '.terminal == true' "the shortcut did not go to the terminal"
put "os-key r 15"
until_state '.responder == "GPUIView"' "the page kept the keyboard"
put "os-key k 40"
n=0
until typed | grep -q 'k$'; do
  n=$((n + 1))
  [ $n -le 60 ] || fail "the second key was not typed"
  sleep 1
done
typed | grep -q 'rk$' && ! typed | grep -q 'rrk$' || fail "the first key was not typed exactly once"

# Typed letters must not be reported as lost.
for _ in 1 2 3 4 5 6; do put "os-key s 1" "wait 400"; done
n=0
until typed | grep -q 'rkssssss$'; do
  n=$((n + 1))
  [ $n -le 60 ] || fail "not every letter was typed"
  sleep 1
done
lost=$(find "$tmp/home" -name input-method.txt)
[ -z "$lost" ] || ! grep "letters lost" "$lost" || fail "typed letters were reported as lost: $(cat "$lost")"

# Reading the limit crashed once while one was set.
put "latin-only on"
until_state '.limited == true' "the limit was not seen"
put "latin-only off"
until_state '.limited == false' "the limit was still seen"
# A page that is closed while it has the keyboard leaves it to the window, where composed text is lost.
put "page-keyboard $at"
until_state '.responder | test("WebView")' "the page did not get the keyboard again"
touch "$tmp/out/close"
until_state '.page == null' "the page was not closed: $(cat "$tmp/out/close.txt" 2> /dev/null)"
until_state '.responder == "GPUIView"' "nobody took the keyboard of the closed page"
put "drop-keyboard" "os-key d 2"
until_state '.responder == "GPUIView"' "the app did not take a keyboard that nobody had"
n=0
until typed | grep -q 'sd$'; do
  n=$((n + 1))
  [ $n -le 60 ] || fail "the key after that was not typed once"
  sleep 1
done
echo "check-page-keyboard: ok"
