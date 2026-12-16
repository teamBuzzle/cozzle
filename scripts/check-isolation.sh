#!/bin/sh
# Checks that a test app's terminal stays inside the test sandbox from check-lib.sh (no screen capture).
#
#   scripts/check-isolation.sh
#     Builds a debug app, starts it in the background with a temporary HOME, and asks its first terminal
#     for HOME, the `claude` on PATH (cozzle wraps it in a shell function) and what running it does. The real `claude` must never start.
#     Its browser tab must keep site data under the test's own name, and an app with a real name is refused.
#     Then it kills that app and checks that no command of a check script reaches another running app:
#     a stand-in for the user's app listens in a second HOME and counts what it receives.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-isolation: needs jq" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/out"
: > "$tmp/input"
HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input \
  "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

send() { printf '%s\n' "$@" >> "$tmp/input"; }
probe='clear; echo "H=$HOME"; echo "C=$(whence -p claude)"; claude; echo "X=$?"'
send 'wait 3000' "type $probe" 'key enter'
# Dump until the probe has finished (`X=` line) or 30 tries pass.
n=0
rows=
until printf '%s\n' "$rows" | grep -q '^X='; do
  n=$((n + 1))
  [ $n -le 30 ] || break
  rm -f "$tmp/out/a.json"
  send 'wait 1000' 'draw' "dump-menu $tmp/out/a.json"
  m=0
  until [ -s "$tmp/out/a.json" ]; do
    m=$((m + 1))
    [ $m -le 90 ] || { echo "check-isolation: no state dump" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
  rows=$(jq -r '.terminals[0].rows[] | sub(" +$"; "")' "$tmp/out/a.json")
done
fail=0
for want in "H=$tmp/home" "C=$tmp/stub/claude" "blocked in test" "X=97"; do
  if printf '%s\n' "$rows" | grep -qxF -- "$want"; then
    echo "ok   $want"
  else
    echo "FAIL $want" >&2
    fail=1
  fi
done

# The stand-in: a listener with an app file where `cozzle-cli` looks for the user's app.
# Its HOME is short, because `cozzle-cli` skips a folder whose socket path would be too long.
user=$(mktemp -d /tmp/cu.XXXXXX)
trap 'rm -rf "$user"; check_cleanup' EXIT
mkdir -p "$user/Library/Caches/cozzle/pty" "$user/.cache/cozzle/pty"
chmod 700 "$user/Library/Caches/cozzle/pty" "$user/.cache/cozzle/pty"
: > "$tmp/received"
python3 - "$user" "$tmp/received" <<'PY' &
import json, os, socket, sys
user, received = sys.argv[1:]
listener = socket.create_server(("127.0.0.1", 0))
entry = {"addr": "127.0.0.1:%d" % listener.getsockname()[1], "token": "ab", "pid": os.getpid(), "started": 1}
for place in ("Library/Caches", ".cache"):
    with open(f"{user}/{place}/cozzle/pty/app-{os.getpid()}.json", "w", opener=lambda p, f: os.open(p, f, 0o600)) as f:
        json.dump(entry, f)
open(received + ".ready", "w").close()
while True:
    connection, _ = listener.accept()
    with connection:
        connection.recv(65536)
        with open(received, "a") as f:
            f.write("request\n")
        connection.sendall(b'{"ok":false,"error":"stand-in"}\n')
PY
server=$!
n=0
until [ -e "$tmp/received.ready" ]; do n=$((n + 1)); [ $n -le 20 ] || exit 1; sleep 0.5; done
ep=$tmp/run/cozzle/app-$pid.json
addr=$(jq -r .addr "$ep") token=$(jq -r .token "$ep")
# guarded args...: one command as a check script sends it, in a shell of its own because a refusal ends that.
guarded() {
  sed "s/script=[0-9]*/script=/" "$app_cli" > "$tmp/app-cli-alone" && chmod +x "$tmp/app-cli-alone"
  HOME=$user COZZLE_ADDR=$1 COZZLE_TOKEN=$2 "$tmp/app-cli-alone" tab list > "$tmp/out/cli.txt" 2>&1
}
result() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: $3, not $2" >&2; cat "$tmp/out/cli.txt" >&2; fail=1; fi; }
requests() { wc -l < "$tmp/received" | tr -d ' '; }
guarded "$addr" "$token" && code=0 || code=$?
result "a command reaches the test app" 0 "$code"
if [ "$(uname -s)" = Darwin ]; then
  store() { "$tmp/check-store" "$1" > "$tmp/out/cli.txt" 2>&1 && code=0 || code=$?; }
  store "$root/target/debug/cozzle"
  result "the debug app's real site data is refused" 1 "$code"
  mkdir -p "$tmp/Real.app/Contents/MacOS"
  cp "$root/assets/macos/Info.plist" "$tmp/Real.app/Contents/Info.plist"
  store "$tmp/Real.app/Contents/MacOS/cozzle"
  result "the installed app's bundle id is refused" 1 "$code"
  plutil -replace CFBundleIdentifier -string test.cozzle.isolation "$tmp/Real.app/Contents/Info.plist"
  store "$tmp/Real.app/Contents/MacOS/cozzle"
  result "a bundle id of its own is accepted" 0 "$code"
  COZZLE_ADDR=$addr COZZLE_TOKEN=$token "$app_cli" browser open http://127.0.0.1:1/ > "$tmp/out/cli.txt" 2>&1 || true
  n=0
  until [ -d "$real_library/WebKit/$own_name" ] || [ $n -ge 20 ]; do n=$((n + 1)); sleep 0.5; done
  result "site data is kept under the test's own name" yes "$([ -d "$real_library/WebKit/$own_name" ] && echo yes || echo no)"
fi
guarded "$addr" abcd && code=0 || code=$?
result "a wrong token is refused" 99 "$code"
guarded "" "" && code=0 || code=$?
result "no address is refused" 99 "$code"
kill -9 "$pid"
guarded "$addr" "$token" && code=0 || code=$?
result "a command after the app was killed is refused" 99 "$code"
result "the other app received nothing" 0 "$(requests)"
# Without the guard and the runtime folder the same command does reach the other app, so the check above can fail.
( unset XDG_RUNTIME_DIR; HOME=$user COZZLE_ADDR=$addr COZZLE_TOKEN=$token COZZLE_PID=$pid "$bin/cozzle-cli" tab list ) > "$tmp/out/cli.txt" 2>&1 || true
result "the unguarded command reaches the other app" 1 "$(requests)"
# A refusal ends the whole script, even from a subshell behind `|| true`.
( trap - TERM; exec sh -c '
  sed "s/script=[0-9]*/script=$$/" "$1" > "$1-own"; chmod +x "$1-own"
  out=$("$1-own" tab list 2>&1) || true
  echo survived' sh "$app_cli" ) > "$tmp/out/cli.txt" 2>/dev/null && code=0 || code=$?
result "a refusal ends the script" 143 "$code"
[ $fail = 0 ] && echo "check-isolation: ok" || { printf '%s\n' "$rows" >&2; exit 1; }
