#!/bin/sh
# Checks Relay with a debug app and fake agents (no real Claude Code, Codex or MCP server runs).
#
#   scripts/check-relay.sh
#     Starts a debug app in the background with a temp HOME and XDG_RUNTIME_DIR. Two terminal tabs run
#     a fake `codex` (keeps a session record open and writes its turn events, like Codex) and a fake
#     `claude` (reports UserPromptSubmit and Stop through `cozzle-cli agent-hook`, like Claude Code's
#     hooks). Each fake answers a `[cozzle relay]` message by writing the step's files. Then:
#     (a) job 1 runs analyze → implement → review REWORK → implement (round 1) → review PASS
#     (b) each session got its brief once, later messages stayed short, and they name files by absolute path
#     (c) job 2 stops on a BLOCKED review with the reason
#     (d) `.ade/` ignores itself for Git, and the audit log has relay.send events without the text
#     (e) job 3 has no free session to take: it starts both, Codex with the first step as its launch prompt,
#         and runs to PASS
#     (f) a request queued behind the blocked job 2, whose sessions are gone, says what it waits for; after
#         Stop on job 2 it starts new sessions, sends its first step once and runs to PASS
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-relay: jq is needed" >&2; exit 1; }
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

# The fakes read the pasted message line by line; a bracketed paste may wrap it in ESC[200~ … ESC[201~.
cat > "$tmp/stub/codex" <<'SH'
#!/bin/sh
log="$HOME/.codex/sessions/2026/12/04/rollout-2026-12-04T00-00-00-00000000-0000-4000-8000-000000000001.jsonl"
mkdir -p "${log%/*}"
printf '{"type":"session_meta","payload":{"id":"00000000-0000-4000-8000-000000000001","cwd":"%s"}}\n' "$PWD" >> "$log"
exec 3>>"$log"
ev() { printf '{"type":"event_msg","payload":{"type":"%s"}}\n' "$1" >&3; }
echo "fake codex ready"
handle() {
  line=$(printf '%s' "$1" | tr -d '\033' | sed 's/\[20[01]~//g')
  printf '%s\n' "$line" >> "$HOME/codex-input"
  case $line in
    *"[cozzle relay]"*)
      run=$(printf '%s' "$line" | sed -n 's/.* run \([^ ]*\) .*/\1/p')
      step=$(printf '%s' "$line" | sed -n 's/.* step \([a-z]*\) .*/\1/p') ;;
    "write the artifact list"*) list=${line##*: } ;;
    "artifact list: "*) list=${line#artifact list: } ;;
    "write instruction for Claude: "*) out=${line#write instruction for Claude: } ;;
    "write rework instruction if REWORK: "*) out=${line#write rework instruction if REWORK: } ;;
    "write result: "*)
      result=${line#write result: }
      ev task_started
      sleep 1
      if [ "$step" = analyze ]; then
        printf '# fake design\n' > "$PWD/design-$run.md"
        printf '[{"path":"%s","kind":"design","note":"fake"}]\n' "$PWD/design-$run.md" > "$list"
        printf 'Add the fake button.\n' > "$out"
        printf '{"run_id":"%s","step":"analyze","status":"done","instruction":"%s"}\n' "$run" "$out" > "$result"
      else
        verdict=$(head -1 "$HOME/verdicts")
        tail -n +2 "$HOME/verdicts" > "$HOME/verdicts.next" && mv "$HOME/verdicts.next" "$HOME/verdicts"
        case $verdict in
          REWORK)
            printf 'Fix the fake label.\n' > "$out"
            printf '{"run_id":"%s","step":"review","verdict":"REWORK","instruction":"%s","findings":[{"evidence":"label differs","target":"button","change":"rename","check":"label reads OK"}]}\n' "$run" "$out" > "$result" ;;
          BLOCKED) printf '{"run_id":"%s","step":"review","verdict":"BLOCKED","reason":"fake system down"}\n' "$run" > "$result" ;;
          *) printf '{"run_id":"%s","step":"review","verdict":"PASS"}\n' "$run" > "$result" ;;
        esac
      fi
      echo "codex wrote $result"
      ev task_complete ;;
  esac
}
# A session cozzle started gets its first step after the launch flags (`codex ... -- "<prompt>"`).
while [ "$#" -gt 0 ]; do
  if [ "$1" = -- ]; then
    shift
    [ "$#" -gt 0 ] && printf '%s\n' "$1" | while IFS= read -r l; do handle "$l"; done
    break
  fi
  shift
