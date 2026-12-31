#!/bin/sh
# Computer use on Linux against real windows (src/computer/linux_*_tests.rs), for a runner of CI. It starts a session bus
# of its own, and with `x11` a display and a window manager, so nothing here reaches the desktop of a person.
#
#   scripts/check-computer-linux.sh x11|gnome|kde <test program of cozzle-computer> <cozzle>
#
# On Wayland it runs the tests of the desktop only: the presses of the UI test need X.
set -eu
[ -n "${CI:-}" ] || { echo "check-computer-linux: only on a runner of CI" >&2; exit 1; }
root=$(cd "$(dirname "$0")/.." && pwd -P)

if [ "${2:-}" != inside ]; then
  place=$1 tests=$2 cozzle=$3
  tmp=$(mktemp -d)
  mkdir -m 700 "$tmp/run" "$tmp/home"
  export XDG_RUNTIME_DIR="$tmp/run" HOME="$tmp/home" COZZLE_TEST_LOCK="$tmp/lock"
  unset DISPLAY WAYLAND_DISPLAY
  case $place in
    x11) export XDG_SESSION_TYPE=x11
      exec dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" "$0" x11 inside "$tests" "$cozzle" ;;
    gnome|kde) export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY=cozzle-test GDK_BACKEND=wayland
      exec dbus-run-session -- "$0" "$place" inside "$tests" "$cozzle" ;;
  esac
  echo "check-computer-linux: x11, gnome or kde" >&2
  exit 1
fi

place=$1 tests=$3 cozzle=$4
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

# Nobody locks this screen and it has no login of its own, so a stand-in answers.
python3 "$root/scripts/computer-linux-app.py" --lock-screen > "$HOME/lock.log" 2>&1 &
pids="$pids $!"
wait_for "the lock screen" grep -q ready "$HOME/lock.log"

case $place in
  x11) openbox & pids="$pids $!"
    wait_for "the window manager" sh -c 'xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"' ;;
  gnome) gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x800 --wayland-display "$WAYLAND_DISPLAY" > "$HOME/shell.log" 2>&1 & pids="$pids $!"
    wait_for "the desktop" test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ;;
  kde) QT_QPA_PLATFORM=offscreen kwin_wayland --virtual --width 1280 --height 800 --socket "$WAYLAND_DISPLAY" > "$HOME/shell.log" 2>&1 & pids="$pids $!"
    wait_for "the desktop" test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ;;
esac

run() { "$tests" "$1" --ignored --test-threads=1 --nocapture; }
run computer::linux_desktop::
if [ "$place" = x11 ]; then run computer::linux_ui::; fi

# The helper as cozzle starts it: it says hello on a socket, asks for nothing it was not given, and leaves with cozzle.
python3 - "$cozzle" <<'P'
import json, socket, subprocess, sys

own, its = socket.socketpair()
helper = subprocess.Popen([sys.argv[1], "--computer-helper", "ask", "en"], stdin=its)
its.close()
own.settimeout(60)
said = own.makefile()
hello = json.loads(said.readline())["hello"]
assert (hello["mode"], hello["allowed"]) == ("ask", False), hello
own.sendall(json.dumps({"id": 1, "op": "open", "session": "s", "agent": "A", "app": "Calculator", "level": "see", "reason": "Try"}).encode() + b"\n")
end = json.loads(said.readline())
assert end["event"] == "ended" and "not turned this on" in end["why"], end
helper.wait(60)

own, its = socket.socketpair()
helper = subprocess.Popen([sys.argv[1], "--computer-helper", "ask", "en"], stdin=its)
its.close()
own.settimeout(60)
own.makefile().readline()
own.sendall(b'{"id": 1, "op": "permit", "what": "accessibility"}\n')
assert json.loads(own.makefile().readline())["hello"]["allowed"], "the mode that asks needs only the user"
own.shutdown(socket.SHUT_RDWR)
helper.wait(60)

# Somebody else at the other end, or none at all.
helper = subprocess.run([sys.argv[1], "--computer-helper", "ask", "en"], stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
assert b"cozzle starts it" in helper.stderr, helper.stderr
P
echo "check-computer-linux: $place passed"
