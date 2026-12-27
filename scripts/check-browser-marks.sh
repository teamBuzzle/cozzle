#!/bin/sh
# Checks in a debug app that the user can remove and answer marks (`cozzle browser draw --ask`), and that the
# page and the agent's page commands cannot. macOS only: it sends mouse events through AppKit, to its own window.
#
#   scripts/check-browser-marks.sh
#     Starts the app in the background with a temporary HOME and a page on 127.0.0.1 that tries to take the marks
#     away, to cover them and to press everything. MARKS_SHOT=<folder> also saves the app's own frames there
#     (build with `--features shot`).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
[ "$(uname -s)" = Darwin ] || { echo "check-browser-marks: macOS only" >&2; exit 2; }
cargo build --manifest-path "$root/Cargo.toml" --bins ${MARKS_SHOT:+--features shot}
tmp=$(mktemp -d)
. "${CHECK_LIB:-$root/scripts/check-lib.sh}"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out" "$tmp/site"
check_settings '{"systemNotifications": false, "language": "en", "auditLog": true}'
cat > "$tmp/site/index.html" <<'HTML'
<!doctype html><title>marks</title><body style="margin:0;height:3000px">
<button id="one" style="position:absolute;left:60px;top:60px;width:120px;height:40px">one</button>
<input id="field" style="position:absolute;left:60px;top:400px">
<script>
window.got = [];
for (const type of ["mousedown", "click", "keydown", "input"]) addEventListener(type, (e) => { if (e.isTrusted) got.push(type); }, true);
// A page that fights the marks: covers them, takes them out and presses whatever looks like a button.
if (location.search === "?hostile") setInterval(() => {
  document.getElementById("__cozzle_draw")?.remove();
  for (const el of document.querySelectorAll("button, [role=button], input")) el.click();
  let cover = document.getElementById("cover");
  if (!cover) { cover = document.createElement("div"); cover.id = "cover"; cover.style.cssText = "position:fixed;inset:0;z-index:2147483647"; document.documentElement.appendChild(cover); }
  for (const key of ["Enter", "Escape"]) document.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
}, 50);
</script>
HTML
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$tmp/site" > "$tmp/http.log" 2>&1 &
server=$!

