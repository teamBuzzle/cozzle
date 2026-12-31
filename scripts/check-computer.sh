#!/bin/sh
# Checks the helpers for computer use in a real app bundle, with a temp HOME (macOS): how they are signed, that they
# serve only the cozzle they are a part of, and that nothing but the user turns the feature on.
#
#   COZZLE_BUNDLE_ID=test.cozzle.computer COZZLE_BUNDLE_NO_OPEN=1 scripts/bundle-dev.sh
#   scripts/check-computer.sh target/debug/cozzle.app
#
# It never asks macOS for a permission, so the helpers of this test bundle have none: no window comes up, and no app is
# looked at or used. Stops only what it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
[ $# -eq 1 ] || { echo "usage: $0 <cozzle.app>" >&2; exit 2; }
source_app=$(cd "$1" && pwd)
tmp=$(mktemp -d)
# The bundle instead of the plain program. The name is for its first use; no Chromium is involved.
CHECK_CHROMIUM=$source_app
. "$root/scripts/check-lib.sh"
unset COZZLE_CHROMIUM
fail() { echo "check-computer: $*" >&2; tail -5 "$tmp/app.log" "$tmp/helper.log" >&2 2>/dev/null || true; exit 1; }
bid=$(plutil -extract CFBundleIdentifier raw "$source_app/Contents/Info.plist")

for pair in "computer:cozzle Computer Use" "computer-bypass:cozzle Computer Use (No Questions)"; do
  helper="$source_app/Contents/Helpers/${pair#*:}.app"
  signature=$(codesign -dv "$helper" 2>&1) || fail "${pair#*:} is not signed"
  printf '%s\n' "$signature" | grep -qx "Identifier=$bid.${pair%%:*}" || fail "${pair#*:} has another identity: $signature"
  printf '%s\n' "$signature" | grep -q 'flags=.*runtime' || fail "${pair#*:} has no hardened runtime"
  codesign --verify --strict "$helper" || fail "the signature of ${pair#*:} is broken"
done
codesign -dv "$source_app" 2>&1 | grep -q 'flags=.*runtime' || fail "cozzle.app has no hardened runtime"
[ ! -e "$source_app/Contents/MacOS/cozzle-computer" ] || fail "the helper program is also a part of cozzle itself"
codesign --verify --deep --strict "$source_app" || fail "the helpers broke the signature of cozzle.app"
echo "ok the helpers are signed on their own"

# cozzle-cli: hardened and without `get-task-allow`, which is how macOS decides that no debugger gets in. Yet an agent
# it starts still gets the user's DYLD_ variables.
cli="$source_app/Contents/MacOS/cozzle-cli"
codesign -dv "$cli" 2>&1 | grep -q 'flags=.*runtime' || fail "cozzle-cli has no hardened runtime"
rights=$(codesign -d --entitlements - --xml "$cli" 2>/dev/null)
case $rights in *get-task-allow*) fail "cozzle-cli lets debuggers in" ;; esac
cat > "$tmp/agent.c" <<'C'
#include <stdio.h>
#include <stdlib.h>
int main(void) { char *a = getenv("DYLD_LIBRARY_PATH"); fprintf(stderr, "%s\n", a ? a : "gone"); return 0; }
C
mkdir "$tmp/shim" "$tmp/real"
# As `tmux`, the way an agent team starts its panes, it runs the user's program of that name.
cc -o "$tmp/real/tmux" "$tmp/agent.c"
ln -s "$cli" "$tmp/shim/tmux"
got=$(DYLD_LIBRARY_PATH=/kept PATH="$tmp/shim:$tmp/real:$PATH" "$tmp/shim/tmux" 2>&1)
[ "$got" = /kept ] || fail "DYLD_LIBRARY_PATH does not reach what cozzle-cli starts: $got"
echo "ok DYLD_ variables reach an agent"
# The other way: what the system's ssh starts, as it starts cozzle-cli for a password, gets none.
got=$(DYLD_LIBRARY_PATH=/kept /usr/bin/ssh -F none -o BatchMode=yes -o ProxyCommand="$tmp/real/tmux" nowhere 2>&1 | grep -x -e /kept -e gone)
[ "$got" = gone ] || fail "ssh passes DYLD_ variables on: $got"
echo "ok none comes through ssh"

# A program that is not cozzle listens and starts the helper: it hangs up without a word.
cat > "$tmp/stranger.py" <<'PY'
import os, socket, subprocess, sys
folder, helper = sys.argv[1], sys.argv[2]
os.mkdir(folder, 0o700)
path = os.path.join(folder, "s")
listener = socket.socket(socket.AF_UNIX)
listener.bind(path)
listener.listen(1)
listener.settimeout(20)
child = subprocess.Popen([helper, path, "en"])
stream, _ = listener.accept()
stream.settimeout(20)
said = stream.recv(4096)
print("said" if said else "silent", child.wait(20))
PY
helper="$source_app/Contents/Helpers/cozzle Computer Use.app/Contents/MacOS/cozzle-computer"
answer=$(python3 -I "$tmp/stranger.py" "$tmp/cu" "$helper") || fail "the helper did not end for a stranger"
[ "$answer" = "silent 0" ] || fail "the helper answered a stranger: $answer"
"$helper" || fail "the helper without a socket failed"
echo "ok a helper serves no other program"

mkdir -p "$tmp/ws" "$tmp/run"
check_settings '{"systemNotifications": false, "language": "en"}'
cat > "$tmp/zdot/.zshrc" <<RC
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
COZZLE_COMPUTER_LOG=$tmp/helper.log HOME=$tmp/home "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
n=0
until [ -s "$tmp/env" ]; do
  kill -0 "$pid" 2>/dev/null || fail "the app ended while starting"
  n=$((n + 1))
  [ $n -le 90 ] || fail "the app did not start"
  sleep 1
done
. "$tmp/env"

field() { "$app_cli" computer status | sed -n "s/^$1: //p"; }
is_off() { # what
  mode=$(field mode)
  [ "$mode" = off ] || fail "$1: the mode is '$mode'"
  # Off, and not a helper that could not be reached.
  case $(field problem) in *"computer use is off"*) ;; *) fail "$1: $("$app_cli" computer status)" ;; esac
  if answer=$("$app_cli" computer use TextEdit --reason "a test" 2>&1); then fail "$1: use says $answer"; fi
  case $answer in *"computer use is off"*) ;; *) fail "$1: use says $answer" ;; esac
  echo "ok $1"
}
is_off "off after a new install"
# What a program can write turns nothing on: macOS has not given the permission.
printf '{"limit":"bypass","seen":"off","stopped":false}\n' > "$tmp/home/.config/cozzle/computer-use.json"
[ "$(field chosen)" = bypass ] || fail "the limit was not read"
is_off "a written file does not turn it on"
for command in "settings set computerUse bypass" "computer on" "computer settings bypass"; do
  # shellcheck disable=SC2086 # One word each.
  "$app_cli" $command >/dev/null 2>&1 || true
done
is_off "no command turns it on"
if pgrep -f "$source_app/Contents/Helpers" >/dev/null; then
  sleep 2
  if pgrep -f "$source_app/Contents/Helpers" >/dev/null; then fail "a helper stayed behind"; fi
fi
echo "ok no helper stays behind"
