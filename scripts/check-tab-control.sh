#!/bin/sh
# Checks agent control of other terminal tabs with a debug app (no real agent runs).
#
#   scripts/check-tab-control.sh
#     Starts a debug app in the background with a temp HOME and XDG_RUNTIME_DIR. Tab A is the first
#     terminal; `cozzle` calls made "from" a tab set COZZLE_TAB to it. Then:
#     (a) A creates tab B, types into it without a card, and `tab read --until` sees the output
#     (b) `tab send --keys` sends control keys; an unknown key name fails
#     (c) B types into A (a tab B did not create): a request card waits, nothing is typed before the
#         answer, "Allow for This Tab" types it, and the next input from B goes in without a card
#     (d) B types into tab C (created by A): Deny refuses it and nothing is typed
#     (e) the audit log has tab.input events with their decisions and none of the typed text
#     (f) a call that names tab A without A's COZZLE_TAB_KEY is not A: typing into A's tab B asks
#     (g) `tab new --run` with the same command does not rerun it in an idle tab B may not type into
#     (h) B may not close A's tab while a script runs in its shell, but may at the prompt; a missing id
#         closes nothing; closing a tab ends the program in it
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-tab-control: jq is needed" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
ws=$tmp/demo-app
mkdir -p "$ws" "$tmp/run" "$tmp/out"
check_settings '{"systemNotifications": false, "language": "en", "updateCheck": false, "auditLog": true}'
cat > "$tmp/zdot/.zshrc" <<RC
PROMPT='$ '
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI COZZLE_PID; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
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
    [ $n -le 90 ] || { echo "check-tab-control: no $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
dump() { send 'wait 300' 'draw' 'wait 300' 'draw' "dump $tmp/out/$1.json"; wait_file "$tmp/out/$1.json"; }
# Clicks a bottom-right element by its debug probe name.
press() {
  x=$(jq -r "[.asks.corner[] | select(.name == \"$2\")][0] | .x + .w / 2 | floor" "$tmp/out/$1.json")
  y=$(jq -r "[.asks.corner[] | select(.name == \"$2\")][0] | .y + .h / 2 | floor" "$tmp/out/$1.json")
  send 'wait 800' "down $x $y" "up $x $y"
}
# Waits for a background CLI call to end and returns its exit status (in this shell, so `wait` works).
finish() {
  n=0
  while kill -0 "$1" 2>/dev/null; do
    n=$((n + 1)); [ $n -le 30 ] || { kill "$1"; return 124; }
    sleep 1
  done
  wait "$1"
}
fail=0
ok() { echo "ok   $1"; }
no() { echo "FAIL $1" >&2; fail=1; }

send 'wait 2500'
wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
a=$COZZLE_TAB
akey=$COZZLE_TAB_KEY
bkey=
# Calls `cozzle` as that tab, with its input key when the script knows it.
as() {
  t=$1; shift
  key=
  [ "$t" = "$a" ] && key=$akey
  [ "$t" = "${b-}" ] && key=$bkey
  COZZLE_TAB=$t COZZLE_TAB_KEY=$key "$app_cli" "$@" 2>&1
}
id_of() { sed -n 's/^id: //p' | head -1; }

# (a) A's own new tab needs no card.
b=$(as "$a" tab new terminal --name b | id_of)
c=$(as "$a" tab new terminal --name c | id_of)
[ -n "$b" ] && [ -n "$c" ] && ok "a: created tabs $b and $c" || no "a: tab new gave no id"
as "$a" tab run "$b" 'echo $((40+2))' > /dev/null
as "$a" tab read "$b" --until '(?m)^42\s*$' --timeout 30000 > "$tmp/out/a.txt" \
  && ok "a: read --until saw the output" || no "a: read --until failed ($(cat "$tmp/out/a.txt"))"
as "$a" tab status "$b" | grep -q 'input: allowed' && ok "a: status says input allowed" || no "a: status input"
as "$a" tab run "$b" "printf %s \"\$COZZLE_TAB_KEY\" > $tmp/bkey" > /dev/null
wait_file "$tmp/bkey"
bkey=$(cat "$tmp/bkey")

# (b) Control keys.
as "$a" tab send "$b" --keys ctrl-c enter > /dev/null && ok "b: --keys ctrl-c enter" || no "b: --keys failed"
as "$a" tab send "$b" --keys f99 | grep -q 'unknown key' && ok "b: unknown key refused" || no "b: unknown key accepted"

# (c) B into A asks first; Allow for This Tab lasts.
as "$b" tab status "$a" | grep -q 'input: ask' && ok "c: status says ask" || no "c: status input"
as "$b" tab run "$a" 'echo $((6*7))xa' > "$tmp/out/c.txt" &
typing=$!
sleep 2
dump c0
jq -e "[.asks.pending[] | select(.tool | test(\"type into tab $a\"))] | length == 1" "$tmp/out/c0.json" > /dev/null \
  && ok "c: request card asks first" || no "c: no request card"
as "$a" tab read "$a" | grep -q '42xa' && no "c: typed before the answer" || ok "c: nothing typed before the answer"
press c0 ask-session
finish $typing && ok "c: allowed for this tab" || no "c: run failed ($(cat "$tmp/out/c.txt"))"
as "$a" tab read "$a" --until '(?m)^42xa\s*$' --timeout 30000 > /dev/null && ok "c: typed after Allow" || no "c: not typed"
as "$b" tab run "$a" 'echo $((6*7))xb' > "$tmp/out/c2.txt" &
typing=$!
finish $typing && ok "c: second input needs no card" || no "c: second input ($(cat "$tmp/out/c2.txt"))"

# (d) Deny.
as "$b" tab run "$c" 'echo $((6*7))xc' > "$tmp/out/d.txt" &
typing=$!
sleep 2
dump d0
press d0 ask-deny
! finish $typing && grep -q declined "$tmp/out/d.txt" && ok "d: denied" || no "d: not denied ($(cat "$tmp/out/d.txt"))"
sleep 1
as "$a" tab read "$c" | grep -q '42xc' && no "d: typed after Deny" || ok "d: nothing typed"

# (f) Naming A without A's key is an unknown caller.
COZZLE_TAB=$a COZZLE_TAB_KEY= "$app_cli" tab run "$b" 'echo $((6*7))xf' > "$tmp/out/f.txt" 2>&1 &
typing=$!
sleep 2
dump f0
jq -e "[.asks.pending[] | select(.tool | test(\"type into tab $b\"))] | length == 1" "$tmp/out/f0.json" > /dev/null \
  && ok "f: forged caller asks" || no "f: forged caller typed without a card"
press f0 ask-deny
! finish $typing && ok "f: denied" || no "f: not denied ($(cat "$tmp/out/f.txt"))"

# (g) A rerun only where the caller may type.
r1=$(as "$a" tab new terminal --name r --run 'echo r-ran' | id_of)
as "$a" tab read "$r1" --until '(?m)^r-ran\s*$' --timeout 30000 > /dev/null
r2=$(as "$b" tab new terminal --name r --run 'echo r-ran' | id_of)
[ -n "$r1" ] && [ -n "$r2" ] && [ "$r1" != "$r2" ] && ok "g: B got a new tab ($r1, $r2)" || no "g: B reused $r1 ($r2)"
r3=$(as "$a" tab new terminal --name r --run 'echo r-ran' | id_of)
[ "$r3" = "$r1" ] && ok "g: A reruns its own tab" || no "g: A did not reuse $r1 ($r3)"

# (h) Closing tabs.
printf 'echo $$ > %s\nsleep 600\n' "$tmp/script-pid" > "$tmp/script.sh"
as "$a" tab run "$r1" "sh $tmp/script.sh" > /dev/null
wait_file "$tmp/script-pid"
sleep 1
as "$b" tab close "$r1" > "$tmp/out/h.txt" && no "h: B closed a tab with a running script" || ok "h: refused ($(cat "$tmp/out/h.txt"))"
as "$a" tab send "$r1" --keys ctrl-c > /dev/null
sleep 2
as "$b" tab close "$r1" > "$tmp/out/h.txt" && ok "h: closed at the prompt" || no "h: $(cat "$tmp/out/h.txt")"
as "$b" tab close > "$tmp/out/h.txt" && no "h: closed without an id" || ok "h: a missing id is an error"
rm "$tmp/script-pid"
as "$a" tab run "$c" "sh $tmp/script.sh" > /dev/null
wait_file "$tmp/script-pid"
as "$a" tab close "$c" > /dev/null && ok "h: A closed its own tab" || no "h: A could not close its own tab"
n=0
while kill -0 "$(cat "$tmp/script-pid")" 2>/dev/null && [ $n -lt 10 ]; do n=$((n + 1)); sleep 1; done
kill -0 "$(cat "$tmp/script-pid")" 2>/dev/null && no "h: the program still runs" || ok "h: its program ended"

# (e) Audit log.
log=$tmp/home/.config/cozzle/audit.jsonl
for decision in spawned allowed_tab granted denied; do
  jq -e "select(.event == \"tab.input\" and .detail.decision == \"$decision\")" "$log" > /dev/null 2>&1 \
    && ok "e: audit $decision" || no "e: no audit $decision"
done
grep -q 'echo' "$log" && no "e: typed text in the audit log" || ok "e: typed text left out"

exit $fail
