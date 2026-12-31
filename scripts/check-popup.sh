#!/bin/sh
# Checks pop-up windows of the built-in browser in a debug app (macOS and Linux, no screen capture). The `popup_*`
# cases of scripts/check-ssh-windows.py do it on Windows, in CI.
#
#   scripts/check-popup.sh [image folder]
#     On Linux it clicks with the real pointer, so give it a display of its own with a window manager:
#       xvfb-run -a sh -c 'openbox & scripts/check-popup.sh'
#     CI does that (.github/workflows/popups-linux.yml). It needs xdotool and zsh, and leaves (q), (m) and (p) out.
#     CHECK_CHROMIUM=<cozzle.app> checks the tabs of the Chromium engine in this app (scripts/chromium-runtime.sh).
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
#     (k) a plain new tab is told from a window that keeps its opener
#     (l) cozzle's scripts are in the first document of a window, and a blank one gets no passkey
#     (o) a pop-up that a person opens gets the keys, also (p) on the next site, and gives them back to its page
#     (s) one that a page opens a moment after a person's click shows over it too
#     (t) a frame of another site gets nothing from that click
#     (r) the script of cozzle in a pop-up reaches the app
#     (q) the app does not stop when the system calls it while a tab comes or goes
#     (n) a window opened while its page closes leaves no page behind
#     (u) the app goes on when several tabs come at once and go at once
#     (m) the keys go to the pop-up, its page or the terminal, whichever was clicked last, also after the pop-up closed
#     (j) a site where an agent ran a script stays closed to saved logins while a linked page can hold its code
#     With an image folder, the app draws a frame with a pop-up there (web pages stay blank in it).
#     On macOS a window in the background gets no real click, so (m) hands the keyboard over itself, the step AppKit
#     leaves out.
#     It composes no Korean either: (m) sends the text an input method would.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
tools=jq is_mac=
case $(uname -s) in
  Darwin) is_mac=1 ;;
  Linux)
    tools="jq xdotool python3"
    [ -n "${DISPLAY:-}" ] || { echo "check-popup: needs an X display, see the top of this file" >&2; exit 1; }
    # The web view needs X, and the checks need one pixel per point.
    unset WAYLAND_DISPLAY
    export GDK_SCALE=1
    ;;
  *) echo "check-popup: needs macOS or Linux" >&2; exit 1 ;;
esac
for tool in $tools; do
  command -v "$tool" > /dev/null || { echo "check-popup: $tool is needed" >&2; exit 1; }
done
shots=${1:-}
[ -n "${CHECK_CHROMIUM:-}" ] || cargo build --manifest-path "$root/Cargo.toml" --bins ${shots:+--features shot}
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

