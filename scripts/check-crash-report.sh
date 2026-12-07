#!/bin/sh
# Checks the local crash and hang reports with a debug app (no screen capture).
#
#   scripts/check-crash-report.sh
#     Starts a debug app in the background with a temp HOME and XDG_RUNTIME_DIR, then:
#     (a) blocks the UI thread for 8 s: a hang report appears, and records the recovery
#     (b) panics on a spawned thread: a panic report with thread, message, location and backtrace appears
#     (c) restarts the app: the state dump has one crash alert pointing at the reports
#     (d) restarts again: no new reports, so no alert
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-crash-report: jq is needed" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/out" "$tmp/ws"
check_settings '{"systemNotifications": false, "language": "en"}'
case $(uname) in
  Darwin) logs=$tmp/home/Library/Logs/cozzle ;;
  *) logs=$XDG_STATE_HOME/cozzle/logs ;;
esac

start() {
  : > "$tmp/input"
  HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" "$tmp/ws" >> "$tmp/app.log" 2>&1 &
  pid=$!
}
send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_for() { # description, test command...
  what=$1; shift
  n=0
  until "$@"; do
    n=$((n + 1))
    [ $n -le 60 ] || { echo "check-crash-report: no $what" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
has() { ls "$logs"/cozzle-*-"$1".txt > /dev/null 2>&1; }
dump() { rm -f "$tmp/out/$1.json"; send 'wait 500' "dump $tmp/out/$1.json"; wait_for "$1 dump" test -s "$tmp/out/$1.json"; }
fail=0
check() { # name, command...
  name=$1; shift
  if "$@" > /dev/null; then echo "ok   $name"; else echo "FAIL $name" >&2; fail=1; fi
}

start
dump first
check "first launch: no alert" jq -e '[.alerts[] | select(.title == "cozzle crashed or froze")] | length == 0' "$tmp/out/first.json"

# (a) Hang.
send 'crash-test hang 8000'
wait_for "hang report" has app-hang
wait_for "recovery line" grep -q '^Recovered after' "$logs"/cozzle-*-app-hang.txt
hang=$(ls "$logs"/cozzle-*-app-hang.txt)
check "a: one hang report" test "$(ls "$logs"/cozzle-*-app-hang.txt | wc -l)" -eq 1
check "a: hang report header" grep -q '^cozzle hang report$' "$hang"

# (b) Panic on a spawned thread: the same hook, without aborting the app (no system crash dialog).
send 'crash-test panic'
wait_for "panic report" has app-panic
report=$(ls "$logs"/cozzle-*-app-panic.txt)
wait_for "backtrace" grep -q 'test_input' "$report"
check "b: thread name" grep -q '^thread: crash-test$' "$report"
check "b: panic message" grep -q '^message: crash-test panic$' "$report"
check "b: panic location" grep -q '^location: src/test_input.rs:' "$report"
check "b: version" grep -q "^version: " "$report"
check "b: app still running" kill -0 "$pid"
kill "$pid"
wait "$pid" 2>/dev/null || true
pid=

# (c) Next launch tells the user once.
start
dump second
check "c: one crash alert" jq -e '[.alerts[] | select(.title == "cozzle crashed or froze")] | length == 1' "$tmp/out/second.json"
check "c: counts both reports" jq -e '[.alerts[] | select(.title == "cozzle crashed or froze")][0].body | startswith("Reports saved on this computer: 2.")' "$tmp/out/second.json"
kill "$pid"
wait "$pid" 2>/dev/null || true
pid=

# (d) Nothing new: no alert.
start
dump third
check "d: no alert without new reports" jq -e '[.alerts[] | select(.title == "cozzle crashed or froze")] | length == 0' "$tmp/out/third.json"

[ $fail = 0 ] && echo "check-crash-report: ok" || exit 1
