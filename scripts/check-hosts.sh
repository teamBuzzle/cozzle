#!/bin/sh
# Checks the pull request and issue commands on GitLab and Gitea/Forgejo remotes in a debug app, with
# stub `glab` and `tea` (no screen capture, no network, no real repository).
#
#   scripts/check-hosts.sh gitlab|forgejo
#     Starts the app in the background with a temp HOME.
#     gitlab:  `origin` is https://gitlab.example.com/group/sub/app.git (nested groups, listed in `gitHosts`).
#     forgejo: `origin` is ssh://git@forge.example.com:2222/acme/demo.git, known through the user
#              setting `gitHosts`; the stub `tea` has a login for that host.
#     Both push to a local bare remote. The stub CLI replays tests/fixtures/<host> and logs its
#     arguments and working folder. The first cozzle terminal runs `cozzle pr ...` and
#     `cozzle issue list`, and the script checks the answers and the calls (read-only, never from
#     inside the repository, the repository named in every call).
set -eu

host=${1:-gitlab}
case "$host" in gitlab | forgejo) ;; *) echo "usage: check-hosts.sh gitlab|forgejo" >&2; exit 2 ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)
command -v git >/dev/null || { echo "check-hosts: needs git" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
if [ "$host" = gitlab ]; then
  check_settings '{"systemNotifications": false, "gitHosts": {"gitlab.example.com": "gitlab"}}'
  origin=https://gitlab.example.com/group/sub/app.git
else
  check_settings '{"systemNotifications": false, "gitHosts": {"forge.example.com": "forgejo"}}'
  origin=ssh://git@forge.example.com:2222/acme/demo.git
fi

g() { git -C "$tmp/ws" -c user.name=check -c user.email=check@example.invalid -c commit.gpgsign=false "$@" >/dev/null; }
git init -q --bare "$tmp/remote.git"
git -C "$tmp/ws" init -q -b main
echo one > "$tmp/ws/a.txt"
g add a.txt
g commit -qm "first"
g remote add origin "$origin"
g config remote.origin.pushurl "$tmp/remote.git"
g push -q origin main
g checkout -qb fix-login
echo two >> "$tmp/ws/a.txt"
g commit -qam "Fix login redirect"
g push -q -u origin fix-login

# The stub CLIs: one line per call (working folder, then the arguments), answers from the fixtures.
fx=$root/tests/fixtures/gitlab
cat > "$tmp/stub/glab" <<SH
#!/bin/sh
{ printf '%s' "\$(pwd)"; for a in "\$@"; do printf ' [%s]' "\$a"; done; echo; } >> "$tmp/out/cli.log"
for a in "\$@"; do last=\$a; done
case "\$last" in
  projects/group%2Fsub%2Fapp) cat "$fx/project.json" ;;
  */merge_requests\?source_branch=*) cat "$fx/merge_requests.json" ;;
  */statuses\?*) cat "$fx/statuses.json" ;;
  */discussions\?*) cat "$fx/discussions.json" ;;
  */jobs/8002/trace) printf 'section_start:1:step_script\r\033[0K\$ cargo test\nerror: test failed\n' ;;
  */issues\?*) cat "$fx/issues.json" ;;
  *) echo "stub glab: unexpected \$*" >&2; exit 1 ;;
esac
SH
fy=$root/tests/fixtures/gitea
cat > "$tmp/stub/tea" <<SH
#!/bin/sh
{ printf '%s' "\$(pwd)"; for a in "\$@"; do printf ' [%s]' "\$a"; done; echo; } >> "$tmp/out/cli.log"
for a in "\$@"; do last=\$a; done
case "\$1 \$2 \$last" in
  "logins list json") cat "$fy/logins.json" ;;
  "api -l /api/v1/repos/acme/demo") cat "$fy/repo.json" ;;
  "api -l /api/v1/repos/acme/demo/pulls?"*) cat "$fy/pulls.json" ;;
  "api -l /api/v1/repos/acme/demo/commits/"*/status) cat "$fy/status.json" ;;
  "api -l /api/v1/repos/acme/demo/issues?"*) cat "$fy/issues.json" ;;
  *) echo "stub tea: unexpected \$*" >&2; exit 1 ;;
esac
SH
chmod +x "$tmp/stub/glab" "$tmp/stub/tea"

cat > "$tmp/run.sh" <<RUN
cd "$tmp/ws"
cozzle pr status > "$tmp/out/pr.txt" 2>&1; echo \$? > "$tmp/out/pr.code"
cozzle pr comments > "$tmp/out/comments.txt" 2>&1
cozzle pr checks > "$tmp/out/checks.txt" 2>&1
cozzle issue list --search login > "$tmp/out/issues.txt" 2>&1
touch "$tmp/out/done"
RUN
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

n=0
until [ -e "$tmp/out/done" ]; do
  n=$((n + 1))
  [ $n -le 120 ] || { echo "check-hosts: no results" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
  sleep 1
done

cd "$tmp/out"
status=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1" >&2; status=1; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

check "pr status answers" '[ "$(cat pr.code)" = 0 ] && grep -q "number: 12" pr.txt && grep -q "state: open" pr.txt'
check "issue list" 'grep -q "Fix login on Safari" issues.txt'
check "the CLI never runs inside the repository" '! grep -q "^$tmp/ws" cli.log'
if [ "$host" = gitlab ]; then
  check "pr status counts pipeline jobs" 'grep -q "failed: 2" pr.txt && grep -q "pending: 1" pr.txt && grep -q "unresolved: 2" pr.txt'
  check "pr comments lists unresolved discussions" 'grep -q "Handle the None case" comments.txt && ! grep -q "Done\." comments.txt'
  check "pr checks gives the failed job log" 'grep -q "error: test failed" checks.txt'
  check "every call names the host" '! grep -v -q "\[api\] \[--hostname\] \[gitlab.example.com\]" cli.log'
  check "the fork merge request is skipped" '! grep -q "merge_requests/3" pr.txt'
  check "search is URL-encoded" 'grep -q "search=login" cli.log'
  check "no write calls" '! grep -q "\[POST\]\|\[PUT\]" cli.log'
else
  check "pr status counts commit statuses" 'grep -q "failed: 1" pr.txt && grep -q "pending: 1" pr.txt'
  check "the login for the host is used" '! grep "\[api\]" cli.log | grep -v -q "\[-l\] \[forge\]"'
  check "no write calls" '! grep -q "\[POST\]" cli.log'
fi
kill -0 "$pid" 2>/dev/null && ok "app alive" || bad "app alive"
[ $status = 0 ] || { echo "--- cli.log" >&2; cat cli.log >&2; for f in *.txt; do echo "--- $f" >&2; cat "$f" >&2; done; }
exit $status