fail() { echo "check-popup: $1" >&2; tail -20 "$tmp/app.log" >&2; exit 1; }
ok() { echo "ok   $1"; }
send() { printf '%s\n' "$@" >> "$tmp/input"; }
# `dump` calls it inside loops that count with n.
wait_file() {
  waited=0
  until [ -s "$1" ]; do
    waited=$((waited + 1))
    [ $waited -le 120 ] || fail "no $1"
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
# until_state '<jq condition>' '<what>': waits up to 60 s. `tab(id)` and `page(id)` name a tab and its page, and
# `native(id)` where its web view is and whether it is out of view. On Linux gpui tells that; `until_on_top` asks X.
defs='def tab(i): first(.tabs[] | select(.id == i)); def page(i): tab(i).page;'
if [ -n "$is_mac" ]; then
  defs="$defs def native(i): page(i).native;"
else
  defs="$defs def native(i): page(i) | {frame: .bounds, hidden: (.visible | not)};"
fi
until_state() {
  n=0
  until dump && jq -e "$defs $1" "$tmp/out/state.json" > /dev/null; do
    n=$((n + 1))
    if [ $n -gt 60 ]; then
      tabs=$(jq -c '[.tabs[] | {id, shown, active, focused, page: (.page | {url, panel, native, on_top})}]' "$tmp/out/state.json")
      fail "$2: $tabs"
    fi
    sleep 0.5
  done
  ok "$2"
}
# until_js <tab> <script> <answer> <what>
until_js() {
  n=0
  until [ "$(cli browser eval "$2" --tab "$1" 2>/dev/null)" = "$3" ]; do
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
# real_click <x> <y> (Linux): a press and release of the pointer at this point of the window.
real_click() { xdotool mousemove --window "$window" "$1" "$2" sleep 0.2 click 1; }
# is_hit <tab or app> <x> <y> (Linux): whether a click there goes to the page of the tab, or to cozzle's own drawing.
is_hit() {
  dump
  hit=$(python3 "$root/scripts/x-page-at.py" "$window" "$2" "$3")
  [ "$1" != app ] || { [ "$hit" = app ]; return; }
  [ "$hit" != app ] && jq -e "$defs native($1).frame as [\$x, \$y, \$w, \$h] | $hit as [\$hit_w, \$hit_h]
    | (\$w - \$hit_w | fabs) <= 1 and (\$h - \$hit_h | fabs) <= 1" "$tmp/out/state.json" > /dev/null
}
# until_on_top <tab or app> <x> <y> <what> (Linux)
until_on_top() {
  n=0
  until is_hit "$1" "$2" "$3"; do
    n=$((n + 1))
    [ $n -le 60 ] || fail "$4: $hit is there"
    sleep 0.5
  done
  ok "$4"
}

wait_file "$tmp/env"
. "$tmp/env"
unset COZZLE_TERM
term=$COZZLE_TAB
if [ -z "$is_mac" ]; then
  window=$(xdotool search --onlyvisible --name '^cozzle$' | head -1)
  [ -n "$window" ] || fail "the window is not on the display"
fi
until_state "tab($term).focused" "the terminal has the keyboard"

# (g), (a)
page=$(new_page --split)
until_state "tab($page).shown and native($page) != null" "the page shows beside the terminal"
popup_of "$page" "#signin"
until_state "tab($popup).shown and page($popup).panel and page($popup).url == \"$idp/idp\"" "a: the pop-up shows its own address over the page"
until_state "native($page).frame as [\$x, \$y, \$w, \$h] | native($popup).frame as [\$px, \$py, \$pw, \$ph]
  | \$pw > 0 and \$px >= \$x and \$py - 32 >= \$y and \$px + \$pw <= \$x + \$w and \$py + \$ph <= \$y + \$h" "a: it lies inside the page"
until_state "tab($page).active or tab($term).active" "a: the view stays"
until_state "tab($term).focused${is_mac:+ and .first_responder == \"GPUIView\"}" "g: the keyboard stays in the terminal"
if [ -n "$is_mac" ]; then
  until_state "page($popup).on_top and (page($page).on_top | not)" "f: only the pop-up is on top where it covers the page"
else
  until_on_top "$popup" $(jq -r "$defs native($popup).frame | \"\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)\"" "$tmp/out/state.json") \
    "f: the pop-up is on top where it covers the page"
  until_on_top "$page" $(jq -r "$defs native($page).frame | \"\(.[0] + 4 | floor) \(.[1] + .[3] - 4 | floor)\"" "$tmp/out/state.json") \
    "f: beside it the page is"
fi
if [ -n "$shots" ]; then
  send draw "shot $shots/popup-frame.png"
  wait_file "$shots/popup-frame.png"
  cli browser screenshot --tab "$page" > "$tmp/out/page-shot.txt"
  cli browser screenshot --tab "$popup" > "$tmp/out/popup-shot.txt"
  cp "$(sed -n 's/^[^\/]*\(\/.*\.png\).*/\1/p' "$tmp/out/page-shot.txt" | head -1)" "$shots/popup-page.png"
  cp "$(sed -n 's/^[^\/]*\(\/.*\.png\).*/\1/p' "$tmp/out/popup-shot.txt" | head -1)" "$shots/popup-popup.png"
  dump
  jq "$defs {window, page: native($page).frame, popup: native($popup).frame}" "$tmp/out/state.json" > "$shots/popup-frames.json"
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
made=$(cli browser eval 'w = open("about:blank#        https://accounts.bank.test", "fake", "width=400,height=300"); w !== null' --tab "$page")
if [ "$made" = false ]; then # WebKit of macOS 26 writes the # as %23, and cozzle opens no such address.
  ok "e: no window for text after about:blank#"
else
  until_state 'any(.tabs[]; .page.panel and .shown and (.page.url | startswith("about:blank#")) and .page.header == "about:blank")' "e: text after about:blank# is no address"
fi

# (f) Without the right panel the page reaches the corner where cards show.
if [ -n "$is_mac" ]; then
  send "key cmd-alt-b"
else
  send "key ctrl-alt-b"
  cli tab unsplit > /dev/null # In the window in front, a request of a terminal in view shows only there.
fi
page=$(new_page --focus)
cli browser eval 'w = open("/child?big", "big", "width=3000,height=3000"); 1' --tab "$page" > /dev/null
until_state "any(.tabs[]; .page.panel and .shown)" "f: a pop-up as big as its page"
popup=$(jq -r 'first(.tabs[] | select(.page.panel and .shown)) | .id' "$tmp/out/state.json")
printf '%s' '{"hook_event_name":"PermissionRequest","session_id":"s1","tool_name":"Bash","tool_input":{"command":"cargo test"}}' > "$tmp/ask.json"
COZZLE_TAB=$term CLAUDE_CODE_ENTRYPOINT=cli "$app_cli" agent-hook < "$tmp/ask.json" > "$tmp/ask.out" 2>&1 &
asking=$!
until_state '[.asks.corner[].name] | index("ask-card") != null' "f: a request card is up"
if [ -n "$is_mac" ]; then
  until_state "page($popup).under_overlay and page($page).under_overlay" "f: cozzle's cards and menus lie above both pages"
else
  card='first(.asks.corner[] | select(.name == "ask-card")) | [.x + .w / 2, .y + .h / 2 | floor]'
  until_state "($card) as [\$x, \$y] | native($popup).frame | .[0] < \$x and \$x < .[0] + .[2] and .[1] < \$y and \$y < .[1] + .[3]" \
    "f: the card lies over the pop-up"
  until_on_top app $(jq -r "$card | \"\(.[0]) \(.[1])\"" "$tmp/out/state.json") "f: a click on the card goes to the card"
fi
if [ -n "$shots" ]; then
  send draw "shot $shots/popup-card.png"
  wait_file "$shots/popup-card.png"
fi
# On a small screen the card would cover the corner where later checks click.
kill "$asking"
until_state '[.asks.corner[].name] | index("ask-card") == null' "f: the card goes with the command that asked"

# (h)
cli browser eval 'document.cookie = "who=main; path=/"; 1' --tab "$page" > /dev/null
apart=$(new_page --session popup-check --focus)
cli browser eval 'document.cookie = "who=apart; path=/"; 1' --tab "$apart" > /dev/null
popup_of "$apart" "#late"
until_js "$popup" 'String(/who=apart/.test(cookie.textContent) && !/who=main/.test(cookie.textContent))' true "h: the pop-up stays in its session"

# (i) A page that was never drawn counts as hidden, and its dialogs get the default answer.
until_state "native($popup).hidden == false" "i: the pop-up is drawn"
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
if [ -z "${CHECK_CHROMIUM:-}" ]; then # The Chromium engine keeps no old documents.
  cli browser back --tab "$page" > /dev/null
  until_state "page($page).near_script" "j: the old one from the history is not"
  cli browser reload --tab "$page" > /dev/null
  until_state "page($page).near_script == false" "j: one reload is enough"
fi

# (k) What the engine tells about a window decides, not that a page opened it.
page=$(new_page --focus)
until_js "$page" '1 + 1' 2 "k: a script in the page"
popup_of "$page" "#noopener"
until_state "page($popup).url | test(\"child\")" "k: a plain new tab on the same site"
until_state "page($popup).near_script == false" "k: it takes a saved login"
page=$(new_page --focus)
until_js "$page" '1 + 1' 2 "k: a script in the page"
popup_of "$page" "#opener"
until_state "page($popup).near_script" "k: a window with an opener does not"
# One that drops its opener looks like a plain tab, but its page can still send it anywhere.
page=$(new_page --focus)
for how in 'open("/child?disown", "k1", "width=300,height=300")' \
  'open("/child?k2", "k2", "width=300,height=300"); w.opener = null' \
  'open("", "k3", "width=300,height=300"); w.opener = null; w.location = "/child?k3"'; do
  cli browser eval "w = $how; 1" --tab "$page" > /dev/null
done
until_state '[.tabs[] | select(.page.url // "" | test("disown$|k2$|k3$"))] | length == 3 and all(.[]; .page.near_script)' "k: nor do windows that dropped it"

# (l) cozzle's scripts are there before those of the page, also in the first document of a window.
page=$(new_page --focus)
popup_of "$page" "#near"
until_js "$popup" 'typeof document.modelContext' object "l: the page finds the tools of cozzle"
popup_of "$page" "#blank"
until_js "$popup" 'typeof window.__cozzle' object "l: a blank window gets the scripts too"
cli browser eval 'navigator.credentials?.get({publicKey: {challenge: new Uint8Array(16)}}).then(() => window.key = "allowed", e => window.key = e.name) ?? (window.key = "none"); 1' --tab "$popup" > /dev/null
until_js "$popup" '["NotAllowedError", "NotSupportedError", "SecurityError", "none"].includes(window.key)' true "l: it gets no passkey"

# The page loads again while its script opens a window and writes there. The record must not go with the old document.
page=$(new_page --focus)
cli browser eval 'location.reload(); const t = Date.now(); while (Date.now() - t < 500); w = open("", "race", "width=300,height=300"); 1' --tab "$page" > /dev/null 2>&1 || true
until_state "[.tabs[] | select(.id >= $page)] | length == 2 and all(.[]; .page.near_script)" "k: nor after the page loaded again meanwhile"

# (e) again: the address of a page that cannot load never stands over what was written before.
page=$(new_page --focus)
popup_of "$page" "#blank"
until_js "$popup" 'document.getElementById("made").textContent' "made here" "e: a page wrote a blank window"
cli browser eval 'w.location = "http://127.0.0.1:1/bank"; 1' --tab "$page" > /dev/null
sleep 2
dump
header=$(jq -r "$defs page($popup).header" "$tmp/out/state.json")
is_old=$(cli browser eval 'document.getElementById("made") !== null' --tab "$popup" 2>/dev/null)
case "$header $is_old" in
  "about:blank true" | "http://127.0.0.1:1"*" false") ok "e: a failed address does not stand over it ($header)" ;;
  *) fail "header $header, text of the page before: $is_old" ;;
