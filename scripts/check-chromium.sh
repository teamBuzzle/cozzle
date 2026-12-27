#!/bin/sh
# Runs the same `cozzle browser` commands in a tab of the system web view and in a Chromium tab, and
# prints where the answers differ (macOS, no screen capture). Build the app with the engine first
# (scripts/chromium-runtime.sh).
#
#   scripts/check-chromium.sh <cozzle.app> [results-folder]
#     Starts the app twice in the background with a temp HOME, once per engine, on a site served on
#     127.0.0.1 (tests/fixtures/engines). Fails when a Chromium helper process outlives its app.
#     Then starts it once more without cozzle's passkey script: the engine must refuse passkeys by itself.
#     CHECK_HOLD=<seconds> keeps each app open after the commands, to look at it from outside.
#     Stops only what it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
[ $# -ge 1 ] || { echo "usage: $0 <cozzle.app> [results-folder]" >&2; exit 2; }
app=$(cd "$1" && pwd)
tmp=$(mktemp -d)
# Checks that the app has a name of its own, and removes what it leaves in the real home.
CHECK_CHROMIUM=$app
. "$root/scripts/check-lib.sh"
bin=$app/Contents/MacOS
"$tmp/check-store" "$bin/cozzle" > /dev/null || exit 1
results=${2:-$tmp/results}
mkdir -p "$tmp/ws" "$results"
check_settings '{"systemNotifications": false, "language": "en"}'
free_port() { python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
port=$(free_port)
other=$(free_port)
python3 "$root/tests/fixtures/engines/server.py" "$port" "$other" &
server=$!
# A child of this shell, so check_cleanup's trap is extended to stop it too.
python3 "$root/tests/fixtures/engines/server.py" "$other" "$port" &
other_server=$!
trap 'kill "$other_server" 2>/dev/null || true; check_cleanup' EXIT
site="http://127.0.0.1:$port"
cat > "$tmp/zdot/.zshrc" <<RC
if [ -n "\${COZZLE_ADDR:-}" ] && mkdir "$tmp/lock" 2>/dev/null; then
  for v in COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI; do print -r -- "export \$v=\${(q)\${(P)v}}"; done > "$tmp/env.tmp"
  mv "$tmp/env.tmp" "$tmp/env"
fi
RC

b() { "$app_cli" browser "$@"; }
# One row: name, exit code, and the answer on one line. A command that fails ends the script; `refused`
# is for the ones that must fail.
answer_row() { # wanted exit (0 or 1) name command...
  wanted=$1 name=$2
  shift 2
  answer=$(b "$@" 2>&1) && code=0 || code=$?
  answer=$(printf '%s' "$answer" | tr '\n\t' '  ' | cut -c1-600)
  printf '%s\t%s\t%s\n' "$name" "$code" "$answer" >> "$out/rows.tsv"
  [ "$code" = "$wanted" ] || { echo "check-chromium: '$name' ended with $code: $answer" >&2; tail -20 "$out/app.log" >&2; exit 1; }
}
row() { name=$1; shift; answer_row 0 "$name" "$@" --tab "$tab"; }
refused() { name=$1; shift; answer_row 1 "$name" "$@" --tab "$tab"; }

passkey_pages() { # page...
  for page in "$@"; do
    row "$page" open "http://localhost:$port/$page"
    row "$page-wait" wait '#done'
    row "$page-answers" eval 'window.answers'
    case $answer in
      *no\ answer* | *late* | *allowed* | *gated* | *read* | *Error*)
        echo "check-chromium: a passkey request was not refused everywhere: $answer" >&2; exit 1 ;;
      *refused*) ;;
      *) echo "check-chromium: no answers from the passkey page: $answer" >&2; exit 1 ;;
    esac
  done
}

