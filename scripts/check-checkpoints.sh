#!/bin/sh
# Checks agent turn checkpoints with a debug app, a temp repository and the stub hook (no real agent runs).
#
#   scripts/check-checkpoints.sh
#     Starts a debug app in the background with a temp HOME and XDG_RUNTIME_DIR on a temp Git repository.
#     A made-up `UserPromptSubmit` hook input takes a checkpoint; then:
#     (a) `cozzle checkpoint list` shows it with the prompt, and the user's status, stash, reflog and index
#         are unchanged
#     (b) after edits, `checkpoint diff` lists the modified, deleted and new files
#     (c) `checkpoint restore` shows the request card and waits; Allow restores the files, the new file
#         leaves (Trash), and a "before restore" checkpoint is listed
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-checkpoints: jq is needed" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
ws=$tmp/demo-app
mkdir -p "$ws" "$tmp/run" "$tmp/out"
check_settings '{"systemNotifications": false, "language": "en", "updateCheck": false}'
git -C "$ws" init -q -b main
git -C "$ws" config user.email dev@example.com
git -C "$ws" config user.name Dev
printf 'target\n' > "$ws/.gitignore"
printf 'fn main() {}\n' > "$ws/main.rs"
printf '# Demo\n' > "$ws/README.md"
git -C "$ws" add .
git -C "$ws" commit -qm init
printf 'draft\n' > "$ws/notes.txt"
cat > "$tmp/zdot/.zshrc" <<RC
PROMPT='$ '
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_CLI COZZLE_PID; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" "$ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-checkpoints: no $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
dump() { send 'wait 300' 'draw' 'wait 300' 'draw' "dump $tmp/out/$1.json"; wait_file "$tmp/out/$1.json"; }
fail=0
ok() { echo "ok   $1"; }
no() { echo "FAIL $1" >&2; fail=1; }
user_state() {
  git -C "$ws" --no-optional-locks status --porcelain=v1 --untracked-files=all
  git -C "$ws" stash list
  git -C "$ws" reflog show HEAD
  git -C "$ws" for-each-ref refs/heads refs/stash
  shasum "$ws/.git/index"
}

send 'wait 2500'
wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
# A CLI that falls back to finding the app must find only this test app, never the one running this script.
export XDG_RUNTIME_DIR=$tmp/run
cli() { "$COZZLE_CLI" "$@"; }

# (a) The hook takes a checkpoint before the turn.
user_state > "$tmp/before"
printf '%s' '{"hook_event_name":"UserPromptSubmit","session_id":"s1","prompt":"Rename the entry point\nand update the docs"}' \
  | COZZLE_TAB=$COZZLE_TAB "$COZZLE_CLI" agent-hook > /dev/null 2>&1
cli checkpoint list > "$tmp/out/list.txt"
grep -q "Rename the entry point" "$tmp/out/list.txt" && ok "a: listed with the prompt's first line" || no "a: not listed ($(cat "$tmp/out/list.txt"))"
user_state > "$tmp/after"
cmp -s "$tmp/before" "$tmp/after" && ok "a: status, stash, reflog and index unchanged" || no "a: user state changed"
[ ! -e "$ws/.git/logs/refs/cozzle" ] && ok "a: no reflog for checkpoint refs" || no "a: checkpoint reflog written"
id=$(git -C "$ws" for-each-ref --format='%(refname)' refs/cozzle/checkpoints | head -1 | sed 's|refs/cozzle/checkpoints/||')
[ -n "$id" ] && ok "a: ref refs/cozzle/checkpoints/$id" || no "a: no checkpoint ref"

# (b) Changes since.
printf 'fn start() {}\n' > "$ws/main.rs"
rm "$ws/README.md"
printf 'new\n' > "$ws/added.txt"
cli checkpoint diff "$id" > "$tmp/out/diff.txt"
for f in main.rs README.md added.txt; do
  grep -q "$f" "$tmp/out/diff.txt" && ok "b: diff lists $f" || no "b: diff misses $f"
done

# (c) Restore asks first, then restores on Allow.
cli checkpoint restore "$id" > "$tmp/out/restore.txt" 2>&1 &
restore=$!
sleep 2
dump c0
jq -e '[.asks.pending[] | select(.tool == "Restore Files to Here")] | length == 1' "$tmp/out/c0.json" > /dev/null \
  && ok "c: request card asks first" || no "c: no request card"
grep -q 'fn start' "$ws/main.rs" && ok "c: nothing restored before the answer" || no "c: restored before the answer"
x=$(jq -r '[.asks.corner[] | select(.name == "ask-allow")][0] | .x + .w / 2 | floor' "$tmp/out/c0.json")
y=$(jq -r '[.asks.corner[] | select(.name == "ask-allow")][0] | .y + .h / 2 | floor' "$tmp/out/c0.json")
send 'wait 800' "down $x $y" "up $x $y"
n=0
while kill -0 "$restore" 2>/dev/null; do
  n=$((n + 1)); [ $n -le 30 ] || { no "c: restore did not finish"; kill "$restore"; break; }
  sleep 1
done
grep -q 'fn main' "$ws/main.rs" && ok "c: modified file restored" || no "c: main.rs not restored"
[ -e "$ws/README.md" ] && ok "c: deleted file back" || no "c: README.md not back"
[ ! -e "$ws/added.txt" ] && ok "c: new file moved out" || no "c: added.txt still there"
grep -q undo "$tmp/out/restore.txt" && ok "c: returns the undo checkpoint" || no "c: no undo ($(cat "$tmp/out/restore.txt"))"
[ "$(git -C "$ws" for-each-ref refs/cozzle/checkpoints | wc -l | tr -d ' ')" = 2 ] \
  && ok "c: before-restore checkpoint kept" || no "c: expected two checkpoints"

exit $fail
