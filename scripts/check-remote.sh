#!/bin/sh
# Remote workspace panels over a fake ssh (scripts/fake-ssh): no server or sshd needed.
#
#   scripts/check-remote.sh
#     1. `cozzle-cli remote-git` maps the placeholder root, keeps hostile names and messages as data,
#        and asks ssh for no password prompt.
#     2. A debug app restores a remote workspace in the background with a temp HOME, lists its files,
#        opens, edits and saves one, reads Git status, then shows the error when the connection drops
#        and recovers after it returns. Checked through `COZZLE_TEST_INPUT` dumps, not the screen.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
command -v jq >/dev/null || { echo "check-remote: needs jq" >&2; exit 1; }
cargo build --manifest-path "$root/Cargo.toml" --bin cozzle --bin cozzle-cli
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
# CHECK_KEEP=<folder> keeps the dumps and logs of a failed run there.
fail() {
  echo "check-remote: $*" >&2
  if [ -n "${CHECK_KEEP-}" ]; then cp -R "$tmp/out" "$tmp/app.log" "$tmp/ssh.log" "$CHECK_KEEP/" 2>/dev/null || true; fi
  exit 1
}

mkdir -p "$tmp/run" "$tmp/fake" "$tmp/out"
cp "$root/scripts/fake-ssh" "$tmp/fake/ssh"
chmod +x "$tmp/fake/ssh"
export PATH="$tmp/fake:$PATH" FAKE_SSH_LOG="$tmp/ssh.log" FAKE_SSH_DOWN="$tmp/down"
export HOME="$tmp/home" XDG_RUNTIME_DIR="$tmp/run"

# The "server" folder. No spaces in it (the test input's `open` splits on spaces); hostile names inside.
srv="$tmp/srv/repo"
mkdir -p "$srv/sub dir"
git -C "$srv" init -q -b main
git -C "$srv" config user.email test@example.com
git -C "$srv" config user.name Test
printf 'hello\n' > "$srv/a.txt"
printf 'x\n' > "$srv/sub dir/it's \$(touch pwned).txt"
printf 'y\n' > "$srv/-rf"
git -C "$srv" add -A
git -C "$srv" commit -qm init
place="$tmp/run/cozzle/ssh/me@fake$srv"

# 1. The git shim.
printf 'changed\n' > "$srv/a.txt"
out=$("$bin/cozzle-cli" remote-git me@fake -C "$place" status --porcelain)
[ "$out" = " M a.txt" ] || fail "status: $out"
"$bin/cozzle-cli" remote-git me@fake -C "$place" commit -qam "msg \$(touch pwned) 'q'"
[ "$(git -C "$srv" log -1 --format=%s)" = "msg \$(touch pwned) 'q'" ] || fail "commit message"
"$bin/cozzle-cli" remote-git me@fake -C "$place" rm -q --cached -- "-rf" || fail "leading dash path"
git -C "$srv" reset -q
[ ! -e "$srv/pwned" ] && [ ! -e pwned ] || fail "a name ran as a command"
grep -qx 'BatchMode=yes' "$tmp/ssh.log" || fail "ssh may prompt for a password"
if "$bin/cozzle-cli" remote-git me@fake -C "$place/../../etc" status 2>/dev/null; then
  fail "a path outside the root was followed"
fi

# 2. The app.
printf 'again\n' > "$srv/a.txt"
mkdir -p "$HOME/.config/cozzle"
jq -n --arg root "$place" --arg remote "me@fake:$srv" \
  '{workspaces: [{root: $root, remote: $remote, tabs: [{kind: "terminal", cwd: $root}]}], panel: 0}' \
  > "$HOME/.config/cozzle/session.json"
: > "$tmp/input"
COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" > "$tmp/app.log" 2>&1 &
pid=$!

cat >> "$tmp/input" <<IN
wait 4000
draw
dump-files $tmp/out/files.json
open $place/a.txt
wait 2500
draw
dump $tmp/out/opened.json
down 600 300
up 600 300
wait 300
key cmd-up
type Z
key cmd-s
wait 2500
key cmd-shift-g
wait 3000
draw
dump $tmp/out/state.json
sh touch $tmp/down
IN
# A background app's timers may run late, so each phase dumps every 5 s for up to 40 s.
for i in 1 2 3 4 5 6 7 8; do printf 'wait 5000\ndraw\ndump %s/out/down%s.json\n' "$tmp" "$i" >> "$tmp/input"; done
echo "sh rm -f $tmp/down" >> "$tmp/input"
for i in 1 2 3 4 5 6 7 8; do printf 'wait 5000\ndraw\ndump %s/out/back%s.json\n' "$tmp" "$i" >> "$tmp/input"; done
n=0
until [ -s "$tmp/out/back8.json" ]; do
  n=$((n + 1))
  [ $n -le 240 ] || {
    if [ -n "${CHECK_KEEP-}" ] && command -v sample >/dev/null; then sample "$pid" 2 -file "$CHECK_KEEP/sample.txt" >/dev/null 2>&1 || true; fi
    fail "no state from the app"
  }
  sleep 1
done

jq -e 'map(.name) | index("a.txt") and index("sub dir") and index("-rf")' "$tmp/out/files.json" >/dev/null ||
  fail "file list: $(jq -c 'map(.name)' "$tmp/out/files.json")"
[ "$(cat "$srv/a.txt")" = "Zagain" ] || {
  jq -c '.editor' "$tmp/out/opened.json" "$tmp/out/state.json" >&2
  grep -i "open\|remote\|save" "$tmp/app.log" | tail -20 >&2
  fail "save: $(cat "$srv/a.txt")"
}
jq -e '.remote.repos[0].branch == "main" and (.remote.repos[0].changes | index("a.txt"))' \
  "$tmp/out/state.json" >/dev/null || fail "git status: $(jq -c .remote "$tmp/out/state.json")"
jq -se 'any(.remote.files_error != null)' "$tmp"/out/down?.json >/dev/null ||
  fail "no error while down: $(jq -c .remote "$tmp/out/down8.json")"
jq -e '.remote.files_error == null' "$tmp/out/back8.json" >/dev/null ||
  fail "no recovery: $(jq -c .remote "$tmp/out/back8.json")"
[ ! -e "$srv/sub dir/pwned" ] && [ ! -e "$srv/pwned" ] || fail "a name ran as a command"
echo "check-remote: ok"
