#!/bin/sh
# Goes through the life of the optional Chromium engine, with a temp HOME and a copy of the
# app (macOS on Apple silicon): choose it, download it, restart, update cozzle, repair a damaged engine,
# and remove it. The download is the real one (141 MB) unless CHECK_ENGINE_STORE is set.
#
#   scripts/check-chromium-engine.sh <cozzle.app>
#     The app is a debug or release build with the engine helpers and without the engine in it
#     (scripts/bundle-dev.sh with CEF_PATH).
#     CHECK_ENGINE_STORE=<folder> starts with a copy of that engine folder (its <version> folder) instead
#     of downloading.
#     A debug build starts in the background. A release build comes to the front and takes the keyboard.
#     Stops only what it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
[ $# -eq 1 ] || { echo "usage: $0 <cozzle.app>" >&2; exit 2; }
source_app=$(cd "$1" && pwd)
tmp=$(mktemp -d)
# Checks that the app has a name of its own, and removes what it leaves in the real home.
CHECK_CHROMIUM=$source_app
. "$root/scripts/check-lib.sh"
fail() { echo "check-chromium-engine: $*" >&2; tail -5 "$tmp/app.log" >&2 2>/dev/null || true; exit 1; }
app=$tmp/cozzle.app
bin=$app/Contents/MacOS
framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
store="$tmp/home/Library/Application Support/cozzle/chromium-engine"
fresh_app() { rm -rf "$app"; cp -Rc "$source_app" "$app"; }
fresh_app
"$tmp/check-store" "$bin/cozzle" > /dev/null || exit 1
[ ! -e "$framework" ] || fail "$source_app has the engine in it already"
mkdir -p "$tmp/ws" "$tmp/web"
check_settings '{"systemNotifications": false, "language": "en"}'
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
echo '<title>engine</title><p>hello' > "$tmp/web/index.html"
python3 -m http.server "$port" --bind 127.0.0.1 -d "$tmp/web" >/dev/null 2>&1 &
server=$!
tls_port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tmp/tls.key" -out "$tmp/tls.crt" -days 2 -subj /CN=localhost 2>/dev/null
openssl s_server -accept "$tls_port" -key "$tmp/tls.key" -cert "$tmp/tls.crt" -www >/dev/null 2>&1 &
server="$server $!"
cat > "$tmp/zdot/.zshrc" <<RC
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
unset COZZLE_CHROMIUM

b() { "$app_cli" browser "$@"; }
start() { # [folder]; without one the app restores its tabs
  # A helper shell of the new app would write the last app's address first.
  unset COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI
  rm -rf "$tmp/lock" "$tmp/env"
  mkdir -p "$tmp/run"
  HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$@" > "$tmp/app.log" 2>&1 &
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
# A site with a certificate nobody trusts: `open` fails, and what the warning page of a Chromium browser
# takes as "go on" (its link, or typing a word) does not open the site.
bad_url=https://localhost:$tls_port/
bad_tabs() { b tabs | grep -F "\"$bad_url" | sed -n 's/^  \([0-9][0-9]*\),.*/\1/p'; }
stays_refused() { # what tab
  for key in t h i s i s u n s a f e; do b press "$key" --tab "$2" >/dev/null 2>&1 || true; done
  sleep 2
  b eval 'document.getElementById("proceed-link")?.click()' --tab "$2" >/dev/null 2>&1 || true
  sleep 2
  now=$(b eval 'location.protocol + document.title' --tab "$2")
  [ "$now" = "chrome-error:Privacy error" ] || fail "$1: the tab shows '$now'"
  echo "ok $1"
}
bad_certificate_is_refused() { # what [browser options]
  what=$1
  shift
  if opened=$(b open "$bad_url" --new "$@" 2>&1); then fail "$what: open says $opened"; fi
  case $opened in *ERR_CERT_*) ;; *) fail "$what: open does not name the reason: $opened" ;; esac
  tab=$(bad_tabs | sort -n | tail -1)
  [ -n "$tab" ] || fail "$what: no tab to try it in"
  stays_refused "$what" "$tab"
}
sealed() { codesign --verify --deep --strict "$app" 2>/dev/null; }

