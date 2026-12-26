#!/bin/sh
# Checks the common support for agents other than Claude Code and Codex in a debug app (no screen capture).
#
#   scripts/check-other-agents.sh
#     Starts a debug app with the check-lib.sh sandbox and replaces stubs with fake agents. `gemini` and
#     `qwen` run the hooks cozzle hands them (the settings file their system-defaults variable names) with
#     events in each agent's real format: the dump must show Working, Needs Input with the agent's text, the
#     wait gone after the answer, a finished-turn notification with the reply, and the model and context in
#     the status bar. `amp` rings the bell (the heuristic path), `copilot` must get cozzle's plugin folder.
#     Permission cards: `qwen`, `copilot` and `opencode` then send a permission request through the hook
#     cozzle hands them; the card is answered by clicking it, and the decision text the stub's hook prints
#     must be that agent's format (allow, deny, and none after Go to Terminal). No real agent runs.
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
    # Qwen Code lists a session with a terminal UI there; cozzle shows cards only for those.
    printf 'mkdir -p "$HOME/.%s/sessions"; echo "{\\"kind\\":\\"tui\\"}" > "$HOME/.%s/sessions/$$.json"\n' "$name" "$name"
    printf 'cmd=$("%s" -r ".hooks | to_entries[0].value[0].hooks[0].command" "$%s")\n' "$jq" "$var"
    printf 'ev() { "%s" -c ".$1" "%s" | sh -c "$cmd"; }\n' "$jq" "$tmp/fixtures/$name.json"
    printf 'work() { i=0; while [ $i -lt 20 ]; do i=$((i + 1)); printf "working %%s\\n" $i; sleep 0.2; done; }\n'
    for step in "$@"; do
      case $step in
        ask) printf 'echo "fake %s asks"; read -r answer\n' "$name" ;;
        gate) printf 'until [ -e "%s/go-%s" ]; do sleep 0.2; done\n' "$tmp" "$name" ;;
        permit:*) printf 'ev %s > "%s/out/%s.decision"\n' "${step#permit:}" "$tmp" "$name" ;;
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
cp "$root/tests/fixtures/agent-hooks/qwen.json" "$root/tests/fixtures/agent-hooks/copilot.json" \
  "$root/tests/fixtures/agent-hooks/opencode.json" "$tmp/fixtures/"
hooked gemini GEMINI_CLI_SYSTEM_DEFAULTS_PATH BeforeAgent work BeforeTool Notification ask AfterTool work AfterAgent
hooked qwen QWEN_CODE_SYSTEM_DEFAULTS_PATH UserPromptSubmit work Notification ask PostToolUseFailure work Stop \
  gate permit:PermissionRequest