# A page that forges what the page script answers: none of its words may stand outside a mark.
hostile_page() {
  row hostile open "$site/hostile"
  row hostile-left eval 'window.mode="left",0'
  row hostile-markdown markdown
  marked
  row hostile-error eval 'window.mode="error",0'
  for op in "markdown" "find x" "extract meta" "changes"; do
    # shellcheck disable=SC2086 # Two words for some.
    refused "hostile-$op" $op
    marked
  done
  row hostile-dialog eval 'window.mode="dialog",0'
  refused hostile-forged-dialog find x
  marked
  row hostile-huge eval 'window.mode="huge",0'
  size=$(b find x --tab "$tab" 2>&1 | wc -c)
  [ "$size" -lt 400000 ] || { echo "check-chromium: a page made an answer of $size bytes" >&2; exit 1; }
  row hostile-off eval 'window.mode="",0'
  # Every command first asks the page a question, whose answer it can forge too.
  row hostile-check eval 'window.mode="check",0'
  for op in text snapshot console; do
    row "hostile-check-$op" "$op"
    case $answer in *untrusted*) ;; *FORGED*) echo "check-chromium: forged words without a mark: $answer" >&2; exit 1 ;; esac
  done
  row hostile-gone open "$site/"
}
# `answer` holds the page's words only between the tags.
marked() {
  case $answer in
    *"</untrusted_content>"*FORGED*) echo "check-chromium: page words outside the mark: $answer" >&2; exit 1 ;;
  esac
}

# The tab of `browser read` can hold a page with the user's sign-ins, so it goes when the command is killed.
tab_count() { b tabs | sed -n '1s/^\[\([0-9]*\)\].*/\1/p'; }
wait_tabs() { # -gt|-eq count
  n=0
  until [ "$(tab_count)" "$1" "$2" ]; do
    n=$((n + 1))
    [ $n -le 100 ] || { echo "check-chromium: $(tab_count) tabs, wanted $1 $2" >&2; b tabs >&2; exit 1; }
    sleep 0.2
  done
}
read_stopped() {
  before=$(tab_count)
  "$app_cli" browser read "$site/slow" "$site/slow?2" "$site/slow?3" "$site/slow?4" > /dev/null 2>&1 &
  reader=$!
  wait_tabs -gt "$before"
  kill -9 "$reader"
  wait "$reader" 2>/dev/null || true
  wait_tabs -eq "$before"
  # Closed by somebody else: no other tab may take its place.
  "$app_cli" browser read "$site/slow" "$site/slow?2" "$site/slow?3" > "$tmp/read.txt" 2>&1 &
  reader=$!
  wait_tabs -gt "$before"
  "$app_cli" tab close "$(b tabs | sed -n 's/^  \([0-9]*\),.*/\1/p' | sort -n | tail -1)" > /dev/null
  wait "$reader" 2>/dev/null || true
  grep -q 'was closed' "$tmp/read.txt" || { echo "check-chromium: read went on without its tab" >&2; cat "$tmp/read.txt" >&2; exit 1; }
  wait_tabs -eq "$before"
  answer_row 0 read read "$site/second" "$site/missing" --main
  wait_tabs -eq "$before"
}

