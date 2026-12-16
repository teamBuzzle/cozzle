#!/bin/sh
# Checks the debugger end to end with a debug app and debugpy (no screen capture).
#
#   scripts/check-debugger.sh [python] [shots-dir]
#     Builds the debug app and starts it with a temp HOME and folder. `python` is an interpreter that
#     has debugpy (default: python3 on PATH); it goes into the temp user's debug.json. Opens a script,
#     sets a breakpoint with F9, starts with F5, checks that the repository's launch.json asks first,
#     presses Run, and checks the stop, stack, variables, console and the program's output, then
#     `cozzle debug status` and `cozzle debug eval` from the app's terminal, allowed on the request card. With a
#     shots folder it also saves the window at the prompt and at the stop (`shot` feature).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-debugger: needs jq" >&2; exit 1; }
python=${1:-$(command -v python3)}
"$python" -I -c "import debugpy" 2>/dev/null || { echo "check-debugger: skipped, $python has no debugpy" >&2; exit 0; }
shots=${2:-}
if [ -n "$shots" ]; then
  mkdir -p "$shots"
  cargo build --manifest-path "$root/Cargo.toml" --bins --features shot
else
  cargo build --manifest-path "$root/Cargo.toml" --bins
fi
tmp=$(cd "$(mktemp -d)" && pwd -P)
. "$root/scripts/check-lib.sh"
check_settings '{"systemNotifications": false, "language": "en", "auditLog": true}'
# The first terminal tab writes its cozzle variables, so this script can call the CLI as that tab.
cat > "$tmp/zdot/.zshrc" <<RC
PROMPT='$ '
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI COZZLE_PID; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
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
  printf 'draw\nwait 300\ndump %s\n' "$tmp/out/$1.json" >> "$tmp/input"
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

# An agent reads the session freely; eval waits for the user's answer on the request card.
[ -s "$tmp/env" ] || { echo "check-debugger: no terminal environment" >&2; exit 1; }
. "$tmp/env"
unset COZZLE_TERM
# The CLI prints TOON (`key: value` lines).
"$app_cli" debug status > "$tmp/out/cli-status.txt"
grep -q '^state: stopped$' "$tmp/out/cli-status.txt" || { cat "$tmp/out/cli-status.txt" >&2; fail "cozzle debug status" stopped; }
"$app_cli" debug eval 'n * 2' > "$tmp/out/cli-eval.txt" 2>&1 &
eval_pid=$!
sleep 2
dump asking
jq -e 'any(.asks.pending[]; .tool | test("debugger"))' "$tmp/out/asking.json" >/dev/null || fail "eval did not ask" asking
press() {
  x=$(jq -r "[.asks.corner[] | select(.name == \"$2\")][0] | .x + .w / 2 | floor" "$tmp/out/$1.json")
  y=$(jq -r "[.asks.corner[] | select(.name == \"$2\")][0] | .y + .h / 2 | floor" "$tmp/out/$1.json")
  printf 'down %s %s\nup %s %s\n' "$x" "$y" "$x" "$y" >> "$tmp/input"
}
finish() {
  n=0
  while kill -0 "$1" 2>/dev/null; do
    n=$((n + 1)); [ $n -le 20 ] || { kill "$1"; fail "eval did not answer" asking; }
    sleep 1
  done
}
# Denied: it does not run.
press asking ask-deny
finish "$eval_pid"
grep -q 'declined' "$tmp/out/cli-eval.txt" || { cat "$tmp/out/cli-eval.txt" >&2; fail "denied eval" asking; }
# Allow for This Tab: this tab's next eval runs without a card.
"$app_cli" debug eval 'n * 2' > "$tmp/out/cli-eval.txt" 2>&1 &
eval_pid=$!
sleep 2
dump again
press again ask-session
finish "$eval_pid"
grep -q '^result: "*42"*$' "$tmp/out/cli-eval.txt" || { cat "$tmp/out/cli-eval.txt" >&2; fail "eval result" asking; }
"$app_cli" debug eval 'n + 1' > "$tmp/out/cli-eval2.txt" 2>&1
grep -q '^result: "*22"*$' "$tmp/out/cli-eval2.txt" || { cat "$tmp/out/cli-eval2.txt" >&2; fail "granted eval" asking; }
# A caller that only names the tab, without its input key, is refused.
! COZZLE_TAB_KEY= "$app_cli" debug eval 'n - 1' > "$tmp/out/cli-eval3.txt" 2>&1 || fail "unproven caller ran" asking
grep -q 'cannot prove' "$tmp/out/cli-eval3.txt" || { cat "$tmp/out/cli-eval3.txt" >&2; fail "unproven caller" asking; }

printf 'key f5\nwait 3000\n' >> "$tmp/input"
dump ended
jq -e '.debug.status.state == "ended" and any(.debug.console[]; . == "total 42")
  and any(.debug.console[]; . == "> n * 2") and all(.debug.console[]; . != "> n - 1")' \
  "$tmp/out/ended.json" >/dev/null || fail "program did not finish" ended
# The audit log has each decision and none of the expressions.
log=$tmp/home/.config/cozzle/audit.jsonl
for decision in denied allowed_tab granted; do
  jq -se --arg d "$decision" 'any(.[]; .event == "debug.eval" and .detail.decision == $d)' "$log" >/dev/null \
    || fail "no audit $decision" ended
done
! grep -q 'n \* 2\|n + 1\|n - 1' "$log" || fail "expression in the audit log" ended
echo "check-debugger: ok"
