#!/bin/sh
# Checks pop-up windows of the built-in browser in a debug app (macOS, system engine, no screen capture).
#
#   scripts/check-popup.sh [image folder]
#     Serves tests/fixtures/engines on two ports, so that localhost and 127.0.0.1 are two sites, and starts the
#     app in the background with a temp HOME. It checks that:
#     (a) a sign-in pop-up of another site shows over its page, answers it and closes itself
#     (b) pop-ups opened late, blank, by a form and by links have an opener exactly when the page asked for one
#     (c) closing a pop-up tells its page, and opening it as a tab keeps the link
#     (d) a page that opens many is stopped, and told once in Notifications
#     (e) a blanked page never shows the address it had before, the pop-up or the page that opened it
#     (f) request cards stay above a pop-up, and only the pop-up counts as pressed where it covers its page
#     (g) an agent's pop-up leaves the keyboard in the terminal
#     (h) a pop-up of a named session does not see the cookies of the default one
#     (i) a dialog in the pop-up, which stops its page too, is reported with its tab
#     (j) a site where an agent ran a script stays closed to saved logins while a linked page can hold its code
#     With an image folder, the app draws a frame with a pop-up there (web pages stay blank in it).
#     A window in the background gets no real click, so who has the keyboard after one is left to a person.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
[ "$(uname -s)" = Darwin ] || { echo "check-popup: needs macOS" >&2; exit 1; }
command -v jq > /dev/null || { echo "check-popup: jq is needed" >&2; exit 1; }
shots=${1:-}
cargo build --manifest-path "$root/Cargo.toml" --bins ${shots:+--features shot}
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/demo-app" "$tmp/run" "$tmp/out"
[ -z "$shots" ] || mkdir -p "$shots"
check_settings '{"systemNotifications": false, "language": "en", "permissionsIntroSeen": true}'
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
port=$(free_port) other=$(free_port)
python3 "$root/tests/fixtures/engines/server.py" "$port" "$other" > "$tmp/http.log" 2>&1 &
server=$!
python3 "$root/tests/fixtures/engines/server.py" "$other" "$port" > "$tmp/http2.log" 2>&1 &
server="$server $!"
shop=http://127.0.0.1:$port/popup
idp=http://localhost:$other

cat > "$tmp/zdot/.zshrc" <<RC
PROMPT='$ '
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC
: > "$tmp/input"
HOME=$tmp/home COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" "$tmp/demo-app" > "$tmp/app.log" 2>&1 &
pid=$!

fail() { echo "check-popup: $1" >&2; tail -5 "$tmp/app.log" >&2; exit 1; }
ok() { echo "ok   $1"; }
send() { printf '%s\n' "$@" >> "$tmp/input"; }
wait_file() {
  n=0
  until [ -s "$1" ]; do
    n=$((n + 1))
    [ $n -le 120 ] || fail "no $1"
    sleep 0.5
  done
}
cli() { "$app_cli" "$@"; }
dump() {
  rm -f "$tmp/out/state.json"
  send draw "dump $tmp/out/state.json"
  wait_file "$tmp/out/state.json"
  until jq -e . "$tmp/out/state.json" > /dev/null 2>&1; do sleep 0.1; done
}
# until_state '<jq condition>' '<what>': waits up to 60 s. `tab(id)` and `page(id)` name a tab and its page.
defs='def tab(i): first(.tabs[] | select(.id == i)); def page(i): tab(i).page;'
until_state() {
  n=0
  until dump && jq -e "$defs $1" "$tmp/out/state.json" > /dev/null; do
    n=$((n + 1))
    [ $n -le 60 ] || fail "$2: $(jq -c "$defs [.tabs[] | {id, shown, active, focused, page: (.page | {url, panel, native, on_top})}]" "$tmp/out/state.json")"
    sleep 0.5
  done
  ok "$2"
}
# until_js <tab> <script> <answer> <what>
until_js() {
  n=0
  until [ "$(cli browser eval "$2" --tab "$1" 2>&1)" = "$3" ]; do
    n=$((n + 1))
    [ $n -le 60 ] || fail "$4: $(cli browser eval "$2" --tab "$1" 2>&1)"
    sleep 0.5
  done
  ok "$4"
}
# press <tab> <element>: clicks as an agent does and prints the tab of the window that opened.
press() {
  cli browser click "$2" --tab "$1" > "$tmp/out/click.txt" 2>&1 || fail "click $2: $(cat "$tmp/out/click.txt")"
  sed -n '/^popup:/,$s/^  tab: //p' "$tmp/out/click.txt" | head -1
}
popup_of() {
  popup=$(press "$1" "$2")
  [ -n "$popup" ] || fail "$2 opened no window: $(cat "$tmp/out/click.txt")"
}
new_page() { cli browser open "$shop" --new "$@" | sed -n 's/^tab: //p' | head -1; }
gone() { until_state "all(.tabs[]; .id != $1)" "$2"; }

wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
term=$COZZLE_TAB
until_state "tab($term).focused" "the terminal has the keyboard"

