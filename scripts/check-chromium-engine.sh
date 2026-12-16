#!/bin/sh
# Goes through what a user does with the optional Chromium engine, with a temp HOME and a copy of the
# app (macOS on Apple silicon): choose it, download it, restart, update cozzle, repair a damaged engine,
# and remove it. The download is the real one (141 MB) unless CHECK_ENGINE_STORE is set.
#
#   scripts/check-chromium-engine.sh <cozzle.app>
#     The app is a debug or release build with the engine helpers and without the engine in it
#     (scripts/bundle-dev.sh with CEF_PATH).
#     CHECK_ENGINE_STORE=<folder> starts with a copy of that engine folder (its <version> folder) instead
#     of downloading.
#     Stops only what it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
[ $# -eq 1 ] || { echo "usage: $0 <cozzle.app>" >&2; exit 2; }
source_app=$(cd "$1" && pwd)
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
fail() { echo "check-chromium-engine: $*" >&2; tail -5 "$tmp/app.log" >&2 2>/dev/null || true; exit 1; }
app=$tmp/cozzle.app
bin=$app/Contents/MacOS
framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
store="$tmp/home/Library/Application Support/cozzle/chromium-engine"
fresh_app() { rm -rf "$app"; cp -Rc "$source_app" "$app"; }
fresh_app
[ ! -e "$framework" ] || fail "$source_app has the engine in it already"
mkdir -p "$tmp/ws" "$tmp/web"
check_settings '{"systemNotifications": false, "language": "en"}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
echo '<title>engine</title><p>hello' > "$tmp/web/index.html"
python3 -m http.server "$port" --bind 127.0.0.1 -d "$tmp/web" >/dev/null 2>&1 &
server=$!
cat > "$tmp/zdot/.zshrc" <<RC
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
unset COZZLE_CHROMIUM

b() { "$app_cli" browser "$@"; }
start() {
  rm -rf "$tmp/lock" "$tmp/env"
  mkdir -p "$tmp/run"
  HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
  pid=$!
  n=0
  until [ -s "$tmp/env" ]; do
    kill -0 "$pid" 2>/dev/null || fail "the app ended while starting"
    n=$((n + 1))
    [ $n -le 90 ] || fail "the app did not start"
    sleep 1
  done
  . "$tmp/env"
}
stop() {
  kill "$pid"
  wait "$pid" 2>/dev/null || true
  for h in $(host); do kill "$h" 2>/dev/null || true; done
  sleep 1
}
# The state `browser engine` reports, and the engine a new tab really has.
state() {
  answer=$(b engine) || fail "browser engine: $answer"
  printf '%s\n' "$answer" | sed -n 's/^engine: //p; s/^state: //p' | tr '\n' ' ' | sed 's/ $//'
}
expect() { found=$(state); [ "$found" = "$1" ] || fail "$2: the engine is '$found', not '$1'"; }
tab_is() { # system|chromium what
  opened=$(b open "http://127.0.0.1:$port/" --new) || fail "$2: no tab: $opened"
  tab=$(printf '%s\n' "$opened" | sed -n 's/^tab: //p' | head -1)
  agent=$(b eval 'navigator.userAgent' --tab "$tab")
  case $agent in *Chrome/*) found=chromium ;; *) found=system ;; esac
  [ "$found" = "$1" ] || fail "$2: the tab is $found, not $1"
  echo "ok $2"
}
sealed() { codesign --verify --deep --strict "$app" 2>/dev/null; }

start
expect "system missing" "a new install"
tab_is system "the system web view is the default"
b engine use chromium >/dev/null
expect "chromium missing" "chosen, not downloaded"
tab_is system "nothing changes before the download"
if [ -n "${CHECK_ENGINE_STORE:-}" ]; then
  stop
  mkdir -p "$store"
  cp -Rc "$CHECK_ENGINE_STORE/" "$store/"
  start
else
  b engine install >/dev/null
  n=0
  while state | grep -q "downloading\|checking"; do
    n=$((n + 1))
    [ $n -le 600 ] || fail "the download takes too long"
    sleep 1
  done
  expect "chromium restart" "downloaded"
  echo "ok downloaded and checked in about ${n}s"
  tab_is system "no Chromium tab before the restart"
  stop
  start
fi
expect "chromium in-use" "after the restart"
tab_is chromium "Chromium tabs after the restart"
! sealed || fail "the engine is in the bundle, yet the seal did not change"
stop

fresh_app # what the updater does: the bundle is replaced, the engine is gone
[ ! -e "$framework" ] || fail "the updated app has an engine"
start
tab_is chromium "Chromium tabs after an update of cozzle"
stop

printf x >> "$framework/Resources/Info.plist"
start
tab_is chromium "a changed engine in the app is replaced from the checked copy"
stop

version=$(ls "$store")
printf x >> "$framework/Resources/icudtl.dat"
printf x >> "$store/$version/Chromium Embedded Framework.framework/Resources/icudtl.dat"
start
expect "chromium failed" "both copies changed"
[ ! -e "$framework" ] || fail "a changed engine stays in the app"
tab_is system "a changed engine is never loaded"
b engine remove >/dev/null
expect "system missing" "removed"
[ ! -e "$store" ] || fail "the engine is still on the disk"
stop
start
tab_is system "the system web view again after removing the engine"
stop
sealed || fail "the app's signature is not intact after removing the engine"
echo "ok the app's signature is intact again"
