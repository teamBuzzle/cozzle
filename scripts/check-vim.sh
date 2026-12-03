#!/bin/sh
# Checks Vim keys in a file editor tab with a debug app (no screen capture).
#
#   scripts/check-vim.sh
#     Builds the debug app, starts it in the background with a temp HOME and folder and Vim keys on,
#     opens a file, runs normal, insert and ex commands, and checks the saved file and the state dump.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-vim: needs jq" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bin cozzle
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
check_settings '{"editorVimMode": true}'
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
printf 'one\ntwo\nthree\n' > "$tmp/ws/a.txt"
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

# `jdd` deletes "two", `A!` + Esc appends, `:w` saves; Esc in normal mode stays in the editor.
cat >> "$tmp/input" <<IN
wait 3000
open $tmp/ws/a.txt
wait 800
type jdd
type A!
key escape
key escape
type :w
key enter
wait 800
type 2d
dump $tmp/out/state.json
IN
n=0
until [ -s "$tmp/out/state.json" ]; do
  n=$((n + 1))
  [ $n -le 60 ] || { echo "check-vim: no state" >&2; exit 1; }
  sleep 1
done

saved=$(cat "$tmp/ws/a.txt")
tab=$(jq -c ".editor" "$tmp/out/state.json")
if [ "$saved" != "$(printf 'one\nthree!')" ] || ! printf "%s\n" "$tab" | jq -e '.vim == "Normal2d" and .dirty == false' >/dev/null; then
  echo "check-vim: failed" >&2
  printf 'saved: %s\n' "$saved" >&2
  printf "%s\n" "$tab" | jq -c '{vim, dirty, cursor, value, focused}' >&2
  exit 1
fi
echo "check-vim: ok"