esac

# (n) The tab goes at the moment its page opens a window. Which comes first is up to chance, so it is tried often.
for wait in 0 5 10 20 40 80 160; do
  page=$(new_page --focus)
  cli browser eval "setTimeout(() => open('/child?left', 'left', 'width=300,height=300'), $wait); 1" --tab "$page" > /dev/null
  cli tab close "$page" > /dev/null
done
# The same from a pop-up that opens a window and closes itself.
page=$(new_page --focus)
for how in 1 2 3; do
  popup_of "$page" "#near"
  cli browser eval 'open("/child?orphan", "_blank"); close(); 1' --tab "$popup" > /dev/null 2>&1 || true
  gone "$popup" "n: pop-up $how opened a window and closed itself"
done
if [ -n "${CHECK_CHROMIUM:-}" ]; then
  until_state ".engine_pages == ([.tabs[] | select(.page)] | length)" "n: the engine runs no page without a tab"
fi

# (u) Nobody waits for the first tab before the next ones.
no_layer() { grep -c "no layer was ready" "$tmp/app.log" || true; }
for round in 1 2 3 4 5; do
  if [ -n "${CHECK_CHROMIUM:-}" ]; then
    until_state ".engine_spare_layers >= 10" "u: layers wait for the next tabs, round $round"
    before=$(no_layer)
  fi
  opening=
  for n in 1 2 3; do
    new_page > "$tmp/out/new-$n" &
    opening="$opening $!"
  done
  wait $opening
  tabs=$(cat "$tmp/out/new-1" "$tmp/out/new-2" "$tmp/out/new-3")
  for page in $tabs; do until_js "$page" 'document.title === "Shop"' true "u: tab $page came with others"; done
  closing=
  for page in $tabs; do
    cli tab close "$page" > /dev/null &
    closing="$closing $!"
  done
  wait $closing
  for page in $tabs; do gone "$page" "u: and went with them"; done
  if [ -n "${CHECK_CHROMIUM:-}" ]; then
    [ "$(no_layer)" = "$before" ] && ok "u: each found its layer ready" || fail "u: a layer was made while tabs came"
  fi