done
while IFS= read -r l; do handle "$l"; done
SH
cat > "$tmp/stub/claude" <<'SH'
#!/bin/sh
me=$$
hook() { printf '%s' "$1" | "$COZZLE_CLI" agent-hook "$me" > /dev/null 2>&1; }
hook '{"hook_event_name":"SessionStart","session_id":"fake-claude-1"}'
echo "fake claude ready"
while IFS= read -r line; do
  line=$(printf '%s' "$line" | tr -d '\033' | sed 's/\[20[01]~//g')
  printf '%s\n' "$line" >> "$HOME/claude-input"
  case $line in
    *"[cozzle relay]"*) run=$(printf '%s' "$line" | sed -n 's/.* run \([^ ]*\) .*/\1/p') ;;
    "write result: "*)
      result=${line#write result: }
      hook '{"hook_event_name":"UserPromptSubmit","session_id":"fake-claude-1","prompt":"relay"}'
      sleep 1
      printf '{"run_id":"%s","step":"implement","status":"done","changes":["fake button"],"apply":{"status":"none","evidence":"no external system"},"verification":[{"check":"fake","result":"pass"}],"commits":[],"open_items":[]}\n' "$run" > "$result"
      echo "claude wrote $result"
      hook '{"hook_event_name":"Stop","session_id":"fake-claude-1","last_assistant_message":"done"}' ;;
  esac
done
SH
chmod +x "$tmp/stub/codex" "$tmp/stub/claude"

: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" "$ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-relay: no $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
fail=0
ok() { echo "ok   $1"; }
no() { echo "FAIL $1" >&2; fail=1; }
id_of() { sed -n 's/^id: //p' | head -1; }

send 'wait 2500'
wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
export XDG_RUNTIME_DIR=$tmp/run
as() { COZZLE_TAB=$COZZLE_TAB COZZLE_TAB_KEY=$COZZLE_TAB_KEY "$COZZLE_CLI" "$@" 2>&1; }
# Waits until the job's state.json says `status`; prints the last state on timeout.
wait_status() {
  state=$ws/.ade/$1/state.json
  n=0
  until [ -s "$state" ] && [ "$(jq -r .status "$state")" = "$2" ]; do
    n=$((n + 1))
    [ $n -le 120 ] || { echo "check-relay: $1 not $2" >&2; cat "$state" >&2 2>/dev/null; tail -20 "$tmp/app.log" >&2; return 1; }
    sleep 1
  done
}

cx=$(as tab new terminal --cwd "$ws" --name fake-codex --run codex | id_of)
cl=$(as tab new terminal --cwd "$ws" --name fake-claude --run claude | id_of)
as tab read "$cx" --until 'fake codex ready' --timeout 30000 > /dev/null && ok "fake codex runs in tab $cx" || no "fake codex"
as tab read "$cl" --until 'fake claude ready' --timeout 30000 > /dev/null && ok "fake claude runs in tab $cl" || no "fake claude"
as tab status "$cx" | grep -q 'agent: codex' && ok "tab $cx is seen as Codex" || no "tab $cx agent ($(as tab status "$cx"))"
as tab status "$cl" | grep -q 'agent: claude' && ok "tab $cl is seen as Claude Code" || no "tab $cl agent ($(as tab status "$cl"))"
sleep 3

# (a) A full job with one rework round.
printf 'REWORK\nPASS\nBLOCKED\n' > "$tmp/home/verdicts"
send "relay-start $cx $cl Add a fake button"
wait_file "$ws/.ade/TASK001/state.json"
send "relay-start $cx $cl Another fake change"
wait_status TASK002 queued && ok "a: next request waits in the same worktree" || no "a: request was not queued"
if wait_status TASK001 passed; then
  state=$ws/.ade/TASK001/state.json
  steps=$(jq -r '[.history[] | "\(.step):\(.round):\(.outcome)"] | join(" ")' "$state")
  [ "$steps" = "analyze:0:done implement:0:done review:0:REWORK implement:1:done review:1:PASS" ] \
    && ok "a: analyze → implement → REWORK → implement r1 → PASS" || no "a: history $steps"
  [ "$(jq -r .round "$state")" = 1 ] && ok "a: one rework round" || no "a: round $(jq -r .round "$state")"
  [ "$(jq -r .name "$state")" = "작업 001" ] && ok "a: numbered job name" || no "a: name $(jq -r .name "$state")"
  grep -q 'TASK001' "$ws/SHARED.md" && ok "a: SHARED.md lists the job" || no "a: no job in SHARED.md"
else
  no "a: job 1 did not pass"
fi

# (b) Briefs once per session, short messages after.
[ "$(grep -c 'TASK001/brief-codex.md' "$tmp/home/codex-input")" = 1 ] && ok "b: Codex got its brief once for TASK001" || no "b: Codex briefs for TASK001"
[ "$(grep -c 'TASK001/brief-claude.md' "$tmp/home/claude-input")" = 1 ] && ok "b: Claude got its brief once for TASK001" || no "b: Claude briefs for TASK001"
[ "$(jq '[.history[] | select(.step == "implement")] | length' "$ws/.ade/TASK001/state.json")" = 2 ] && ok "b: Claude ran twice for TASK001" || no "b: Claude runs for TASK001"
grep -q "read instruction: /" "$tmp/home/claude-input" && ok "b: paths are absolute" || no "b: relative paths"
[ -s "$ws/.ade/TASK001/prompts/rework.md" ] && ok "b: prompts fixed in the job" || no "b: no prompts/rework.md"

# (c) A BLOCKED review stops the job with the reason.
if wait_status TASK002 blocked; then
  jq -e '.note.key == "relay.note.blocked" and .note.detail == "fake system down"' "$ws/.ade/TASK002/state.json" > /dev/null \
    && ok "c: blocked with the reason" || no "c: note $(jq -c .note "$ws/.ade/TASK002/state.json")"
else
  no "c: job 2 did not block"
fi

# (d) Git ignore and audit.
[ "$(cat "$ws/.ade/.gitignore")" = '*' ] && ok "d: .ade ignores itself" || no "d: .ade/.gitignore"
log=$tmp/home/.config/cozzle/audit.jsonl
[ "$(jq -s '[.[] | select(.event == "relay.send")] | length' "$log")" -ge 7 ] && ok "d: relay.send audited" || no "d: relay.send events"
grep -q 'write result' "$log" && no "d: message text in the audit log" || ok "d: message text left out"

# (e) With no agent tab left, a job started from the request alone starts both sessions itself.
as tab close "$cx" > /dev/null; as tab close "$cl" > /dev/null
sleep 2
ws=$tmp/second-app
mkdir -p "$ws"
as workspace open "$ws" > /dev/null
printf 'PASS\n' > "$tmp/home/verdicts"
send "relay-start - - A third fake change"
if wait_status TASK001 passed; then
  jq -e '.codex.pid != null and .claude.pid != null and (.history | length) == 3' "$ws/.ade/TASK001/state.json" > /dev/null \
    && ok "e: started both sessions and passed" || no "e: state $(jq -c '{codex, claude, history}' "$ws/.ade/TASK001/state.json")"
else
  no "e: job 3 did not pass"
fi

# (f) Back in the first worktree: job 2 is still blocked there and its sessions are closed.
ws=$tmp/demo-app
as workspace open "$ws" > /dev/null
sleep 2
printf 'PASS\n' > "$tmp/home/verdicts"
send "relay-start - - A fourth fake change"
if wait_status TASK003 queued && sleep 3 && jq -e '.note.key == "relay.note.queued" and (.note.detail | startswith("TASK002"))' "$ws/.ade/TASK003/state.json" > /dev/null; then
  ok "f: queued job names the job it waits for"
else
  no "f: queued note $(jq -c .note "$ws/.ade/TASK003/state.json" 2>/dev/null)"
fi
send "relay-stop TASK002"
if wait_status TASK003 passed; then
  jq -e '.codex.pid != null and .claude.pid != null and (.history | length) == 3' "$ws/.ade/TASK003/state.json" > /dev/null \
    && ok "f: started new sessions after Stop and passed" || no "f: state $(jq -c '{codex, claude, history}' "$ws/.ade/TASK003/state.json")"
  [ "$(grep -c 'TASK003/brief-codex.md' "$tmp/home/codex-input")" = 1 ] && ok "f: first step sent once" || no "f: first step sent $(grep -c 'TASK003/brief-codex.md' "$tmp/home/codex-input") times"
  sed -n '/^```json$/,/^```$/p' "$ws/SHARED.md" | sed '1d;$d' > "$tmp/shared.json"
  jq -e --argjson pid "$(jq .codex.pid "$ws/.ade/TASK003/state.json")" '.sessions.codex_pid == $pid and .jobs.TASK003.status == "passed" and .jobs.TASK002.status == "stopped"' "$tmp/shared.json" > /dev/null \
    && ok "f: SHARED.md keeps the new connection and statuses" || no "f: SHARED.md $(cat "$tmp/shared.json")"
else
  no "f: queued job did not pass"
fi

exit $fail