start "$tmp/ws"
expect "system missing" "a new install"
tab_is system "the system web view is the default"
for change in "use chromium" install remove; do
  b engine $change >/dev/null 2>&1 &
  asking=$!
  sleep 2
  kill -0 "$asking" 2>/dev/null || fail "engine $change: did not wait for the user"
  expect "system missing" "engine $change without the user's answer"
  kill "$asking"
  wait "$asking" 2>/dev/null || true
done
echo "ok the command changes nothing without the user"
stop
# The user's choice in the settings. No script can answer the card in a release build.
choose() { check_settings '{"systemNotifications": false, "language": "en", "browser": {"engine": "'"$1"'"}}'; }
choose chromium
start "$tmp/ws"
expect "chromium missing" "chosen, not downloaded"
tab_is system "nothing changes before the download"
stop
if [ -n "${CHECK_ENGINE_STORE:-}" ]; then
  mkdir -p "$store"
  cp -Rc "$CHECK_ENGINE_STORE/" "$store/"
  start "$tmp/ws"
else
  # With an engine of another version there, cozzle gets its own without being asked.
  mkdir -p "$store/0"
  start "$tmp/ws"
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
  rm -rf "$store/0"
  start "$tmp/ws"
fi
expect "chromium in-use" "after the restart"
tab_is chromium "Chromium tabs after the restart"
curl -sk "https://localhost:$tls_port/" | grep -q s_server || fail "the site with the bad certificate does not answer"
bad_certificate_is_refused "a bad certificate is refused"
bad_certificate_is_refused "a bad certificate is refused in a named session" --session bad
tab_is chromium "a page that opens a window"
before=$(bad_tabs | wc -l)
b eval "Object.assign(document.createElement('a'), { href: '$bad_url', target: '_blank' }).click()" --tab "$tab" >/dev/null
n=0
until [ "$(bad_tabs | wc -l)" -gt "$before" ]; do
  n=$((n + 1))
  [ $n -le 20 ] || fail "the window did not open as a tab"
  sleep 1
done
stays_refused "a bad certificate is refused in a window a page opened" "$(bad_tabs | sort -n | tail -1)"
! sealed || fail "the engine is in the bundle, yet the seal did not change"
n=0 # the open tabs are saved with a delay
until [ "$(grep -oE "\"url\": ?\"$bad_url\"" "$tmp/home/.config/cozzle/session.json" | wc -l)" -eq 3 ]; do
  n=$((n + 1))
  [ $n -le 60 ] || fail "the open tabs are not saved"
  sleep 1
done
stop

fresh_app # what the updater does: the bundle is replaced, the engine is gone
[ ! -e "$framework" ] || fail "the updated app has an engine"
start
tab_is chromium "Chromium tabs after an update of cozzle"
restored=$(bad_tabs)
[ "$(echo "$restored" | wc -l)" -eq 3 ] || fail "the tabs with the bad certificate did not come back: $restored"
for tab in $restored; do
  if opened=$(b reload --tab "$tab" 2>&1); then fail "a restored tab opens the bad certificate: $opened"; fi
  stays_refused "a bad certificate is refused in a restored tab" "$tab"
done
stop

printf x >> "$framework/Resources/Info.plist"
start "$tmp/ws"
tab_is chromium "a changed engine in the app is replaced from the checked copy"
stop

version=$(ls "$store")
printf x >> "$framework/Resources/icudtl.dat"
printf x >> "$store/$version/Chromium Embedded Framework.framework/Resources/icudtl.dat"
start "$tmp/ws"
expect "chromium failed" "both copies changed"
[ ! -e "$framework" ] || fail "a changed engine stays in the app"
tab_is system "a changed engine is never loaded"
stop
choose system
start "$tmp/ws"
expect "system installed" "turned off"
[ ! -e "$framework" ] || fail "the engine is still in the app"
tab_is system "the system web view again after turning Chromium off"
stop
sealed || fail "the app's signature is not intact after turning Chromium off"
echo "ok the app's signature is intact again"