done
if [ -n "${CHECK_CHROMIUM:-}" ]; then
  # Plain windows are not limited like pop-ups, so one click can open more of them, and each needs a layer.
  page=$(new_page --focus)
  until_state ".engine_spare_layers >= 10" "u: layers wait for the windows of a page"
  before=$(no_layer)
  plain="[.tabs[] | select(.id > $page and ((.page.url // \"\") | contains(\"plain\"))) | .id]"
  cli browser eval 'for (let i = 0; i < 6; i++) open("/child?plain" + i, "plain" + i); 1' --tab "$page" > /dev/null
  until_state "$plain | length == 6" "u: a page opens six plain windows at once"
  [ "$(no_layer)" = "$before" ] && ok "u: each found its layer ready" || fail "u: a layer was made while windows came"
  for tab in $(jq -r "$plain | .[]" "$tmp/out/state.json"); do cli tab close "$tab" > /dev/null; done
  until_state "$plain | length == 0" "u: and all six close"
  cli tab close "$page" > /dev/null
  gone "$page" "u: so does their page"
fi

# (r) cozzle's own script reaches the app from the first document of a window, here with a press on the page.
press_in() {
  until_state "native($1).hidden == false and native($1).frame[2] > 0 and page($1).focused == false" "r: $2 is drawn"
  at=$(jq -r "$defs native($1).frame | \"\(.[0] + .[2] - 20 | floor) \(.[1] + .[3] - 20 | floor)\"" "$tmp/out/state.json")
  if [ -n "$is_mac" ]; then send "page-click $at"; else real_click $at; fi
  until_state "page($1).focused" "r: a press in $2 reaches the app"
}
cli tab select "$term" > /dev/null
page=$(new_page --split)
press_in "$page" "a tab"
for from in "#near" "#blank" "#signin"; do
  popup_of "$page" "$from"
  press_in "$popup" "a pop-up from $from"
  cli tab close "$popup" > /dev/null