# (g), (a)
page=$(new_page --split)
until_state "tab($page).shown and page($page).native != null" "the page shows beside the terminal"
popup_of "$page" "#signin"
until_state "tab($popup).shown and page($popup).panel and page($popup).url == \"$idp/idp\"" "a: the pop-up shows its own address over the page"
until_state "page($page).native.frame as [\$x, \$y, \$w, \$h] | page($popup).native.frame as [\$px, \$py, \$pw, \$ph]
  | \$px >= \$x and \$py - 32 >= \$y and \$px + \$pw <= \$x + \$w and \$py + \$ph <= \$y + \$h" "a: it lies inside the page"
until_state "tab($page).active or tab($term).active" "a: the view stays"
until_state "tab($term).focused and .first_responder == \"GPUIView\"" "g: the keyboard stays in the terminal"
until_state "page($popup).on_top and (page($page).on_top | not)" "f: only the pop-up is on top where it covers the page"
if [ -n "$shots" ]; then
  send draw "shot $shots/popup-frame.png"
  wait_file "$shots/popup-frame.png"
  cli browser screenshot --tab "$page" > "$tmp/out/page-shot.txt"
  cli browser screenshot --tab "$popup" > "$tmp/out/popup-shot.txt"
  cp "$(sed -n 's/^[^\/]*\(\/.*\.png\).*/\1/p' "$tmp/out/page-shot.txt" | head -1)" "$shots/popup-page.png"
  cp "$(sed -n 's/^[^\/]*\(\/.*\.png\).*/\1/p' "$tmp/out/popup-shot.txt" | head -1)" "$shots/popup-popup.png"
  dump
  jq "$defs {window, page: page($page).native.frame, popup: page($popup).native.frame}" "$tmp/out/state.json" > "$shots/popup-frames.json"
fi
cli browser fill "#user" ann --tab "$popup" > /dev/null
cli browser click "#go" --tab "$popup" > "$tmp/out/go.txt" 2>&1 || fail "continue: $(cat "$tmp/out/go.txt")"
grep -q 'closed: true' "$tmp/out/go.txt" && ok "a: the command says that the pop-up closed" || fail "continue answered $(cat "$tmp/out/go.txt")"
gone "$popup" "a: its tab is gone"
until_js "$page" 'document.getElementById("out").textContent' "$idp signed in as ann" "a: the page got the answer"
until_js "$page" 'w.closed' true "a: the page sees that it closed"

# (b), (c)
press "$page" "#two" > /dev/null
until_state "[.tabs[] | select(.page.panel)] | length == 2 and (map(select(.shown)) | length == 1) and (max_by(.id).shown)" "b: of two, the newest shows"
for id in $(jq -r '.tabs[] | select(.page.panel) | .id' "$tmp/out/state.json"); do cli tab close "$id" > /dev/null; done
popup_of "$page" "#late"
until_js "$popup" 'has.textContent' "opener true" "b: opened after a request"
cli tab close "$popup" > /dev/null
until_js "$page" 'w.closed' true "c: the page sees that the tab was closed"
popup_of "$page" "#blank"
until_js "$popup" 'document.getElementById("made").textContent' "made here" "b: a blank one that the page fills in"
until_state "page($popup).url == \"about:blank\"" "e: it shows no made-up address"
cli tab close "$popup" > /dev/null
popup_of "$page" "#post"
until_js "$popup" 'has.textContent' "opener true" "b: the target of a form"
cli tab select "$popup" > /dev/null
until_state "tab($popup).active and (page($popup).panel | not)" "c: opened as a tab"
until_js "$popup" 'String(window.opener !== null)' true "c: the tab keeps its opener"
cli tab close "$popup" > /dev/null
until_state "tab($page).active" "c: closing it shows its page again"
# The 10 windows in 10 seconds of (d) count these too.
page=$(new_page --focus)
popup_of "$page" "#opener"
until_js "$popup" 'has.textContent' "opener true" "b: a link that asks for an opener"
popup_of "$page" "#noopener"
until_js "$popup" 'has.textContent' "opener false" "b: a link that does not"

page=$(cli browser open "$shop?auto" --new --focus | sed -n 's/^tab: //p' | head -1)
until_state "[.tabs[] | select(.page.url // \"\" | test(\"child.(load|popup|timer)$\"))] | length == 3 and all(.[]; .shown == false and .page.panel == false)" "b: windows that a page opens by itself only get a tab"
until_state "tab($page).active" "b: the view stays on the page"

# (d)
page=$(new_page --focus)
press "$page" "#many" > /dev/null
grep -q 'popupBlocked: true' "$tmp/out/click.txt" && ok "d: the command says that some were refused" || fail "many: $(cat "$tmp/out/click.txt")"
until_js "$page" 'got.join()' "true,true,true,true,true,false,false,false" "d: the page gets null after five"
press "$page" "#many" > /dev/null
until_state '[.alerts[] | select(.title | startswith("Too many pop-ups from http://127.0.0.1"))] | length == 1' "d: told once"

