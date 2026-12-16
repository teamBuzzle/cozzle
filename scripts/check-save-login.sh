#!/bin/sh
# Checks in a debug app that a sign-up by hand offers to save the login, and that the saved login then
# fills the site's sign-in page (macOS, no screen capture).
#
#   scripts/check-save-login.sh
#     Builds debug and starts it in the background with a temp HOME. The pages are tests/fixtures/signup,
#     shown as https://signup.test without a server. Clicks go to the web view and text through the input
#     method path, both inside the app, so the page sees trusted input. The debug app keeps the secrets
#     in memory (COZZLE_MEMORY_LOGINS) and touches no keychain. Stops only the app it started.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --manifest-path "$root/Cargo.toml" --bins
tmp=$(mktemp -d)
. "$root/scripts/check-lib.sh"
mkdir -p "$tmp/run" "$tmp/ws" "$tmp/out"
check_settings '{"systemNotifications": false, "browser": {"agentLoginConfirm": false}}'
fail() { echo "check-save-login: $1" >&2; exit 1; }

cat > "$tmp/run.sh" <<RUN
cd "$tmp/out"
"$app_cli" browser open about:blank --focus > open.txt 2>&1
touch opened
until [ -e fill ]; do sleep 1; done
"$app_cli" browser login --submit > login.txt 2>&1
touch filled
RUN
echo "[ -n \"\${COZZLE_ADDR:-}\" ] && mkdir \"$tmp/lock\" 2>/dev/null && sh \"$tmp/run.sh\"" > "$tmp/zdot/.zshrc"

touch "$tmp/input"
COZZLE_MEMORY_LOGINS=1 COZZLE_TEST_INPUT=$tmp/input HOME=$tmp/home XDG_RUNTIME_DIR=$tmp/run "$bin/cozzle" "$tmp/ws" > "$tmp/app.log" 2>&1 &
pid=$!
kill -0 "${pid:?}" || fail "the app did not start"

put() { printf '%s\n' "$@" >> "$tmp/input"; }
# The browser tab as JSON: `page` and the tab's `label`.
state() {
  rm -f "$tmp/out/state.json"
  put draw "dump $tmp/out/state.json"
  # Until the file is there and whole.
  until jq -ce '[.. | objects | select(.page? != null)][0]' "$tmp/out/state.json" 2> /dev/null; do sleep 0.2; done
}
# until_state '<jq condition>' '<what>': waits up to 60 s.
until_state() {
  n=0
  until now=$(state) && echo "$now" | jq -e "$1" > /dev/null; do
    n=$((n + 1))
    [ $n -le 60 ] || fail "$2: $now"
    sleep 1
  done
}
wait_file() {
  n=0
  until [ -e "$tmp/out/$1" ]; do
    n=$((n + 1))
    [ $n -le 120 ] || { cat "$tmp/app.log" >&2; fail "no $1"; }
    sleep 1
  done
}
# The password must be nowhere on disk and in no log, but for the echo of the test input itself.
no_password() {
  found=$(grep -rs test-Pass1 "$tmp/home" "$tmp/run" "$tmp/ws" "$tmp/app.log" "$tmp/out" | grep -v "app.log:took [0-9.]* ms: page-click " || true)
  [ -z "$found" ] || fail "the password was written out: $found"
}
click() { put "page-click $*" "wait 200"; }

wait_file opened
put "load-html https://signup.test/join $root/tests/fixtures/signup/signup.html"
until_state '.label == "sign up" and (.page.bounds[2] > 240)' "the sign-up page did not open"
left=$(echo "$now" | jq '.page.bounds[0] + 60')
top=$(echo "$now" | jq '.page.bounds[1] + 12')
at() { echo "$top + $1" | bc; }
type_into() { click "$left" "$(at "$1")" "$2"; }
type_into 20 hong
type_into 60 test-Pass1
type_into 100 test-Pass1
type_into 140 홍길동
click "$left" "$(at 180)"
until_state '.label == "signed up"' "the sign-up was not sent"
until_state '.page.save_offer == "https://signup.test" and .page.save_offer_username == "hong"' "no save bar"
no_password
[ ! -e "$tmp/home/.config/cozzle/logins.json" ] || fail "saved before Save"

# From the left, a click reaches the username field before any button; Enter there saves.
put draw
x=$(echo "$now" | jq '.page.bounds[0] + 20')
y=$(state | jq '.page.bounds[1] - 16')
end=$(echo "$now" | jq '.page.bounds[0] + .page.bounds[2]')
while [ "$(state | jq '.page.save_offer')" != null ]; do
  [ "$(echo "$x < $end" | bc)" = 1 ] || fail "the bar did not save"
  put "down $x $y" "up $x $y" "wait 100" "key enter" "wait 300"
  x=$(echo "$x + 40" | bc)
done
n=0
until jq -e '.[0] | .origin == "https://signup.test" and .username == "hong"' "$tmp/home/.config/cozzle/logins.json" > /dev/null 2>&1; do
  n=$((n + 1))
  [ $n -le 60 ] || fail "nothing was saved"
  sleep 1
done
no_password

put "load-html https://signup.test/login $root/tests/fixtures/signup/login.html"
until_state '.label == "log in"' "the sign-in page did not open"
touch "$tmp/out/fill"
wait_file filled
until_state '.label == "logged in"' "the saved login did not work: $(cat "$tmp/out/login.txt")"
echo "check-save-login: ok"
