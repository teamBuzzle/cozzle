#!/bin/sh
# Separate browser sessions and `browser ask` endings, in a debug app with a temp HOME (no screen capture).
#
#   scripts/check-browser-sessions.sh [shots-dir]
#     Two tabs on one local site: the default session signed in as "admin", session "qa" as "qa".
#     Each keeps its own cookie and localStorage, also after a restart. Then `browser ask`: a condition
#     already true fails at once, `ask --done` ends a pending ask, and stopping the shell that ran an ask
#     removes it. Last, `browser session delete` and `browser clear-data` ask, and delete once allowed. With shots-dir, writes the window
#     (the app draws its own frame) before and after the restart.
#     Stops only the app, the web server and the terminal host it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-browser-sessions: jq is needed" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins --features shot
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
shots=${1:-}
[ -z "$shots" ] || mkdir -p "$shots"
ws=$tmp/demo-app
mkdir -p "$ws" "$tmp/run" "$tmp/out" "$tmp/www"
check_settings '{"systemNotifications": false, "language": "en"}'
cat > "$tmp/www/index.html" <<'HTML'
<!doctype html><title>Demo sign-in</title>
<h1 id="who">signed out</h1>
<button id="sign-in">Sign in</button>
<script>
  // A session cookie (no expiry) plus localStorage, like a common sign-in.
  window.signIn = (name) => { document.cookie = "user=" + name + "; path=/"; localStorage.who = name; return name; };
  window.who = () => (document.cookie.match(/user=([^;]*)/) || [, "none"])[1] + "/" + (localStorage.who || "none");
  document.getElementById("who").textContent = window.who();
</script>
HTML
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$tmp/www" > "$tmp/http.log" 2>&1 &
server=$!
site="http://127.0.0.1:$port/index.html"

cat > "$tmp/zdot/.zshrc" <<RC
PROMPT='$ '
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
: > "$tmp/input"
start_app() {
  # The last app's are exported here. A helper shell of the new app would inherit them and write them to env first.
  unset COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI
  rm -rf "$tmp/lock" "$tmp/env"
  HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" "$@" >> "$tmp/app.log" 2>&1 &
  pid=$!
  wait_file "$tmp/env"
  . "$tmp/env"
}
send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-browser-sessions: no $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
    sleep 1
  done
}
shot() {
  [ -n "$shots" ] || return 0
  send 'wait 300' 'draw' "shot $shots/$1.png"
  wait_file "$shots/$1.png"
}
cli() { "$app_cli" "$@"; }
fail=0
expect() { # name expected actual
  if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: expected '$2', got '$3'" >&2; fail=1; fi
}
tab_of() { sed -n 's/^tab: //p' | head -1; }
who() { cli browser eval 'who()' "$@"; }

start_app "$ws"
admin=$(cli browser open "$site" --new | tab_of)
qa=$(cli browser open "$site" --session qa | tab_of)
cli browser eval 'signIn("admin")' --tab "$admin" > /dev/null
cli browser eval 'signIn("qa")' --tab "$qa" > /dev/null
expect "default tab keeps the admin sign-in" "admin/admin" "$(who --tab "$admin")"
expect "qa tab has its own sign-in" "qa/qa" "$(who --tab "$qa")"
expect "without --tab, --session picks the qa tab" "qa/qa" "$(who --session qa)"
cli browser tabs > "$tmp/out/tabs.txt"
grep -q "qa" "$tmp/out/tabs.txt" && echo "ok   browser tabs shows the session" || { echo "FAIL tabs: $(cat "$tmp/out/tabs.txt")" >&2; fail=1; }
# Reloading saves session cookies (after a page commit) for both stores.
cli browser reload --tab "$admin" > /dev/null
cli browser reload --tab "$qa" > /dev/null
# The app saves its tabs every 10 seconds.
sleep 12
shot sessions-before-restart

# Restart: tabs, sessions and sign-ins come back.
kill "$pid"
wait "$pid" 2>/dev/null || true
for h in $(host); do kill "$h" 2>/dev/null || true; done
sleep 1
# Without a folder argument the app restores the saved session.
start_app
# The saved tabs come back right after the first terminal starts.
n=0
until cli browser tabs | grep -q ",qa,"; do
  n=$((n + 1))
  [ $n -le 30 ] || { echo "FAIL the qa tab did not come back: $(cli browser tabs)" >&2; exit 1; }
  sleep 1
