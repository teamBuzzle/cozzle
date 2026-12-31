#!/bin/sh
# Computer use on Linux against real windows (src/computer/linux_*.rs), for a runner of CI. It starts a session bus, a
# display and a window manager of its own, so nothing here reaches the desktop of a person.
#
#   scripts/check-computer-linux.sh <test program of cozzle-computer> <cozzle>
set -eu
[ -n "${CI:-}" ] || { echo "check-computer-linux: only on a runner of CI" >&2; exit 1; }
root=$(cd "$(dirname "$0")/.." && pwd -P)

if [ "${1:-}" != inside ]; then
  tmp=$(mktemp -d)
  mkdir -m 700 "$tmp/run" "$tmp/home"
  export XDG_RUNTIME_DIR="$tmp/run" HOME="$tmp/home" COZZLE_TEST_LOCK="$tmp/lock" XDG_SESSION_TYPE=x11
  unset DISPLAY WAYLAND_DISPLAY
  exec dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" "$0" inside "$1" "$2"
fi

tests=$2 cozzle=$3
pids=
trap 'for pid in $pids; do kill "$pid" 2>/dev/null || true; done' EXIT
wait_for() {
  what=$1; shift
  for _ in $(seq 600); do
    if "$@"; then return; fi
    sleep 0.1
  done
  echo "check-computer-linux: never: $what" >&2
  exit 1
}

# This display has no lock screen, so a stand-in answers.
python3 "$root/scripts/computer-linux-app.py" --lock-screen > "$HOME/lock.log" 2>&1 &
pids="$pids $!"
wait_for "the lock screen" grep -q ready "$HOME/lock.log"
openbox & pids="$pids $!"
wait_for "the window manager" sh -c 'xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"'

for part in linux_desktop linux_ui linux_helper; do
  "$tests" "computer::$part::" --ignored --test-threads=1 --nocapture
done

# cozzle as the helper, started by somebody else.
python3 - "$cozzle" "$HOME" <<'P'
import socket, subprocess, sys

cozzle, home = sys.argv[1:]
start = [cozzle, "--computer-helper", "ask", "en", home]
own, its = socket.socketpair()
helper = subprocess.run(start, stdin=its, capture_output=True, timeout=60)
assert b"another program than cozzle started it" in helper.stderr, helper.stderr
helper = subprocess.run(start, stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
assert b"cozzle starts it, with a socket" in helper.stderr, helper.stderr
P
echo "check-computer-linux: passed"
