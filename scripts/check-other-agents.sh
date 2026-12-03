#!/bin/sh
# Checks the common support for agents other than Claude Code and Codex in a debug app (no screen capture).
#
#   scripts/check-other-agents.sh
#     Starts a debug app with the check-lib.sh sandbox and replaces stubs with fake agents. `gemini` and
#     `qwen` run the hooks cozzle hands them (the settings file their system-defaults variable names) with
#     events in each agent's real format: the dump must show Working, Needs Input with the agent's text, the
#     wait gone after the answer, a finished-turn notification with the reply, and the model and context in
#     the status bar. `amp` rings the bell (the heuristic path), `copilot` must get cozzle's plugin folder.
#     No real agent runs.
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
fake amp '\007'

# hooked <name> <variable> <events...>: runs the hook command from cozzle's settings file with each event
# (`fixture key` in the agent's fixture file), printing between them. `ask` waits for a line on stdin.
jq=$(command -v jq)
hooked() {
  name=$1 var=$2
  shift 2
  {
    printf '#!/bin/sh\nprintf "%%s\\n" "$@" > "%s/out/%s.args"\nenv > "%s/out/%s.env"\n' "$tmp" "$name" "$tmp" "$name"
    printf 'cmd=$("%s" -r ".hooks | to_entries[0].value[0].hooks[0].command" "$%s")\n' "$jq" "$var"
    printf 'ev() { "%s" -c ".$1" "%s" | sh -c "$cmd"; }\n' "$jq" "$tmp/fixtures/$name.json"
    printf 'work() { i=0; while [ $i -lt 20 ]; do i=$((i + 1)); printf "working %%s\\n" $i; sleep 0.2; done; }\n'
    for step in "$@"; do
      case $step in
        ask) printf 'echo "fake %s asks"; read -r answer\n' "$name" ;;
        work) printf 'work\n' ;;
        *) printf 'ev %s\n' "$step" ;;
      esac
    done
    printf 'echo "fake %s done"; sleep 60\n' "$name"
  } > "$tmp/stub/$name"
  chmod +x "$tmp/stub/$name"
}
# The real formats (tests/fixtures/agent-hooks), with the chat record moved into this test.
mkdir -p "$tmp/fixtures"
cp "$root/tests/fixtures/agent-hooks/gemini-chat.jsonl" "$tmp/fixtures/"
"$jq" --arg t "$tmp/fixtures/gemini-chat.jsonl" 'map_values(.transcript_path = $t)' \
  "$root/tests/fixtures/agent-hooks/gemini.json" > "$tmp/fixtures/gemini.json"
cp "$root/tests/fixtures/agent-hooks/qwen.json" "$tmp/fixtures/"
hooked gemini GEMINI_CLI_SYSTEM_DEFAULTS_PATH BeforeAgent work BeforeTool Notification ask AfterTool work AfterAgent
hooked qwen QWEN_CODE_SYSTEM_DEFAULTS_PATH UserPromptSubmit work Notification ask PostToolUseFailure work Stop
cat > "$tmp/stub/copilot" <<SH
#!/bin/sh
printf '%s\n' "\$@" > "$tmp/out/copilot.args"
sleep 60
SH
chmod +x "$tmp/stub/copilot"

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

# hooked_checks <name> <label> <waiting text> <reply> <model> <context %>
hooked_checks() {
  until_true "$1: tab shows the agent" "$active | .agent == \"$1\" and .label == \"$2\"" "$1-0"
  if grep -q "agent-hook --agent $1" "$(sed -n 's/^[A-Z_]*SYSTEM_DEFAULTS_PATH=//p' "$tmp/out/$1.env")"; then
    echo "ok   $1: launched with cozzle's hooks in its system defaults file"
  else echo "FAIL $1: no hooks file in its environment" >&2; fail=1; fi
  until_true "$1: Working from its hooks" "$active | .agent_state == \"busy\"" "$1-1"
  until_true "$1: Needs Input with its own text" "$active | .agent_state == {\"waiting\": \"$3\"}" "$1-2"
  send 'type y' 'key enter'
  until_true "$1: the answer ends the wait" "$active | .agent_state == \"busy\"" "$1-3"
  until_true "$1: the finished turn is announced with the reply" "[.alerts[] | select(.body == \"$4\")] | length == 1" "$1-4"
  # Output that ran up to the end event keeps Working for a few seconds (`stream_step`).
  until_true "$1: idle after the turn" "$active | .agent_state == null" "$1-6"
  until_true "$1: model and context in the status bar" \
    "[.status_bar[] | select(.agent == \"$1\")][0] | .model == $5 and (.gauges[0].percent == \"$6\")" "$1-5"
}

send 'wait 3000' 'type gemini' 'key enter'
hooked_checks gemini "Gemini CLI" 'Action required: Run `npm test`?' "All tests pass." '"gemini-2.5-pro"' 90

send 'key cmd-t' 'wait 2000' 'type amp' 'key enter'
until_true "amp: tab shows the agent" "$active | .agent == \"amp\"" a0
if grep -qx 'AMP_FORCE_BEL=1' "$tmp/out/amp.env"; then echo "ok   amp: launched with AMP_FORCE_BEL"; else echo "FAIL amp: no AMP_FORCE_BEL" >&2; fail=1; fi
until_true "amp: Needs Input after its bell" "$active | .agent_state == {\"waiting\": null}" a1
until_true "amp: a waiting notification follows the bell" "($active | .id) as \$t | [.alerts[] | select(.tab == \$t)] | length >= 1" a2

send 'key cmd-t' 'wait 2000' 'type qwen' 'key enter'
hooked_checks qwen "Qwen Code" "Qwen Code needs your permission to use run_shell_command" "Done: the build is green." null 58
if [ "$(head -2 "$tmp/out/qwen.args")" = "$(printf -- '--append-system-prompt\n<cozzle_environment>')" ]; then
  echo "ok   qwen: the note is appended to its system prompt"
else echo "FAIL qwen: arguments were $(head -2 "$tmp/out/qwen.args")" >&2; fail=1; fi

send 'key cmd-t' 'wait 2000' 'type copilot' 'key enter'
until_true "copilot: tab shows the agent" "$active | .agent == \"copilot\"" c0
plugin=$(sed -n '2p' "$tmp/out/copilot.args")
if [ "$(head -1 "$tmp/out/copilot.args")" = "--plugin-dir" ] && grep -q 'agent-hook --agent copilot' "$plugin/hooks.json"; then
  echo "ok   copilot: launched with cozzle's plugin folder"
else echo "FAIL copilot: arguments were $(cat "$tmp/out/copilot.args")" >&2; fail=1; fi

exit $fail