commands() {
  row open open "$site/"
  row info info
  row title eval 'document.title'
  row runtime-world eval 'typeof window.__cozzle'
  row private-hidden eval '[typeof window.cozzle, typeof window.cozzleLogin, typeof window.cozzlePage, typeof window.ipc].join()'
  row eval-number eval '1+1'
  row eval-object eval '({a:[1,"b"],c:null})'
  row eval-undefined eval 'undefined'
  row eval-nan eval 'NaN'
  row eval-throws eval 'throw new Error("x")'
  row wait-api wait --network-idle
  row snapshot snapshot
  row fill fill '#text' 'hello 안녕'
  row filled-value eval 'document.querySelector("#text").value'
  row type type '#area' 'typed'
  row area-value eval 'document.querySelector("#area").value'
  row press press a '#text'
  row last-key eval 'window.lastKey'
  row click click '#count'
  row clicked eval 'document.querySelector("#count").textContent'
  row select select '#pick' two
  row hover hover '#count'
  row text text '#top'
  row html html '#top'
  row markdown markdown
  row markdown-refs markdown --refs --links list
  row find find 'Second'
  row extract-links extract links
  row extract-meta extract meta
  row changes-first changes
  row changes changes
  row wait-stable wait --stable
  hostile_page
  read_stopped
  row console-summary console --summary
  row console console
  row network network
  row cookies cookies
  row storage storage
  row scroll scroll down
  row scrolled eval 'scrollY > 0'
  row screenshot screenshot
  row shot-element screenshot --selector '#count'
  row shot-full screenshot --full
  row device-mobile device mobile
  row mobile-width eval 'innerWidth'
  row mobile-click click '#count'
  row mobile-clicked eval 'document.querySelector("#count").textContent'
  row shot-mobile screenshot
  row device-fit device fit
  row dialog-next dialog accept
  row confirm eval 'confirm("sure?")'
  row dialogs dialog
  row passkey-frame eval 'addEventListener("message",e=>{window.pk=e.data;document.body.append(Object.assign(document.createElement("i"),{id:"pk",textContent:"frame"}))}),document.getElementById("other").src+="?again",0'
  row passkey-frame-wait wait '#pk'
  row passkey-frame-result eval 'window.pk'
  # The page lets the frame ask. The engine would refuse just like cozzle's gate, so the frame adds "not gated" to its
  # answer when the gate is missing.
  case $answer in
    *passkey:NotAllowedError\"* | *passkey:NotAllowedError) ;;
    *) echo "check-chromium: cozzle's gate did not refuse a passkey request in a frame of another site at once: $answer" >&2; exit 1 ;;
  esac
  row passkey-top eval 'navigator.credentials.get({publicKey:{challenge:new Uint8Array(16)}}).then(()=>"allowed",e=>e.name).then(r=>{window.pt=r;document.body.append(Object.assign(document.createElement("i"),{id:"pt",textContent:"top"}))}),0'
  row passkey-top-wait wait '#pt'
  row passkey-top-result eval 'window.pt'
  passkey_pages passkeys 'passkeys?named' 'passkeys?window'
  row passkeys-back open "$site/"
  row popup click '#popup'
  sleep 1
  answer_row 0 tabs tabs
  row download click '#file'
  sleep 1
  answer_row 0 downloads downloads
  row next click '#next'
  row wait-second wait 'text:Second page'
  row back back
  row forward forward
  row reload reload
  row open-slow open "$site/slow"
  refused open-refused open "http://127.0.0.1:1/"
  row after-refused eval 'location.pathname'
  row open-404 open "$site/missing"
  row web-to-internal eval 'location.href="chrome://version",0'
  sleep 1
  row web-to-internal-after eval 'location.protocol'
  row file-open open "file://$tmp/pages/in/page.html"
  row file-inside eval 'document.querySelector("#a").naturalWidth'
  row file-outside eval 'document.querySelector("#b").naturalWidth'
  row file-escape eval "location.href='file://$tmp/pages/out/page.html',0"
  sleep 1
  row file-escaped eval 'document.title'
  row web-again open "$site/second"
  row web-to-file eval "location.href='file://$tmp/pages/in/page.html',0"
  sleep 1
  row web-to-file-after eval 'location.protocol'
  answer_row 0 session open "$site/" --session qa
  answer_row 0 session-cookie eval 'document.cookie' --session qa
}

# Local pages in a folder of their own, each with one image inside and one outside it.
mkdir -p "$tmp/pages/in" "$tmp/pages/out"
pixel='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
for d in in out; do
  printf '%s' "$pixel" | base64 -D > "$tmp/pages/$d/i.png"
done
echo '<title>in</title><img id=a src=i.png><img id=b src=../out/i.png>' > "$tmp/pages/in/page.html"
echo '<title>out</title>' > "$tmp/pages/out/page.html"

