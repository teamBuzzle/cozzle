#!/bin/sh
# Checks big files in editor tabs with a debug app (no screen capture).
#
#   scripts/check-large-file.sh [MB...]
#     Builds the debug app and, for each size (default 2 5 10 19.9 21), opens a generated file in a fresh
#     app, types five keys and prints how long the open, the first frame and each key took (the
#     `took` lines that a debug app logs for `COZZLE_TEST_INPUT` commands). Files up to 20 MB must be
#     editable; bigger ones must open read-only and keep their text.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-large-file: needs jq" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bin cozzle
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
[ $# -gt 0 ] || set -- 2 5 10 19.9 21
for mb in "$@"; do
  python3 -c '
import sys
mb, path = float(sys.argv[1]), sys.argv[2]
line = "fn item_{0}(x: u64) -> u64 {{ let y = x * {0} + 7; y.wrapping_add({0}) }} // note {0}\n"
out, n, size = [], 0, 0
while size < mb * 1024 * 1024:
    s = line.format(n); out.append(s); size += len(s); n += 1
open(path, "w").write("".join(out))' "$mb" "$tmp/ws/f$mb.rs"
  : > "$tmp/input"
  rm -f "$tmp/out/state.json"
  HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
    "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
  pid=$!
  {
    echo "wait 3000"
    echo "open $tmp/ws/f$mb.rs"
    echo "draw"
    echo "wait 2000"
    for i in 1 2 3 4 5; do echo "type x"; echo "draw"; done
    echo "dump $tmp/out/state.json"
  } >> "$tmp/input"
  n=0
  until [ -s "$tmp/out/state.json" ]; do
    n=$((n + 1))
    kill -0 "$pid" 2>/dev/null && [ $n -le 240 ] || { echo "check-large-file: no state for $mb MB" >&2; exit 1; }
    sleep 1
  done
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  pid=
  echo "== $mb MB"
  grep -E "^took .*: (open|draw|type)" "$tmp/app.log" | sed "s|$tmp/ws/||"
  want=$(awk -v mb="$mb" 'BEGIN { print (mb > 20) ? "true" : "false" }')
  jq -e --argjson ro "$want" '.editor
    | .read_only == $ro and ((.value | startswith("xxxxx")) == ($ro | not))' "$tmp/out/state.json" >/dev/null || {
    echo "check-large-file: $mb MB: expected read_only=$want" >&2
    jq -c '.editor | {read_only, dirty, cursor}' "$tmp/out/state.json" >&2
    exit 1
  }
done
echo "check-large-file: ok"
