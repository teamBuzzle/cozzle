#!/bin/sh
# Checks that a press on a page whose release never arrives does not leave the app's clicks dead
# (debug app, no screen capture).
#
#   scripts/check-browser-stale-press.sh
#     A web view can swallow a release, for example while its context menu tracks the mouse. For a
#     right press and then a left press on the page, each without a release, it clicks the passkey
#     bar's close button through AppKit like a real mouse (os-down/os-up): the first click must
#     close it, and the page must get no click from the release the app ends for it.
#     The third check hides the press from cozzle's own record, as an unknown way to lose a release would:
#     the click must still work, and only then a hang report must tell.
#     Serves tests/fixtures/stale-press on 127.0.0.1 and stops only the apps and web server it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
check_settings '{"systemNotifications": false}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$root/tests/fixtures/stale-press" > "$tmp/http.log" 2>&1 &
server=$!

# check <name> <press without release> [hidden]
check() {
  out=$tmp/$1
  mkdir -p "$tmp/run/$1" "$tmp/ws" "$out"
  cat > "$out/run.sh" <<RUN
cd "$out"
cozzle browser open "http://127.0.0.1:$port/index.html" --focus > open.txt 2>&1
sleep 2
touch opened
until [ -e go ]; do sleep 0.2; done
cozzle browser eval 'JSON.stringify(window.counts)' > counts.txt 2>&1
touch counted
RUN
  # Run once, from the first cozzle terminal (the shell that has COZZLE_ADDR).
  echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$out/lock\" 2>/dev/null && sh \"$out/run.sh\"" > "$tmp/zdot/.zshrc"
  input=$out/input
  touch "$input"
  COZZLE_TEST_INPUT=$input HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run/$1 "$bin/cozzle" "$tmp/ws" > "$out/app.log" 2>&1 &
  pid=$!
  wait_for() {
    n=0
    until [ -e "$out/$1" ]; do
      n=$((n + 1))
      [ $n -le 120 ] || { echo "check-browser-stale-press($name): no $1" >&2; cat "$out/app.log" >&2; exit 1; }
      sleep 1
    done
  }
  name=$1
  wait_for opened
  put() { printf '%s\n' "$@" >> "$input"; }
  page() { jq -c '[.. | objects | select(has("passkey_notice"))][0]' "$out/$1.json"; }
  # A window started in the background defers drawing; draw so the bar takes its place.
  put draw; sleep 1; put draw; sleep 1
  put "dump $out/before.json"; sleep 2
  before=$(page before)
  [ "$(echo "$before" | jq -r .passkey_notice)" = Unsigned ] || { echo "check-browser-stale-press($name): no passkey bar: $before" >&2; exit 1; }
  # The close button sits at the right end of the 32 px bar right above the page.
  x=$(echo "$before" | jq '.bounds[0] + .bounds[2] - 18')
  y=$(echo "$before" | jq '.bounds[1] - 16')
  px=$(echo "$before" | jq '.bounds[0] + 100')
  py=$(echo "$before" | jq '.bounds[1] + 100')
  put "os-move $px $py" "$2 $px $py" "wait 300"
  [ -z "${3:-}" ] || put forget-page-presses
  put "os-move $x $y" "os-down $x $y" "wait 100" "os-up $x $y" "wait 300" draw; sleep 2
  put "dump $out/after.json"; sleep 2
  after=$(page after)
  [ "$(echo "$after" | jq -r .passkey_notice)" = null ] || { echo "check-browser-stale-press($name): the click on the bar was lost: $after" >&2; grep os-down "$out/app.log" >&2; exit 1; }
  reports=$(cat "$tmp/home/Library/Logs/cozzle/"*-hang.txt 2>/dev/null || true)
  case ${3:-none}:$reports in
    none: | hidden:*"still counted as pressed on a web page"*"button 1 down on a page"*) ;;
    *) echo "check-browser-stale-press($name): wrong hang report: $reports" >&2; exit 1 ;;
  esac
  touch "$out/go"
  wait_for counted
  counts=$(cat "$out/counts.txt")
  [ "$(echo "$counts" | jq -r '.click + .auxclick')" = 0 ] || { echo "check-browser-stale-press($name): the page got a click: $counts" >&2; exit 1; }
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  for h in $(host); do kill "$h" 2>/dev/null || true; done
  echo "check-browser-stale-press($name): ok $counts"
}

check right os-rdown
check left os-down
check hidden os-rdown hidden
echo "check-browser-stale-press: ok"