# gated <file>: waits until the test creates it.
gated() { printf 'until [ -e "%s/%s" ]; do sleep 0.2; done\n' "$tmp" "$1"; }
# Copilot runs the permission hook from cozzle's plugin folder (`--plugin-dir <folder>`) twice.
{
  printf '#!/bin/sh\nprintf "%%s\\n" "$@" > "%s/out/copilot.args"\n' "$tmp"
  printf 'cmd=$("%s" -r ".hooks.PermissionRequest[0].bash" "$2/hooks.json")\n' "$jq"
  printf 'ev() { "%s" -c ".$1" "%s/fixtures/copilot.json" | sh -c "$cmd"; }\n' "$jq" "$tmp"
  gated go-copilot
  printf 'ev PermissionRequest > "%s/out/copilot.decision"\n' "$tmp"
  gated go-copilot2
  printf 'ev PermissionRequestEdit > "%s/out/copilot.decision2"; touch "%s/out/copilot.done2"\nsleep 60\n' "$tmp" "$tmp"
} > "$tmp/stub/copilot"
chmod +x "$tmp/stub/copilot"
# OpenCode's plugin runs the CLI it names with the event; the stub does the same with a request.
{
  # The plugin goes only to 1.x, which cozzle asks for first.
  printf '#!/bin/sh\n[ "$1" = --version ] && { echo 1.19.6; exit; }\nenv > "%s/out/opencode.env"\n' "$tmp"
  printf 'cli=$(sed -n "s/^const CLI = \\"\\(.*\\)\\";\\$/\\1/p" "$OPENCODE_CONFIG_DIR/plugins/cozzle.js")\n'
  gated go-opencode
  printf '"%s" -c .permission_reply "%s/fixtures/opencode.json" | "$cli" agent-hook --agent opencode $$ > "%s/out/opencode.decision"\nsleep 60\n' "$jq" "$tmp" "$tmp"
} > "$tmp/stub/opencode"
chmod +x "$tmp/stub/opencode"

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
    jq -c '[.tabs[] | {id, label, agent, agent_state}], .alerts, .terminal' "$tmp/out/$3.json" >&2
    fail=1
  fi
}
# Waits up to 20 seconds for the expression on the active tab's dump.
until_true() { # name jq-expression dump
  tries=0 # `dump` counts in n
  while :; do
    dump "$3"
    jq -e "$2" "$tmp/out/$3.json" >/dev/null && break
    tries=$((tries + 1))
    [ $tries -le 20 ] || break
    sleep 1
  done
  check "$@"
}
active='(.tabs[] | select(.active))'
click() { # <dump> <probe>: clicks the center of a bottom-right element in that dump
  x=$(jq -r --arg n "$2" '[.asks.corner[] | select(.name == $n)][0] | .x + .w / 2 | floor' "$tmp/out/$1.json")
  y=$(jq -r --arg n "$2" '[.asks.corner[] | select(.name == $n)][0] | .y + .h / 2 | floor' "$tmp/out/$1.json")
  send 'wait 800' "down $x $y" "up $x $y"
}
# card <name> <tool> <dump>: a live card for that tool's request is up.
card() { until_true "$1: a card for its permission request" "[.asks.pending[] | select(.tool == \"$2\" and .card and .live)] | length == 1" "$3"; }
# decided <name> <file> <jq-expression>: the decision the stub's hook printed, waited for.
decided() {
  n=0
  until [ -e "$tmp/out/$2.done" ] || [ -s "$tmp/out/$2" ]; do
    n=$((n + 1)); [ $n -le 20 ] || break; sleep 1
  done
  if [ -s "$tmp/out/$2" ] && jq -e "$3" "$tmp/out/$2" >/dev/null; then echo "ok   $1"; else
    echo "FAIL $1: the hook printed '$(cat "$tmp/out/$2" 2>/dev/null)'" >&2; fail=1
  fi
}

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
touch "$tmp/go-qwen"
card qwen run_shell_command q0
click q0 ask-allow
decided "qwen: Allow prints its PermissionRequest decision" qwen.decision \
  '.hookSpecificOutput == {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow"}}'

send 'key cmd-t' 'wait 2000' 'type copilot' 'key enter'
until_true "copilot: tab shows the agent" "$active | .agent == \"copilot\"" c0
plugin=$(sed -n '2p' "$tmp/out/copilot.args")
if [ "$(head -1 "$tmp/out/copilot.args")" = "--plugin-dir" ] && grep -q 'agent-hook --agent copilot' "$plugin/hooks.json"; then
  echo "ok   copilot: launched with cozzle's plugin folder"
else echo "FAIL copilot: arguments were $(cat "$tmp/out/copilot.args")" >&2; fail=1; fi
touch "$tmp/go-copilot"
card copilot Bash c1
click c1 ask-deny
decided "copilot: Deny prints its permissionRequest decision" copilot.decision \
  '.behavior == "deny" and .hookSpecificOutput.decision.behavior == "deny"'
touch "$tmp/go-copilot2"
card copilot Edit c2
click c2 ask-go
n=0
until [ -e "$tmp/out/copilot.done2" ]; do n=$((n + 1)); [ $n -le 20 ] || break; sleep 1; done
if [ -e "$tmp/out/copilot.done2" ] && [ ! -s "$tmp/out/copilot.decision2" ]; then
  echo "ok   copilot: Go to Terminal ends the hook without a decision"
else echo "FAIL copilot: after Go to Terminal the hook printed '$(cat "$tmp/out/copilot.decision2" 2>/dev/null)'" >&2; fail=1; fi
until_true "copilot: no card left" '.asks.pending | length == 0' c3

send 'key cmd-t' 'wait 2000' 'type opencode' 'key enter'
until_true "opencode: tab shows the agent" "$active | .agent == \"opencode\"" o0
touch "$tmp/go-opencode"
card opencode bash o1
click o1 ask-allow
decided "opencode: Allow prints the reply its plugin passes on" opencode.decision '. == {"reply": "once"}'

exit $fail