done

# The button that opens a pop-up, in the page of tab $page, as "x y" in the window.
button_spot() {
  spot=$(cli browser eval '(() => { const r = document.getElementById("near").getBoundingClientRect(); return `${r.x + r.width / 2} ${r.y + r.height / 2}` })()' --tab "$page" | tr -d '"')
  sleep 4 # Until then a window counts as opened by the agent that asked for the spot.
  dump
  jq -r --arg spot "$spot" "$defs native($page).frame as [\$x, \$y] | (\$spot | split(\" \") | map(tonumber)) as [\$dx, \$dy] | \"\(\$x + \$dx | floor) \(\$y + \$dy | floor)\"" "$tmp/out/state.json"
}
# A free corner of $page, left of the scroll bar, which some Macs always show.
free_corner() {
  jq -r "$defs native($page).frame | \"\(.[0] + .[2] - 40 | floor) \(.[1] + .[3] - 9 | floor)\"" "$tmp/out/state.json"
}
if [ -z "$is_mac" ]; then
  # (o) without the keys: on Linux they go to a page when it is clicked.
  page=$(new_page --focus)
  until_state "tab($page).shown and native($page).frame[2] > 0" "o: the page is drawn"
  real_click $(button_spot)
  until_state "[.tabs[] | select(.id > $page and .shown and .page.panel)] | length == 1" "o: a real click opens the pop-up over the page"
  popup=$(jq "[.tabs[] | select(.id > $page and .shown)][0].id" "$tmp/out/state.json")
  until_state "native($popup).frame[2] > 0" "o: the pop-up is drawn"
  real_click $(jq -r "$defs native($popup).frame | \"\(.[0] + .[2] - 20 | floor) \(.[1] + .[3] - 20 | floor)\"" "$tmp/out/state.json")
  cli browser eval 'window.keys = ""; addEventListener("keydown", e => keys += e.key); 1' --tab "$popup" > /dev/null
  xdotool key k
  until_js "$popup" keys k "o: after a click in it the pop-up gets the keys"
  echo "check-popup: ok"
  exit 0