# (e)
page=$(new_page --focus)
popup_of "$page" "#signin"
until_state "page($popup).url == \"$idp/idp\"" "e: the pop-up is on the other site"
cli browser eval 'w.location = "about:blank"; 1' --tab "$page" > /dev/null
until_state "page($popup).url == \"about:blank\"" "e: blanked by its page, it drops the address"
cli browser eval 'opener.location = "about:blank"; 1' --tab "$popup" > /dev/null 2>&1 || true
until_state "page($page).url == \"about:blank\" and page($page).address == \"about:blank\"" "e: the page drops its own when the pop-up blanks it"

page=$(new_page --focus)
cli browser eval 'w = open("about:blank#        https://accounts.bank.test", "fake", "width=400,height=300"); 1' --tab "$page" > /dev/null
until_state 'any(.tabs[]; .page.panel and .shown and (.page.url | startswith("about:blank#")) and .page.header == "about:blank")' "e: text after about:blank# is no address"

# (f) Without the right panel the page reaches the corner where cards show.
send "key cmd-alt-b"
page=$(new_page --focus)
cli browser eval 'w = open("/child?big", "big", "width=3000,height=3000"); 1' --tab "$page" > /dev/null
until_state "any(.tabs[]; .page.panel and .shown)" "f: a pop-up as big as its page"
popup=$(jq -r 'first(.tabs[] | select(.page.panel and .shown)) | .id' "$tmp/out/state.json")
printf '%s' '{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"Bash","tool_input":{"command":"cargo test"}}' > "$tmp/ask.json"
( COZZLE_TAB=$term CLAUDE_CODE_ENTRYPOINT=cli "$app_cli" agent-hook < "$tmp/ask.json" > "$tmp/ask.out" 2>&1 ) &
until_state '[.asks.corner[].name] | index("ask-card") != null' "f: a request card is up"
until_state "page($popup).under_overlay and page($page).under_overlay" "f: cozzle's cards and menus lie above both pages"
if [ -n "$shots" ]; then
  send draw "shot $shots/popup-card.png"
  wait_file "$shots/popup-card.png"
fi

# (h)
cli browser eval 'document.cookie = "who=main; path=/"; 1' --tab "$page" > /dev/null
apart=$(new_page --session popup-check --focus)
cli browser eval 'document.cookie = "who=apart; path=/"; 1' --tab "$apart" > /dev/null
popup_of "$apart" "#late"
until_js "$popup" 'String(/who=apart/.test(cookie.textContent) && !/who=main/.test(cookie.textContent))' true "h: the pop-up stays in its session"

# (i) A page that was never drawn counts as hidden, and its dialogs get the default answer.
until_state "page($popup).native.hidden == false" "i: the pop-up is drawn"
cli browser eval 'setTimeout(() => alert("wait"), 0); 1' --tab "$popup" > /dev/null
n=0
until cli browser text --tab "$apart" > "$tmp/out/dialog.txt" 2>&1; grep -q "^tab: $popup" "$tmp/out/dialog.txt"; do
  n=$((n + 1))
  [ $n -le 30 ] || fail "the dialog was not reported: $(cat "$tmp/out/dialog.txt")"
  sleep 0.5
done
ok "i: the page names the tab whose dialog stops it"
cli browser dialog accept --tab "$popup" > /dev/null
until_js "$apart" '1 + 1' 2 "i: it goes on after the answer"

# (j) The pop-up loads again, but the code it left in a frame of its site stays.
page=$(cli browser open "$shop?framed" --new --focus | sed -n 's/^tab: //p' | head -1)
popup_of "$page" "#signin"
until_state "page($popup).url == \"$idp/idp\" and page($popup).near_script == false" "j: a login may be filled at first"
until_state "page($popup).moving == false and page($page).moving == false" "j: loaded pages do not count as moving"
until_js "$popup" '(() => { try { return opener.frames[0].planted = "code" } catch (e) { return String(e) } })()' code "j: a script in the pop-up reaches a frame in its page"
cli browser reload --tab "$popup" > /dev/null
until_state "page($popup).near_script and (page($page).near_script | not)" "j: after a reload the site is still closed, the page's own is not"
until_js "$popup" 'opener.frames[0].planted' code "j: the code is still there"
cli tab close "$popup" > /dev/null
until_js "$page" 'w.closed' true "j: the pop-up is closed"
popup_of "$page" "#signin"
until_state "page($popup).url == \"$idp/idp\" and page($popup).near_script" "j: closed for the next pop-up too"
cli tab close "$popup" > /dev/null
gone "$popup" "j: one page is left"
cli browser reload --tab "$page" > /dev/null
popup_of "$page" "#signin"
until_state "page($popup).url == \"$idp/idp\" and page($popup).near_script == false" "j: open again after the page left was loaded again"
cli tab close "$popup" > /dev/null
gone "$popup" "j: one page is left again"
until_js "$page" '1 + 1' 2 "j: a script in the page left"
cli browser goto "$shop?next" --tab "$page" > /dev/null
until_state "page($page).near_script == false" "j: a new document is clean"
cli browser back --tab "$page" > /dev/null
until_state "page($page).near_script" "j: the old one from the history is not"
cli browser reload --tab "$page" > /dev/null
until_state "page($page).near_script == false" "j: one reload is enough"
echo "check-popup: ok"
