#!/bin/sh
# Checks the debugger end to end with a debug app and debugpy (no screen capture).
#
#   scripts/check-debugger.sh [python] [shots-dir]
#     Builds the debug app and starts it with a temp HOME and folder. `python` is an interpreter that
#     has debugpy (default: python3 on PATH); it goes into the temp user's debug.json. Opens a script,
#     sets a breakpoint with F9, starts with F5, checks that the repository's launch.json asks first,
#     presses Run, and checks the stop, stack, variables, console and the program's output. With a
#     shots folder it also saves the window at the prompt and at the stop (`shot` feature).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-debugger: needs jq" >&2; exit 1; }
python=${1:-$(command -v python3)}
"$python" -I -c "import debugpy" 2>/dev/null || { echo "check-debugger: skipped, $python has no debugpy" >&2; exit 0; }
shots=${2:-}
if [ -n "$shots" ]; then
  mkdir -p "$shots"
  cargo build --manifest-path "$root/Cargo.toml" --bin cozzle --features shot
else
  cargo build --manifest-path "$root/Cargo.toml" --bin cozzle
fi
tmp=$(cd "$(mktemp -d)" && pwd -P)
. "$root/scripts/check-lib.sh"
check_settings '{}'
mkdir -p "$tmp/run" "$tmp/ws/.cozzle" "$tmp/out" "$tmp/home/.config/cozzle"
jq -n --arg p "$python" '{adapters: {python: [$p, "-I", "-m", "debugpy.adapter"]}}' > "$tmp/home/.config/cozzle/debug.json"
printf 'def twice(n):\n    doubled = n * 2\n    return doubled\n\nprint("total", twice(21))\n' > "$tmp/ws/main.py"
cat > "$tmp/ws/.cozzle/launch.json" <<'JSON'
{"configurations": [{"name": "main", "type": "python", "program": "${workspaceFolder}/main.py",
  "preLaunchTask": "ignored"}]}
JSON
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

dump() {
  rm -f "$tmp/out/$1.json"
  printf 'dump %s\n' "$tmp/out/$1.json" >> "$tmp/input"
  n=0
  until [ -s "$tmp/out/$1.json" ]; do
    n=$((n + 1))
    [ $n -le 60 ] || { echo "check-debugger: no state" >&2; exit 1; }
    sleep 1
  done
}

shot() {
  [ -n "$shots" ] || return 0
  printf 'draw\nshot %s\nwait 500\n' "$shots/$1.png" >> "$tmp/input"
}

fail() {
  echo "check-debugger: $1" >&2
  jq -c '.debug' "$tmp/out/$2.json" >&2
  exit 1
}

# Line 2 (`doubled = n * 2`): F9 sets the breakpoint, F5 asks before running the repository's config.
cat >> "$tmp/input" <<IN
wait 3000
open $tmp/ws/main.py
wait 800
key down
key f9
key f5
wait 800
IN
dump asked
jq -e '.debug.pending == ($ws + "/main.py\ncd " + $ws) and (.debug.breakpoints | length) == 1' \
  --arg ws "$tmp/ws" "$tmp/out/asked.json" >/dev/null || fail "no approval prompt" asked
shot prompt
at=$(jq -r '.debug.run_button | "\(.[0]) \(.[1])"' "$tmp/out/asked.json")

printf 'down %s\nup %s\nwait 4000\n' "$at" "$at" >> "$tmp/input"
dump stopped
jq -e '.debug.status.state == "stopped" and .debug.status.at.line == 2
  and .debug.stack[0].name == "twice"
  and any(.debug.vars[0].variables[]; .name == "n" and .value == "21")' \
  "$tmp/out/stopped.json" >/dev/null || fail "did not stop at the breakpoint" stopped
jq -e '.editor.cursor[0] == 1' "$tmp/out/stopped.json" >/dev/null || fail "paused line not shown" stopped

shot stopped
# The approval is remembered for this configuration.
jq -e '.approved | length == 1' "$tmp/home/.config/cozzle/debug.json" >/dev/null || fail "approval not saved" stopped

printf 'key f5\nwait 3000\n' >> "$tmp/input"
dump ended
jq -e '.debug.status.state == "ended" and any(.debug.console[]; . == "total 42")' \
  "$tmp/out/ended.json" >/dev/null || fail "program did not finish" ended
echo "check-debugger: ok"
