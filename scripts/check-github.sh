#!/bin/sh
# Checks the GitHub pull request and issue commands in a debug app, with a stub `gh` (no screen capture,
# no network, no real repository).
#
#   scripts/check-github.sh
#     Starts the app in the background with a temp HOME.
#     Makes a temporary repository on branch `fix-login` whose `origin` URL names github.com/acme/demo
#     but pushes to a local bare remote. A stub `gh` replays tests/fixtures/github and logs its arguments
#     and working folder; a stub `claude` records how it was launched. The first cozzle terminal runs
#     `cozzle pr ...` and `cozzle issue ...`, and the script checks the answers, the `gh` calls (one per
#     status, always `-R`, never from inside the repository), the issue worktree and branch, the `#7` tab
#     and the agent's prompt.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v git >/dev/null || { echo "check-github: needs git" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false, "editorAgent": "claude"}'
fx=$root/tests/fixtures/github

g() { git -C "$tmp/ws" -c user.name=check -c user.email=check@example.invalid -c commit.gpgsign=false "$@" >/dev/null; }
git init -q --bare "$tmp/remote.git"
git -C "$tmp/ws" init -q -b main
echo one > "$tmp/ws/a.txt"
g add a.txt
g commit -qm "first"
g remote add origin https://github.com/acme/demo.git
g config remote.origin.pushurl "$tmp/remote.git"
g push -q origin main
g checkout -qb fix-login
echo two >> "$tmp/ws/a.txt"
g commit -qam "Fix login redirect"
g push -q -u origin fix-login

# The stub gh: one line per call (working folder, then the arguments), answers from the fixtures.
cat > "$tmp/stub/gh" <<SH
#!/bin/sh
{ printf '%s' "\$(pwd)"; for a in "\$@"; do printf ' [%s]' "\$a"; done; echo; } >> "$tmp/out/gh.log"
case "\$1 \$2" in
  "api graphql") cat "$fx/status.json" ;;
  "api -i") printf 'HTTP/2.0 304 Not Modified\nEtag: W/"x"\n\n' ;;
  "issue list") cat "$fx/issues.json" ;;
  "issue view") printf '%s' '{"number":7,"title":"Fix login on Safari","body":"Login fails after the redirect.","url":"https://github.com/acme/demo/issues/7"}' ;;
  "run view") cat "$fx/log_failed.txt" ;;
  *) echo "stub gh: unexpected \$*" >&2; exit 1 ;;
esac
SH
chmod +x "$tmp/stub/gh"
# The stub agent stays running, so the issue holds its slot.
cat > "$tmp/stub/claude" <<SH
#!/bin/sh
printf '%s\n' "\$@" > "$tmp/out/claude.args"
pwd > "$tmp/out/claude.pwd"
sleep 120
SH
chmod +x "$tmp/stub/claude"

cat > "$tmp/run.sh" <<RUN
cd "$tmp/ws"
cozzle pr status > "$tmp/out/pr.txt" 2>&1; echo \$? > "$tmp/out/pr.code"
cozzle pr comments > "$tmp/out/comments.txt" 2>&1
cozzle pr checks > "$tmp/out/checks.txt" 2>&1
cozzle issue list --search login > "$tmp/out/issues.txt" 2>&1
cozzle issue start 7 > "$tmp/out/start.txt" 2>&1
cozzle issue start 7 > "$tmp/out/again.txt" 2>&1; echo \$? > "$tmp/out/again.code"
sleep 4
cozzle issue queue > "$tmp/out/queue.txt" 2>&1
cozzle tab list > "$tmp/out/tabs.txt" 2>&1
touch "$tmp/out/done"
RUN
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

n=0
until [ -e "$tmp/out/done" ]; do
  n=$((n + 1))
  [ $n -le 120 ] || { echo "check-github: no results" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

cd "$tmp/out"
status=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1" >&2; status=1; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

check "pr status answers" '[ "$(cat pr.code)" = 0 ] && grep -q "number: 42" pr.txt && grep -q "state: open" pr.txt'
check "pr status counts checks" 'grep -q "failed: 2" pr.txt && grep -q "pending: 1" pr.txt && grep -q "unresolved: 1" pr.txt'
check "pr comments lists unresolved threads" 'grep -q "Handle the None case" comments.txt && ! grep -q "Done\." comments.txt'
check "pr checks gives the failed log tail" 'grep -q "error: test failed" checks.txt'
check "issue list" 'grep -q "Fix login on Safari" issues.txt'
check "issue start" 'grep -q "issue: 7" start.txt && grep -q "started: true" start.txt'
check "the same issue is not started twice" '[ "$(cat again.code)" = 1 ]'
check "issue queue shows it running" 'grep -q "^  7," queue.txt'
check "worktree on the issue branch" '[ -d "$tmp/ws.worktrees/issue-7-fix-login-on-safari" ] && git -C "$tmp/ws" rev-parse -q --verify refs/heads/issue-7-fix-login-on-safari >/dev/null'
check "the tab is named #7" 'grep -q "#7" tabs.txt'
check "the agent runs in the worktree" '[ "$(cat claude.pwd 2>/dev/null)" = "$(cd "$tmp/ws.worktrees/issue-7-fix-login-on-safari" && pwd -P)" ] || grep -q "issue-7-fix-login-on-safari" claude.pwd'
check "the agent got the issue as data, then the task" 'grep -q "<issue>" claude.args && grep -q "https://github.com/acme/demo/issues/7" claude.args && grep -q "Do not push" claude.args'
check "every gh call names the repository" '! grep "\[issue\]\|\[run\]" gh.log | grep -v -q "\[-R\] \[acme/demo\]"'
check "gh never runs inside the repository" '! grep -q "^$tmp/ws" gh.log'
check "search goes as one --search= argument" 'grep -q "\[--search=login\]" gh.log'
check "status is one GraphQL request for the branch" 'grep "\[graphql\]" gh.log | grep -q "\[branch=fix-login\]"'
check "no write calls" '! grep -q "\[create\]\|\[merge\]\|\[comment\]" gh.log'
kill -0 "$pid" 2>/dev/null && ok "app alive" || bad "app alive"
[ $status = 0 ] || { echo "--- gh.log" >&2; cat gh.log >&2; for f in *.txt; do echo "--- $f" >&2; cat "$f" >&2; done; }
exit $status