fi

# (q) A message from AppKit in the middle of a change to the pages (`app_messages_mac`).
page=$(new_page --focus)
until_state "tab($page).shown and native($page).hidden == false" "q: a page is drawn"
send "leave-notice $(jq -r "$defs native($page).frame | \"\(.[0] + .[2] / 2 | floor) \(.[1] + .[3] / 2 | floor)\"" "$tmp/out/state.json")"
dump
other=$(new_page)
[ -n "$other" ] || fail "q: the app stopped when a tab came"
until_state "page($other) != null" "q: another tab comes meanwhile"
cli tab close "$other" > /dev/null
gone "$other" "q: and goes"
sleep 1
until_js "$page" '1 + 1' 2 "q: the app goes on"

# (m)
printf 'stty -icanon -echo\nexec cat > "%s"\n' "$tmp/out/typed.txt" > "$tmp/typing.sh"
typing=$(cli tab new terminal --name typing --run "sh $tmp/typing.sh" --new --focus | sed -n 's/^tab: //p' | head -1)
wait_there() { n=0; until [ -e "$1" ]; do n=$((n + 1)); [ $n -le 120 ] || fail "no $1"; sleep 0.5; done; }
wait_there "$tmp/out/typed.txt"
# click <tab> <x> <y>: a press at this part of its page, and the keyboard with it.
click() {
  dump
  at=$(jq -r "$defs native($1).frame as [\$x, \$y, \$w, \$h] | \"\(\$x + \$w * $2 | floor) \(\$y + \$h * $3 | floor)\"" "$tmp/out/state.json")
  send "os-down $at" "os-up $at" "page-keyboard $at"
}
until_typed() { # <text> <what>
  n=0
  until tail -c 200 "$tmp/out/typed.txt" | grep -q "$1\$"; do
    n=$((n + 1))
    [ $n -le 60 ] || fail "$2: $(tail -c 200 "$tmp/out/typed.txt")"
    sleep 0.5
  done
  ok "$2"
}
listen='window.keys = ""; addEventListener("keydown", e => keys += e.key); 1'
page=$(new_page --focus)
send "split-tab $typing right"
until_state "tab($page).shown and tab($typing).shown" "m: a page beside a terminal"
popup_of "$page" "#near"
until_state "native($popup).hidden == false" "m: the pop-up is drawn"
for id in "$page" "$popup"; do cli browser eval "$listen" --tab "$id" > /dev/null; done
has_page='.first_responder | . != null and test("WebView|RenderWidgetHostView")'
click "$popup" 0.5 0.9
until_state "$has_page" "m: a click in the pop-up gives a page the keyboard"
send "os-key k 40"
until_js "$popup" keys k "m: the pop-up gets the key"
until_js "$page" 'keys.length' 0 "m: its page does not"
click "$page" 0.01 0.99
until_state "$has_page" "m: a page keeps the keyboard after a click beside the pop-up"
send "os-key j 38"
until_js "$page" keys j "m: the page gets the key"
until_js "$popup" keys k "m: the pop-up does not"
click "$popup" 0.5 0.9
send "os-key k 40"
until_js "$popup" keys kk "m: the pop-up has the keyboard again"
cli tab close "$popup" > /dev/null
gone "$popup" "m: it closes with the keyboard"
cli tab select "$typing" > /dev/null
until_state "tab($typing).focused" "m: the terminal is chosen"
send "os-key s 1"
until_typed s "m: the terminal gets the first key"
send "ime-commit 한글"
until_typed 한글 "m: and the text of an input method"
[ "$(cat "$tmp/out/typed.txt")" = "s한글" ] && ok "m: nothing else, and nothing twice" || fail "typed: $(cat "$tmp/out/typed.txt")"