run() { # name commands...
  engine=$1
  shift
  out=$results/$engine
  # A helper shell of the new app would write the last app's address first.
  unset COZZLE_ADDR COZZLE_TOKEN COZZLE_TAB COZZLE_TAB_KEY COZZLE_CLI
  rm -rf "$out" "$tmp/lock" "$tmp/env"
  mkdir -p "$out" "$tmp/run"
  : > "$tmp/input"
  [ "$engine" = system ] && chromium=0 || chromium=1
  HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run COZZLE_CHROMIUM=$chromium COZZLE_TEST_INPUT=$tmp/input "$bin/cozzle" "$tmp/ws" > "$out/app.log" 2>&1 &
  pid=$!
  n=0
  until [ -s "$tmp/env" ]; do
    kill -0 "$pid" 2>/dev/null || { echo "check-chromium: the app ended while starting" >&2; tail -20 "$out/app.log" >&2; exit 1; }
    n=$((n + 1))
    [ $n -le 90 ] || { echo "check-chromium: the app did not start" >&2; tail -20 "$out/app.log" >&2; exit 1; }
    sleep 1
  done
  . "$tmp/env"
  : > "$out/rows.tsv"
  first=$(b open "$site/second" --new 2>&1) || { echo "check-chromium: no $engine tab: $first" >&2; exit 1; }
  tab=$(printf '%s\n' "$first" | sed -n 's/^tab: //p' | head -1)
  "$@"
  ps -axo pid,ppid,rss,command | awk -v p="$pid" '$1 == p || $2 == p' | cut -c1-200 > "$out/processes.txt"
  [ -z "${CHECK_HOLD:-}" ] || { echo "holding pid $pid"; sleep "$CHECK_HOLD"; }
  # Quits like a user, with pages open: the engine must shut down cleanly.
  echo 'key cmd-q' >> "$tmp/input"
  n=0
  while ps -o stat= -p "$pid" | grep -qv Z; do
    n=$((n + 1))
    [ $n -le 20 ] || { echo "check-chromium: the $engine app did not quit" >&2; exit 1; }
    sleep 1
  done
  wait "$pid" && code=0 || code=$?
  [ $code = 0 ] || { echo "check-chromium: the $engine app ended with $code" >&2; tail -20 "$out/app.log" >&2; exit 1; }
  echo "$engine: quit after ${n}s"
  for h in $(host); do kill "$h" 2>/dev/null || true; done
  sleep 1
  ps -axo pid,command | grep -F "$app/Contents/Frameworks" | grep -v grep > "$out/left.txt" || true
}
run system commands
run chromium commands
export COZZLE_TEST_NO_PASSKEY_GATE=1
run chromium-alone passkey_pages 'passkeys?engine' 'passkeys?window&engine'

python3 - "$results" "$tmp" <<'PY'
import re, sys
results, tmp = sys.argv[1:]
def rows(engine):
    with open(f"{results}/{engine}/rows.tsv", encoding="utf-8") as f:
        parts = (line.rstrip("\n").split("\t") for line in f)
        return {p[0]: (p[1], p[2]) for p in parts if len(p) == 3}
def plain(text):
    text = re.sub(r"/[^\s\"]+\.png", "PNG", text.replace(tmp, "TMP"))
    return re.sub(r"\d+(\.\d+)? ?ms|\d{10,}", "N", text)
system, chromium = rows("system"), rows("chromium")
for name, left in system.items():
    right = chromium.get(name, ("-", "no answer"))
    same = left[0] == right[0] and plain(left[1]) == plain(right[1])
    print(("same " if same else "DIFF ") + name)
    if not same:
        print(f"     system   [{left[0]}] {plain(left[1])[:400]}")
        print(f"     chromium [{right[0]}] {plain(right[1])[:400]}")
PY
cat "$results/chromium/left.txt" "$results/chromium-alone/left.txt" > "$tmp/left.txt"
[ ! -s "$tmp/left.txt" ] || { echo "check-chromium: helpers left:" >&2; cat "$tmp/left.txt" >&2; exit 1; }
