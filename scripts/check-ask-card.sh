#!/bin/sh
# Checks the bottom-right permission/question card with a debug app and stub hooks (no screen capture).
#
#   scripts/check-ask-card.sh [image folder]
#     Builds a debug app with the `shot` feature and starts it in the background with a temp HOME and
#     XDG_RUNTIME_DIR. `cozzle agent-hook` is fed made-up PermissionRequest input (no real agent runs), and a
#     fake `claude` script prints OSC 7501 states. The state dump then shows that:
#     (a) a question card lists each option once (buttons) and sits above the update card without overlap
#     (b) × hides the card while the hook keeps waiting; Esc on the focused card hides it too
#     (c) Go to Terminal shows the asking tab, switching workspace
#     (d) the card goes when the hook connection closes, when the tab closes, and when the terminal
#         prompt is answered (status leaves `blocked`); a hook asking again then ends at once
#     (e) a multiple choice toggles with 1–9 and Enter submits; a PostToolUse hook for that tool (answered in
#         the terminal) clears its card; a long question keeps the card within its height
#     (f) an idle notification is no question: no "Question" or "Needs Input" row and no notification;
#         a permission notification shows "Needs Input" until PostToolUse, then nothing is left
#     With an image folder, PNGs of the card are written there.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-ask-card: jq is needed" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins --features shot
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
shots=${1:-}
[ -z "$shots" ] || mkdir -p "$shots"
ws=$tmp/demo-app
other=$tmp/docs-site
mkdir -p "$ws/bin" "$other" "$tmp/run" "$tmp/out" "$tmp/www"
check_settings '{"systemNotifications": false, "language": "en"}'
# A newer release so the update card shows.
printf '{"draft":false,"prerelease":false,"tag_name":"v99.0.0","body":"- Faster startup","assets":[]}' > "$tmp/www/latest.json"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$tmp/www" > "$tmp/http.log" 2>&1 &
server=$!
# Fake Claude Code: the host trusts OSC 7501 only from a foreground program named claude. Blocked until
# the go file appears, then working.
cat > "$ws/bin/claude" <<SH
sleep 1
printf '\033]7501;state=blocked:app=claude-code:kind=permission\007'
until [ -e "$tmp/go" ]; do sleep 0.2; done
printf '\033]7501;state=working:app=claude-code\007'
sleep 30
SH
# A quiet fake Claude Code (no OSC 7501), so tab state comes from hooks.
mkdir -p "$ws/bin/quiet"
printf 'echo $$ > "%s/quiet.pid"\nsleep 120\n' "$tmp" > "$ws/bin/quiet/claude"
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
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  COZZLE_UPDATE_URL="http://127.0.0.1:$port/latest.json" "$bin/cozzle" "$ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-ask-card: no $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
dump() { send 'wait 300' 'draw' 'wait 300' 'draw' "dump $tmp/out/$1.json"; wait_file "$tmp/out/$1.json"; }
# shot <name> <dump> [all]: the request card (with `all`, the whole bottom-right stack), cropped by the
# bounds in that dump (the rest of the window shows temp paths).
shot() {
  [ -n "$shots" ] || return 0
  cards=ask-card
  [ "${3:-}" != all ] || cards=-card
  send 'draw' "shot $tmp/out/$1.png"
  wait_file "$tmp/out/$1.png"
  sleep 1
  scale=$(sips -g pixelWidth "$tmp/out/$1.png" | awk '/pixelWidth/ { print $2 }')
  set -- "$1" $(jq -r --argjson px "$scale" --arg c "$cards" '(.window.width) as $ww | ($px / $ww) as $s
    | [.asks.corner[] | select(.name | endswith($c))]
    | [(map(.x) | min) - 12, (map(.y) | min) - 12, (map(.x + .w) | max) + 12, (map(.y + .h) | max) + 6]
    | map(. * $s | floor) | "\(.[1]) \(.[0]) \(.[3] - .[1]) \(.[2] - .[0])"' "$tmp/out/$2.json")
  sips -c "$4" "$5" --cropOffset "$2" "$3" "$tmp/out/$1.png" --out "$shots/$1.png" > /dev/null
}
cli() { "$app_cli" "$@"; }
fail=0
check() { # name jq file
  if jq -e "$2" "$tmp/out/$3.json" >/dev/null; then echo "ok   $1"; else echo "FAIL $1 ($2)" >&2; fail=1; fi
}
# hook <name> <tab id> <json>: runs the stub hook in the background as if Claude Code in that tab asked.
hook() {
  printf '%s' "$3" > "$tmp/$1.json"
  ( COZZLE_TAB=$2 COZZLE_TAB_KEY=$(cat "$tmp/key-$2" 2>/dev/null) CLAUDE_CODE_ENTRYPOINT=cli "$app_cli" agent-hook < "$tmp/$1.json" > "$tmp/$1.out" 2>&1
    touch "$tmp/$1.done" ) &
  echo $! > "$tmp/$1.pid"
  sleep 1
}
# A hook ends on its own only after an answer; `done` files mark that.
ended() { [ -e "$tmp/$1.done" ]; }
# Kills a stub hook (as Claude Code does when it stops waiting), which closes its connection.
unhook() { pkill -P "$(cat "$tmp/$1.pid")" 2>/dev/null || true; }
click() { # probe name in a dump: clicks its center
  x=$(jq -r --arg n "$2" '[.asks.corner[] | select(.name == $n)][0] | .x + .w / 2 | floor' "$tmp/out/$1.json")
  y=$(jq -r --arg n "$2" '[.asks.corner[] | select(.name == $n)][0] | .y + .h / 2 | floor' "$tmp/out/$1.json")
  send 'wait 800' "down $x $y" "up $x $y"
}
# event <tab id> <pid> <json>: a hook event from the Claude Code with that pid, waited for.
event() {
  printf '%s' "$3" | COZZLE_TAB=$1 COZZLE_TAB_KEY=$(cat "$tmp/key-$1" 2>/dev/null) CLAUDE_CODE_ENTRYPOINT=cli "$app_cli" agent-hook "$2" > /dev/null 2>&1 || true
}
question='{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Which layout should the settings page use?","multiSelect":false,"options":[{"label":"Sidebar","description":"Sections listed on the left"},{"label":"Tabs","description":"One tab per section"},{"label":"Single page","description":""}]}]}}'
multi='{"hook_event_name":"PermissionRequest","session_id":"s2","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Which checks should run before each release?","multiSelect":true,"options":[{"label":"Unit tests","description":"cargo test"},{"label":"Lint","description":"cargo clippy"},{"label":"Format","description":"cargo fmt --check"},{"label":"Smoke test","description":"Start the app once"}]}]}}'
long='{"hook_event_name":"PermissionRequest","session_id":"s3","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"The settings page has grown to forty rows across six groups, and people say they cannot find the update and notification options. Some rows only matter to a few people, and two groups overlap.\n\nHow should we reorganize it before the next release? Pick the direction and I will move the rows, update the search keywords and rewrite the wiki page to match.","multiSelect":false,"options":[{"label":"Category sidebar","description":"A list of categories on the left with search on top; rarely used rows go under Advanced in each category"},{"label":"One long page","description":"Keep a single page and add a table of contents that follows the scroll"},{"label":"Tabs","description":"Split into General, Agents, Terminal and Updates tabs"},{"label":"Leave it","description":"Only fix the two overlapping groups"}]}]}}'
bash_ask() { printf '{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"Bash","tool_input":{"command":"%s"},"permission_suggestions":[{"type":"addRules"}]}' "$1"; }

send 'wait 2500'
wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
a=$COZZLE_TAB
cli tab new terminal --name second > /dev/null
dump tabs1
b=$(jq -r --argjson a "$a" '[.tabs[] | select(.id != $a)][0].id' "$tmp/out/tabs1.json")
cli tab select "$b" > /dev/null

# (a) Question: options once, as buttons, stacked above the update card (checked 10 s after start).
tries=0
until dump "u$tries" && jq -e '.update | test("Available")' "$tmp/out/u$tries.json" >/dev/null; do
  tries=$((tries + 1))
  [ $tries -le 20 ] || break
  sleep 1
done
hook q "$a" "$question"
dump a0
check "a: update card is up" '.update | test("Available")' a0
check "a: question card is up" '.asks.pending | length == 1 and .[0].card' a0
check "a: both cards drawn" '[.asks.corner[].name] | index("ask-card") != null and index("update-card") != null' a0
check "a: cards do not overlap (ask card above update card)" \
  '[.asks.corner[] | select(.name == "ask-card" or .name == "update-card")] | (map(select(.name == "ask-card"))[0]) as $q | (map(select(.name == "update-card"))[0]) as $u | $q.y + $q.h <= $u.y' a0
# The ask-card probe sits inside its 1-point border, the update-card probe around it: allow that.
check "a: cards share the right edge" \
  '[.asks.corner[] | select(.name == "ask-card" or .name == "update-card") | .x + .w] | max - min <= 1.5' a0
shot single-select a0
shot stacked-with-update a0 all

# (b) × hides the card; the hook keeps waiting.
click a0 ask-close
dump b0
check "b: × hides the card" '.asks.pending | length == 1 and .[0].hidden and (.[0].card | not)' b0
ended q && { echo "FAIL b: hook ended after ×" >&2; fail=1; } || echo "ok   b: hook still waits after ×"
unhook q
# A long command: the card shows all of it.
hook p1 "$a" "$(bash_ask 'rm -rf target/release &&\n  cargo build --release --features shot &&\n  scripts/bundle-dev.sh release &&\n  cp -R target/release/bundle/cozzle.app dist/ &&\n  codesign --force --deep -s - dist/cozzle.app &&\n  ditto -c -k --keepParent dist/cozzle.app dist/cozzle.zip &&\n  shasum -a 256 dist/cozzle.zip &&\n  ls -la dist')"
dump b1
shot permission b1
# Click the card body (focus), then Esc.
x=$(jq -r '[.asks.corner[] | select(.name == "ask-card")][0] | .x + 40 | floor' "$tmp/out/b1.json")
y=$(jq -r '[.asks.corner[] | select(.name == "ask-card")][0] | .y + 40 | floor' "$tmp/out/b1.json")
send 'wait 800' "down $x $y" "up $x $y"
dump b2
check "b: clicking the card focuses it" '.asks.focused' b2
send 'key escape'
dump b3
check "b: Esc hides the card" '[.asks.pending[] | select(.tool == "Bash")][0] | .hidden and (.card | not)' b3
check "b: focus left the hidden card" '.asks.focused | not' b3

# (c) Go to Terminal from another workspace.
cli workspace open "$other" > /dev/null
hook p2 "$a" "$(bash_ask 'cargo test')"
dump c0
check "c: viewing the other workspace" ".active_workspace == 1" c0
check "c: card for the new request" '[.asks.pending[] | select(.card)] | length == 1' c0
click c0 ask-go
dump c1
check "c: Go to Terminal shows the asking tab" ".active_workspace == 0 and .active_tab_id == $a" c1
cli tab select "$b" > /dev/null

# (d1) Hook connection closed: card goes.
dump d0
check "d1: request still pending" '[.asks.pending[] | select(.card)] | length == 1' d0
unhook p1
unhook p2
sleep 1
dump d1
check "d1: closed hooks drop their requests" '.asks.pending | length == 0' d1

# (d2) Tab closed: card goes and the hook ends.
cli tab new terminal --name third > /dev/null
dump tabs2
c=$(jq -r --argjson a "$a" --argjson b "$b" '[.tabs[] | select(.id != $a and .id != $b)][0].id' "$tmp/out/tabs2.json")
cli tab select "$b" > /dev/null
hook t "$c" "$(bash_ask 'rm -rf build')"
dump d2
check "d2: card for the third tab" '.asks.pending | length == 1' d2
cli tab close "$c" > /dev/null
sleep 1
dump d3
check "d2: closing the tab drops the request" '.asks.pending | length == 0' d3
ended t && echo "ok   d2: hook ended" || { echo "FAIL d2: hook still running" >&2; fail=1; }

# (d3) Answered in the terminal: the fake claude goes blocked, then working.
# q, p1 and p2 ended without an answer, so their prompts could still be up in the first tab. Each takes an answer
# typed there, and keys within 3 s are one answer.
cli tab select "$a" > /dev/null
sleep 1
for _ in q p1 p2; do send 'key enter'; sleep 5; done
cli tab select "$b" > /dev/null
sleep 1
cli tab run "$a" sh bin/claude > /dev/null
sleep 2
hook s "$a" "$(bash_ask 'git push')"
dump d4
check "d3: card while the prompt is blocked" '.asks.pending | length == 1' d4
# A tick must see `blocked` before it ends; a busy machine needs more than a second.
sleep 2
touch "$tmp/go"
sleep 3
dump d5
check "d3: prompt answered in the terminal drops the request" '.asks.pending | length == 0' d5
sleep 1
ended s && echo "ok   d3: hook ended with no output" || { echo "FAIL d3: hook still running" >&2; fail=1; }
[ ! -s "$tmp/s.out" ] || { echo "FAIL d3: hook printed $(cat "$tmp/s.out")" >&2; fail=1; }
# The same request asked again right after is already resolved.
hook s2 "$a" "$(bash_ask 'git push')"
dump d6
check "d3: asking again after resolution shows no card" '.asks.pending | length == 0' d6
ended s2 && echo "ok   d3: repeated hook ended at once" || { echo "FAIL d3: repeated hook waits" >&2; fail=1; }

# (e) Multiple choice: keys toggle rows; PostToolUse for that tool (answered in the terminal) clears it.
hook m "$a" "$multi"
dump e0
check "e: multiple-choice card with option rows" '([.asks.pending[] | select(.card)] | length == 1) and ([.asks.corner[].name] | index("ask-option-1") != null)' e0
x=$(jq -r '[.asks.corner[] | select(.name == "ask-card")][0] | .x + 40 | floor' "$tmp/out/e0.json")
y=$(jq -r '[.asks.corner[] | select(.name == "ask-card")][0] | .y + 20 | floor' "$tmp/out/e0.json")
send 'wait 800' "down $x $y" "up $x $y" 'key 1' 'key 3'
dump e1
check "e: 1 and 3 check the first and third options" '.asks.pending[0].picked == [0, 2]' e1
send 'key 3'
dump e2
check "e: 3 again unchecks it" '.asks.pending[0].picked == [0]' e2
send 'key 3' 'key 4'
dump e3
shot multiselect e3
check "e: multiple choice has a notification while pending" '[.alerts[] | select(.ask != null)] | length >= 1' e3
event "$a" "$$" "$(printf '%s' "$multi" | sed 's/"PermissionRequest"/"PostToolUse"/')"
sleep 1
dump e4
check "e: PostToolUse for the question clears the card" '.asks.pending | length == 0' e4
check "e: and its notification" '[.alerts[] | select(.ask != null)] | length == 0' e4
check "e: and its inbox row" "[.inbox[] | select(.tab == $a)] | length == 0" e4
sleep 1
ended m && echo "ok   e: question hook ended" || { echo "FAIL e: question hook still running" >&2; fail=1; }
# A long question stays within the card height (the body scrolls).
hook l "$a" "$long"
dump e5
check "e: long question card within its height" '[.asks.corner[] | select(.name == "ask-card")][0].h <= 462' e5
shot long-question e5
unhook l

# (f) "Needs Input" only while something is asked. Hook events here come from a quiet fake Claude Code.
cli tab new terminal --name fourth > /dev/null
dump tabs3
q=$(jq -r --argjson a "$a" --argjson b "$b" '[.tabs[] | select(.id != $a and .id != $b)][0].id' "$tmp/out/tabs3.json")
cli tab run "$q" sh bin/quiet/claude > /dev/null
wait_file "$tmp/quiet.pid"
qpid=$(cat "$tmp/quiet.pid")
cli tab select "$b" > /dev/null
note() { printf '{"hook_event_name":"Notification","session_id":"s9","notification_type":"%s","message":"%s"}' "$1" "$2"; }
event "$q" "$qpid" '{"hook_event_name":"UserPromptSubmit","session_id":"s9","prompt":"x"}'
event "$q" "$qpid" "$(note idle_prompt 'Claude is waiting for your input')"
sleep 3
dump f0
check "f: idle notification shows no question or Needs Input" "[.inbox[] | select(.tab == $q and .label != \"Done\")] | length == 0" f0
check "f: idle notification adds no needs-input notification" '[.alerts[] | select(.wait)] | length == 0' f0
event "$q" "$qpid" "$(note permission_prompt 'Claude needs your permission to use Bash')"
# Two polls: a wait is announced once it has lasted 1.5 s.
sleep 6
dump f1
check "f: permission notification shows Needs Input" "[.inbox[] | select(.tab == $q and .label == \"Needs Input\")] | length == 1" f1
check "f: and a needs-input notification" "[.alerts[] | select(.wait and .tab == $q)] | length == 1" f1
event "$q" "$qpid" '{"hook_event_name":"PostToolUse","session_id":"s9","tool_name":"Bash","tool_input":{"command":"ls"}}'
sleep 3
dump f2
check "f: answered: Needs Input is gone" "[.inbox[] | select(.tab == $q)] | length == 0" f2
check "f: answered: its notification is gone" '[.alerts[] | select(.wait)] | length == 0' f2
kill "$qpid" 2>/dev/null || true

[ $fail = 0 ] && echo "check-ask-card: ok" || exit 1
