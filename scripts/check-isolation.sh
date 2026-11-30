#!/bin/sh
# Checks that a test app's terminal stays inside the test sandbox from check-lib.sh (no screen capture).
#
#   scripts/check-isolation.sh
#     Builds a debug app, starts it in the background with a temporary HOME, and asks its first terminal
#     for HOME, the `claude` on PATH (cozzle wraps it in a shell function) and what running it does. The real `claude` must never start.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-isolation: needs jq" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out"
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
probe='clear; echo "H=$HOME"; echo "C=$(whence -p claude)"; claude; echo "X=$?"'
send 'wait 3000' "type $probe" 'key enter'
# Dump until the probe has finished (`X=` line) or 30 tries pass.
n=0
rows=
until printf '%s\n' "$rows" | grep -q '^X='; do
  n=$((n + 1))
  [ $n -le 30 ] || break
  rm -f "$tmp/out/a.json"
  send 'wait 1000' 'draw' "dump-menu $tmp/out/a.json"
  m=0
  until [ -s "$tmp/out/a.json" ]; do
    m=$((m + 1))
    [ $m -le 90 ] || { echo "check-isolation: no state dump" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
  rows=$(jq -r '.terminals[0].rows[] | sub(" +$"; "")' "$tmp/out/a.json")
done
fail=0
for want in "H=$tmp/home" "C=$tmp/stub/claude" "blocked in test" "X=97"; do
  if printf '%s\n' "$rows" | grep -qxF -- "$want"; then
    echo "ok   $want"
  else
    echo "FAIL $want" >&2
    fail=1
  fi
done
[ $fail = 0 ] && echo "check-isolation: ok" || { printf '%s\n' "$rows" >&2; exit 1; }