# (o) A person presses the button: the pop-up takes over the keyboard that its page had.
page=$(new_page --focus)
until_state "tab($page).shown and native($page).hidden == false" "o: the page is drawn"
at=$(button_spot)
beside=$(free_corner)
send "os-down $beside" "os-up $beside" "page-keyboard $beside"
until_state "$has_page" "o: the page has the keyboard"
send "os-down $at" "os-up $at"
until_state "[.tabs[] | select(.id > $page and .shown)] | length == 1" "o: the pop-up opens over it"
popup=$(jq "[.tabs[] | select(.id > $page and .shown)][0].id" "$tmp/out/state.json")
cli browser eval "$listen" --tab "$popup" > /dev/null
cli browser eval "$listen" --tab "$page" > /dev/null
send "os-key k 40"
until_js "$popup" keys k "o: the pop-up gets the key without a click"
until_js "$page" 'keys.length' 0 "o: its page does not"
# (p) Another site can come with another view of the engine.
cli browser goto "$idp/child?moved" --tab "$popup" > /dev/null
until_state "page($popup).url | test(\"moved$\")" "p: the pop-up went to another site"
cli browser eval "$listen" --tab "$popup" > /dev/null
send "os-key j 38"
until_js "$popup" keys j "p: it still gets the keys"
cli browser eval 'setTimeout(close, 100); 1' --tab "$popup" > /dev/null
gone "$popup" "p: it closes itself"
send "os-key k 40"
until_js "$page" keys k "p: its page has the keyboard back"
other=$(new_page)
cli tab close "$other" > /dev/null
gone "$other" "p: another tab closes"
sleep 1
cli browser eval 'keys = ""; 1' --tab "$page" > /dev/null
send "os-key j 38"
until_js "$page" keys j "p: that takes nothing from the page"
# (s) Many sign-ins ask their server first. By then the click is over, and the system engine no longer knows of it.
page=$(new_page --focus)
until_state "tab($page).shown and native($page).hidden == false" "s: the page is drawn"
cli browser eval 'document.getElementById("near").onclick = () => setTimeout(() => open("/child?later", "later", "width=300,height=300"), 1500); 1' --tab "$page" > /dev/null
at=$(button_spot)
beside=$(free_corner)
send "os-down $beside" "os-up $beside" "page-keyboard $beside" "os-down $at" "os-up $at"
until_state "any(.tabs[]; .id > $page and .shown and .page.panel and (.page.url | endswith(\"later\")))" "s: a pop-up that comes later shows over its page"
# (t) The frame hears of the click and opens a window by itself. The click is still there for the page.
page=$(cli browser open "$shop?framed" --new --focus | sed -n 's/^tab: //p' | head -1)
until_state "tab($page).shown and native($page).hidden == false" "t: the page is drawn"
cli browser eval 'document.onmousedown = () => { document.querySelector("iframe").contentWindow.postMessage("open", "*"); setTimeout(() => open("/child?own", "own", "width=300,height=300"), 2500); }; 1' --tab "$page" > /dev/null
at=$(button_spot) # Also waits until the agent's time is over.
beside=$(free_corner)
send "os-down $beside" "os-up $beside" "page-keyboard $beside"
until_state "any(.tabs[]; .id > $page and .page.panel and (.page.url | endswith(\"own\")) and .shown)" "t: the page opens its pop-up over it"
until_state "any(.tabs[]; .id > $page and (.page.url | endswith(\"advert\")) and (.shown | not))" "t: the window of the frame only got a tab"
echo "check-popup: ok"
