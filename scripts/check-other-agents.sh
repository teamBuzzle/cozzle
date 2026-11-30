#!/bin/sh
# Checks the common support for agents other than Claude Code and Codex in a debug app (no screen capture).
#
#   scripts/check-other-agents.sh
#     Starts a debug app with the check-lib.sh sandbox and replaces three stubs with fake agents that print
#     output, then ask for the user: `gemini` sends an OSC 9 notification, `amp` rings the bell and `qwen`
#     prints the arguments and environment cozzle launched it with. The state dump must show the agent on the
#     tab, Working while output runs, Needs Input after the notification or bell, a notification in the list,
#     and the wait gone after a key. No real agent runs.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-other-agents: needs jq" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false}'

# fake <name> <attention>: prints for 8 seconds (Working), then asks with the given escape and waits.
fake() {
  cat > "$tmp/stub/$1" <<SH
#!/bin/sh
printf '%s\n' "\$@" > "$tmp/out/$1.args"
env > "$tmp/out/$1.env"
i=0
while [ \$i -lt 40 ]; do i=\$((i + 1)); printf 'working %s\\n' \$i; sleep 0.2; done
printf '$2'
echo "fake $1 waits"
sleep 60
SH
  chmod +x "$tmp/stub/$1"
}
fake gemini '\033]9;Gemini needs your approval\007'
fake amp '\007'
fake qwen ''

: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
dump() {
  rm -f "$tmp/out/$1.json"
  send 'draw' "dump $tmp/out/$1.json"
  n=0
  until [ -s "$tmp/out/$1.json" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-other-agents: no state dump" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
fail=0
check() { # name jq-expression dump
  if jq -e "$2" "$tmp/out/$3.json" >/dev/null; then echo "ok   $1"; else
    echo "FAIL $1 ($2)" >&2
    jq -c '[.tabs[] | {id, label, agent, agent_state, wait_ringing}], .alerts, .terminal' "$tmp/out/$3.json" >&2
    fail=1
  fi
}
# Waits up to 20 seconds for the expression on the active tab's dump.
until_true() { # name jq-expression dump
  n=0
  while :; do
    dump "$3"
    jq -e "$2" "$tmp/out/$3.json" >/dev/null && break
    n=$((n + 1))
    [ $n -le 20 ] || break
    sleep 1
  done
  check "$@"
}
active='(.tabs[] | select(.active))'

send 'wait 3000' 'type gemini' 'key enter'
until_true "gemini: tab shows the agent" "$active | .agent == \"gemini\" and .label == \"Gemini CLI\"" g0
until_true "gemini: Working while output runs" "$active | .agent_state == \"busy\"" g1
until_true "gemini: Needs Input after its OSC 9" "$active | .agent_state == {\"waiting\": \"Gemini needs your approval\"}" g2
check "gemini: the notification is in the list" '[.alerts[] | select(.body == "Gemini needs your approval")] | length == 1' g2
send 'type y'
until_true "gemini: a key answers the wait" "$active | .agent_state == null" g3

send 'key cmd-t' 'wait 2000' 'type amp' 'key enter'
until_true "amp: tab shows the agent" "$active | .agent == \"amp\"" a0
if grep -qx 'AMP_FORCE_BEL=1' "$tmp/out/amp.env"; then echo "ok   amp: launched with AMP_FORCE_BEL"; else echo "FAIL amp: no AMP_FORCE_BEL" >&2; fail=1; fi
until_true "amp: Needs Input after its bell" "$active | .agent_state == {\"waiting\": null}" a1
until_true "amp: a waiting notification follows the bell" "($active | .id) as \$t | [.alerts[] | select(.tab == \$t)] | length >= 1" a2

send 'key cmd-t' 'wait 2000' 'type qwen' 'key enter'
until_true "qwen: launched with the cozzle note" "$active | .agent == \"qwen\"" q0
if [ "$(head -2 "$tmp/out/qwen.args")" = "$(printf -- '--append-system-prompt\n<cozzle_environment>')" ]; then
  echo "ok   qwen: the note is appended to its system prompt"
else echo "FAIL qwen: arguments were $(head -2 "$tmp/out/qwen.args")" >&2; fail=1; fi

exit $fail