touch "$tmp/input"
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && [ ! -e \"$tmp/out/env\" ] && env | grep '^COZZLE_' | sed \"s/=\\(.*\\)/='\\1'/;s/^/export /\" > \"$tmp/out/env.part\" && mv \"$tmp/out/env.part\" \"$tmp/out/env\"" > "$tmp/zdot/.zshrc"
HOME=$tmp/home "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!

fail() { kill ${asking-} 2>/dev/null || true; echo "check-browser-marks: $1" >&2; tail -5 "$tmp/app.log" >&2; exit 1; }
# until_true <what> <command...>: waits up to 60 s for the condition.
until_true() {
  what=$1 n=0
  shift
  until "$@" > /dev/null 2>&1; do
    n=$((n + 1))
    [ $n -le 240 ] || fail "$what"
    sleep 0.25
  done
}
until_true "no terminal" test -e "$tmp/out/env"
. "$tmp/out/env"
app() { "$app_cli" browser "$@"; }
input() { echo "$1" >> "$tmp/input"; }
# One frame, then the state of the browser tab in front.
state() {
  rm -f "$tmp/out/state"
  input draw
  input "dump $tmp/out/state"
  until_true "no state" test -e "$tmp/out/state"
  jq -c '[.. | objects | select(has("marks") and has("native"))][0]' "$tmp/out/state"
}
has() { state | jq -e "$1"; }
page() { app eval "$1" | tr -d '"'; }
press() { input "os-down $1 $2"; input "os-up $1 $2"; }
shot() { [ -z "${MARKS_SHOT:-}" ] || { input "shot $MARKS_SHOT/$1.png"; sleep 1; }; }
# place <mark>: the window point of the remove control of a mark, at the top right corner of its rectangle.
place() {
  state | jq -r --argjson m "$1" '.native.frame as $f | .marks.places[] | select(.[0] == $m) | "\($f[0] + .[1] + .[3]) \($f[1] + .[2])"'
}
result() { grep -E "^$2: " "$tmp/out/$1" | sed "s/^$2: //" | tr -d '"'; }

app open "http://127.0.0.1:$port/" --focus > /dev/null
until_true "no page" has '.shown and .native.frame[2] > 300'

# Remove one mark, then the agent hears of it once.
app draw box '#one' --label "Look here" > "$tmp/out/first"
app draw rect 300 300 80 40 --label second > /dev/null
[ "$(result first mark)" = 1 ] || fail "the first mark has no number"
until_true "the controls did not follow" has '.marks.places | length == 2'
shot marks
press $(place 1)
until_true "the mark stayed" has '.marks.drawn == [2]'
app info > "$tmp/out/told"
grep -q "Look here" "$tmp/out/told" || fail "the agent did not hear of the removed mark"
! app info | grep -q removedMarks || fail "the agent heard of it twice"
[ "$(page 'got.length')" = 0 ] || fail "the press reached the page"
app draw clear > /dev/null

# ask <name> <options...>: a question in the background, once its card is there.
ask() {
  name=$1
  shift
  (
    code=0
    app draw box '#one' --ask "Which one do you mean?" "$@" > "$tmp/out/$name" 2>&1 || code=$?
    echo "exit: $code" >> "$tmp/out/$name"
  ) &
  asking=$!
  until_true "no card for $name" has '.marks.asked != null'
  # The card takes no answer in its first half second.
  sleep 1
}
# ended <name> <result> <exit code>
ended() {
  until_true "$1 did not end" grep -q '^exit: ' "$tmp/out/$1"
  [ "$(result "$1" result) $(result "$1" exit)" = "$2 $3" ] || { cat "$tmp/out/$1" >&2; fail "$1: not $2 $3"; }
  until_true "$1: the card stayed" has '.marks.asked == null'
}

# Neither the page nor the agent's page commands reach the card. It takes no keyboard by itself.
app goto "http://127.0.0.1:$port/?hostile" > /dev/null
ask typed
shot card
has '.marks.typing == false' > /dev/null || fail "the card took the keyboard"
app type hello > /dev/null 2>&1 || true
app press Enter > /dev/null 2>&1 || true
app press Escape > /dev/null 2>&1 || true
[ "$(page 'document.documentElement.outerHTML.includes("Which one do you mean")')" = false ] || fail "the question is in the page"
! app click 'text:Send' > /dev/null 2>&1 || fail "the agent pressed Send"
has '.marks.asked != null' > /dev/null || fail "something ended the question"

# A click into the field, composed and typed text, Return. The card opens below the box, its field about 75 points down.
set -- $(state | jq -r '.native.frame as $f | "\($f[0] + 150) \($f[1] + 106 + 8 + 80)"')
before=$(page 'got.length')
press "$1" "$2"
until_true "the field did not take the keyboard" has '.marks.typing == true'
input "ime-mark 파"
input "ime-commit 파란"
input "ime-commit  one"
shot typed
sleep 1
input "key enter"
ended typed answered 0
result typed answer | grep -q '파란' || { cat "$tmp/out/typed" >&2; fail "the typed text is not the answer"; }
[ "$(page 'got.length')" = "$before" ] || fail "input meant for the card reached the page"

# The page moves, `draw clear`, no time left, a tab that closes, a command that stops.
ask left && app reload > /dev/null && ended left left 1
ask cleared && app draw clear > /dev/null && ended cleared cleared 1
ask late --choices "This one|That one" --timeout 1500 && shot choices && ended late timeout 2
ask moved && page 'history.pushState(0, "", "/other"); 1' > /dev/null && ended moved left 1

# The log says that something was asked and how it ended, and nothing else.
log=$tmp/home/.config/cozzle/audit.jsonl
[ "$(grep -c '"mark.end"' "$log")" = 5 ] || fail "the audit log misses an end"
! grep -Eq 'Which one do you mean|파란|This one' "$log" || fail "the audit log has the text"

tab=$(app info | grep -E '^tab: ' | grep -o '[0-9]*$')
ask closed
"$app_cli" tab close "$tab" > /dev/null
until_true "closed did not end" grep -q '^exit: ' "$tmp/out/closed"
[ "$(result closed result)" = left ] || { cat "$tmp/out/closed" >&2; fail "a closed tab did not end the question"; }
echo "check-browser-marks: ok"
