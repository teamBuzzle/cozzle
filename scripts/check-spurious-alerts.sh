#!/bin/sh
# Checks that an idle agent tab raises no alert, with a debug app, stub hooks and fake agents (no screen capture).
#
#   scripts/check-spurious-alerts.sh
#     Starts a debug app in the background with a temp HOME and XDG_RUNTIME_DIR and replays event sequences
#     that used to light up a tab that did nothing. `cozzle agent-hook` is fed made-up input from a quiet
#     fake Claude Code, and fake agents print terminal sequences. The state dump then shows that:
#     (a) a session resumed or woken with no prompt of this app run: SessionStart, Stop, Stop raise no alert
#     (b) the idle reminder (`idle_prompt`, "Claude is waiting for your input") raises no alert, as a hook
#         event or as a terminal notification of an agent without hooks
#     (c) a dialog (OSC 7501 `blocked` with no kind) is no request: no "Needs Input" row or notification
#     (d) control: after a prompt, the turn that ends does raise its one "done" alert
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-spurious-alerts: jq is needed" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins --features shot
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
ws=$tmp/demo-app
mkdir -p "$ws/bin/quiet" "$ws/bin/osc9" "$ws/bin/dialog" "$tmp/run" "$tmp/out"
check_settings '{"systemNotifications": false, "language": "en"}'
# A quiet fake Claude Code (no OSC 7501), so tab state comes from hook events.
printf 'echo $$ > "%s/quiet.pid"\nsleep 120\n' "$tmp" > "$ws/bin/quiet/claude"
# Fake Claude Code without hooks: its terminal idle reminder (OSC 9), then still.
printf 'sleep 1\nprintf "\\033]9;Claude is waiting for your input\\007"\nsleep 120\n' > "$ws/bin/osc9/claude"
# Fake Claude Code showing a dialog: OSC 7501 blocked with no kind.
printf 'sleep 1\nprintf "\\033]7501;state=blocked:app=claude-code\\007"\nsleep 120\n' > "$ws/bin/dialog/claude"
cat > "$tmp/zdot/.zshrc" <<RC
PROMPT='$ '
# Each tab's key, to speak as that tab.
[ -z "\${COZZLE_TAB_KEY:-}" ] || print -r -- "\$COZZLE_TAB_KEY" > "$tmp/key-\$COZZLE_TAB"
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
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
    [ $n -le 90 ] || { echo "check-spurious-alerts: no $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
dump() { rm -f "$tmp/out/$1.json"; send 'wait 300' 'draw' 'wait 300' 'draw' "dump $tmp/out/$1.json"; wait_file "$tmp/out/$1.json"; }
cli() { "$app_cli" "$@"; }
fail=0
check() { # name jq file
  if jq -e "$2" "$tmp/out/$3.json" >/dev/null; then echo "ok   $1"; else echo "FAIL $1 ($2)" >&2; fail=1; fi
}
# event <tab id> <pid> <json>: a hook event from the Claude Code with that pid, waited for.
event() {
  printf '%s' "$3" | COZZLE_TAB=$1 COZZLE_TAB_KEY=$(cat "$tmp/key-$1" 2>/dev/null) CLAUDE_CODE_ENTRYPOINT=cli "$app_cli" agent-hook "$2" > /dev/null 2>&1 || true
}
ev() { printf '{"hook_event_name":"%s","session_id":"s9"%s}' "$1" "${2:-}"; }

send 'wait 2500'
wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
a=$COZZLE_TAB

# Hidden tabs with a fake agent each; tab $a stays in front.
cli tab new terminal --name hooked
cli tab new terminal --name osc9
cli tab new terminal --name dialog
tries=0
until dump "tabs$tries" && [ "$(jq '.tabs | length' "$tmp/out/tabs$tries.json")" -ge 4 ]; do
  tries=$((tries + 1))
  [ $tries -le 10 ] || { echo "check-spurious-alerts: tabs were not created" >&2; jq -c '.tabs[] | {id, kind, label}' "$tmp/out/tabs$((tries - 1)).json" >&2; exit 1; }
  sleep 1
done
cp "$tmp/out/tabs$tries.json" "$tmp/out/tabs.json"
q=$(jq -r --argjson a "$a" '[.tabs[] | select(.id != $a)][0].id' "$tmp/out/tabs.json")
o=$(jq -r --argjson a "$a" '[.tabs[] | select(.id != $a)][1].id' "$tmp/out/tabs.json")
d=$(jq -r --argjson a "$a" '[.tabs[] | select(.id != $a)][2].id' "$tmp/out/tabs.json")
cli tab run "$q" sh bin/quiet/claude > /dev/null
cli tab run "$o" sh bin/osc9/claude > /dev/null
cli tab run "$d" sh bin/dialog/claude > /dev/null
wait_file "$tmp/quiet.pid"
qpid=$(cat "$tmp/quiet.pid")
cli tab select "$a" > /dev/null

# (a) A resumed session: SessionStart, then a Stop with no prompt sent in this app run (a woken turn).
# The app reads hook records every 2 seconds, so each event gets time to be seen.
event "$q" "$qpid" "$(ev SessionStart ',"source":"resume"')"
event "$q" "$qpid" "$(ev Stop ',"last_assistant_message":"Woken turn"')"
sleep 5
dump a0
check "a: a woken turn raises no alert" "[.alerts[] | select(.tab == $q)] | length == 0" a0
check "a: and no unread badge or inbox row" "([.tabs[] | select(.id == $q)][0].unread == 0) and ([.inbox[] | select(.tab == $q)] | length == 0)" a0
# (b) The idle reminder as a hook event, then as a terminal notification of an agent without hooks.
event "$q" "$qpid" "$(ev Notification ',"notification_type":"idle_prompt","message":"Claude is waiting for your input"')"
sleep 5
dump b0
check "b: idle_prompt hook raises no alert" "[.alerts[] | select(.tab == $q)] | length == 0" b0
check "b: idle reminder notification raises no alert" "[.alerts[] | select(.tab == $o)] | length == 0" b0
# (c) A dialog.
check "c: a dialog is no request" "([.alerts[] | select(.tab == $d)] | length == 0) and ([.inbox[] | select(.tab == $d)] | length == 0)" b0

# (d) Control: a prompt, then the turn ends: exactly one "done" alert.
event "$q" "$qpid" "$(ev UserPromptSubmit ',"prompt":"go"')"
event "$q" "$qpid" "$(ev Stop ',"last_assistant_message":"All done"')"
sleep 5
dump d0
check "d: a turn that a prompt led to raises its done alert" "[.alerts[] | select(.tab == $q and (.wait | not))] | length == 1" d0

[ $fail = 0 ] && echo "check-spurious-alerts: ok" || exit 1