done
# A restored tab makes its page when first used; open it again and wait for the load.
cli browser open "$site" --tab "$admin" > /dev/null
cli browser open "$site" --tab "$qa" > /dev/null
expect "after restart, the default tab is still admin" "admin/admin" "$(who --tab "$admin")"
expect "after restart, the qa tab is still qa" "qa/qa" "$(who --tab "$qa")"
shot sessions-after-restart

# browser ask: an already-true condition is refused at once.
if cli browser ask --tab "$qa" "Sign in" --until '#who' > "$tmp/out/ask1.txt" 2>&1; then
  echo "FAIL ask with a true condition succeeded" >&2; fail=1
else
  grep -q "already true" "$tmp/out/ask1.txt" && echo "ok   ask with a true condition fails" || { echo "FAIL ask1: $(cat "$tmp/out/ask1.txt")" >&2; fail=1; }
fi
# ask --done ends a pending ask without a condition.
cli browser ask --tab "$qa" "Check the page" > "$tmp/out/ask2.txt" 2>&1 &
asker=$!
sleep 2
cli browser ask --tab "$qa" --done > /dev/null
wait "$asker" && grep -q "result: done" "$tmp/out/ask2.txt" && echo "ok   ask --done ends the ask" || { echo "FAIL ask2: $(cat "$tmp/out/ask2.txt")" >&2; fail=1; }
# Stopping the shell that ran an ask (its child keeps running) removes the ask.
sh -c "\"$app_cli\" browser ask --tab $qa 'Check the page'; true" > /dev/null 2>&1 &
shell=$!
sleep 2
kill -TERM "$shell"
sleep 3
if cli browser ask --tab "$qa" --cancel > "$tmp/out/ask3.txt" 2>&1; then
  echo "FAIL the ask stayed after its shell ended" >&2; fail=1
else
  grep -q "no pending ask" "$tmp/out/ask3.txt" && echo "ok   ask ends with its shell" || { echo "FAIL ask3: $(cat "$tmp/out/ask3.txt")" >&2; fail=1; }
fi

# Deleting a session: refused while its tab is open, then empties it.
cli browser session delete qa > /dev/null 2>&1 && { echo "FAIL delete with an open tab" >&2; fail=1; } || echo "ok   delete waits for the tabs to close"
cli tab close "$qa" > /dev/null
sleep 1
# allowed <name> args...: sends a command that asks first, and clicks Allow on its card as the user would.
allowed() {
  name=$1; shift
  cli "$@" > "$tmp/out/$name.txt" 2>&1 &
  asking=$!
  sleep 2
  send 'wait 800' 'draw' "dump $tmp/out/$name.json"
  wait_file "$tmp/out/$name.json"
  at=$(jq -r '[.asks.corner[] | select(.name == "ask-allow")][0] | "\(.x + .w / 2 | floor) \(.y + .h / 2 | floor)"' "$tmp/out/$name.json")
  send 'wait 800' "down $at" "up $at"
  wait "$asking" || { echo "FAIL $name: $(cat "$tmp/out/$name.txt")" >&2; fail=1; }
}
allowed delete browser session delete qa
qa=$(cli browser open "$site" --session qa | tab_of)
expect "a deleted session starts empty" "none/none" "$(who --tab "$qa")"
expect "the default session is untouched" "admin/admin" "$(who --tab "$admin")"
cli browser eval 'signIn("qa")' --tab "$qa" > /dev/null
allowed clear browser clear-data
grep -q "cleared" "$tmp/out/clear.txt" && echo "ok   clear-data says when it is done" || { echo "FAIL clear: $(cat "$tmp/out/clear.txt")" >&2; fail=1; }
expect "clear-data signs the default session out" "none/none" "$(who --tab "$admin")"
expect "clear-data signs the qa session out" "none/none" "$(who --tab "$qa")"

[ "$fail" = 0 ] && echo "check-browser-sessions: ok" || { echo "check-browser-sessions: failed" >&2; exit 1; }
