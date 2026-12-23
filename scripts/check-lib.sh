# scripts/check-*.sh가 함께 쓰는 정리. `tmp=$(mktemp -d)` 바로 뒤에 `. "$root/scripts/check-lib.sh"`로 읽는다.
# 띄운 앱(`pid`), 웹 서버(`server`, 여럿이면 빈칸으로 나눔), 터미널 호스트를 스크립트가 끝나거나 실패·중단돼도 끄고 `tmp`를 지운다.
# 터미널 호스트는 앱의 자식으로 남지 않으므로(앱이 끝나면 부모가 1이 된다), 이 시험의 XDG_RUNTIME_DIR(`$tmp/run`)에
# 소켓을 연 프로세스만 찾아 끈다. 사용자가 띄운 cozzle과 그 호스트는 소켓 자리가 달라 걸리지 않는다.

# 이 시험의 `$tmp/run` 아래 유닉스 소켓을 쥔 프로세스.
host() { lsof -U -F pn 2>/dev/null | awk -v s="$tmp/run/" '/^p/ { p = substr($0, 2) } /^n/ && index($0, s) { print p }' | sort -u; }

check_cleanup() {
  trap - EXIT HUP INT TERM
  if [ -n "${pid-}" ]; then
    pkill -P "$pid" 2>/dev/null || true
    kill "$pid" 2>/dev/null || true
  fi
  if [ -n "${server-}" ]; then kill $server 2>/dev/null || true; fi
  for h in $(host); do kill "$h" 2>/dev/null || true; done
  # The stores of this run's own app name (below), never those of another app.
  case ${own_name-} in
    cozzle-test-?* | test.cozzle.?*)
      rm -rf "$real_library/WebKit/$own_name" "$real_library/Caches/$own_name" "$real_library/HTTPStorages/$own_name" \
        "$real_library/HTTPStorages/$own_name.binarycookies" "$real_library/Preferences/$own_name.plist"
      ;;
  esac
  # The app may still write its last files.
  rm -rf "$tmp" 2>/dev/null || { sleep 2; rm -rf "$tmp"; } || true
}
# Isolation for the app under test. On macOS a terminal normally starts through `/usr/bin/login`, which
# resets HOME to the real home, so a test terminal would read the real ~/.zshrc and PATH and could start
# the user's real `claude`. An explicit `terminalShell` skips that wrapper (so does a debug build with
# COZZLE_TEST_INPUT), ZDOTDIR and HISTFILE stay in `$tmp`, and PATH starts with stubs for `claude` and
# `codex`, then only system folders, then links to the few tools the check scripts call.
bin=${CARGO_TARGET_DIR:-$root/target}/debug
# CHECK_CHROMIUM=<cozzle.app>: use this app bundle and open its browser tabs in Chromium
# (scripts/chromium-runtime.sh puts the engine in).
[ -z "${CHECK_CHROMIUM:-}" ] || bin=$(cd "$CHECK_CHROMIUM" && pwd)/Contents/MacOS
# On macOS WebKit keeps cookies and site data in the real home, whatever HOME says, in a folder named after
# the bundle id, or after the program when there is no bundle. So the app under test needs a name of its own:
# with the user's bundle id a test would change or delete what the user's app keeps.
# `check-store <program>` prints that name, and fails for every name that is not a test's.
real_library=$HOME/Library
cat > "$tmp/check-store" <<'STORE'
#!/bin/sh
[ "$(uname -s)" = Darwin ] || exit 0
plist=$(dirname "$1")/../Info.plist
if [ -f "$plist" ]; then
  name=$(plutil -extract CFBundleIdentifier raw "$plist") || name=
else
  name=$(basename "$1")
fi
case $name in
  */*) echo "check-store: $name is no app name" >&2; exit 1 ;;
  cozzle-test-?* | test.cozzle.?*) printf '%s\n' "$name" ;;
  *)
    echo "check-store: $1 would use the real site data in ~/Library/WebKit/$name. Build the bundle with COZZLE_BUNDLE_ID=test.cozzle.<name>" >&2
    exit 1
    ;;
esac
STORE
chmod +x "$tmp/check-store"
if [ -n "${CHECK_CHROMIUM:-}" ]; then
  own_name=$("$tmp/check-store" "$bin/cozzle") || exit 1
elif [ "$(uname -s)" = Darwin ]; then
  [ -x "$bin/cozzle" ] || { echo "check-lib: build cozzle before reading this file" >&2; rm -rf "$tmp"; exit 1; }
  # -c clones, so this takes no time and no space.
  own_name=cozzle-test-$(basename "$tmp" | tr -cd 'A-Za-z0-9')
  mkdir "$tmp/bin"
  cp -c "$bin/cozzle" "$tmp/bin/$own_name"
  cp -c "$bin/cozzle-cli" "$tmp/bin/cozzle-cli"
  printf '#!/bin/sh\nexec "%s" "$@"\n' "$tmp/bin/$own_name" > "$tmp/bin/cozzle"
  chmod +x "$tmp/bin/cozzle"
  bin=$tmp/bin
fi
mkdir -p "$tmp/stub" "$tmp/tools" "$tmp/zdot" "$tmp/home/.config/cozzle"
# Every agent CLI cozzle knows (src/agent_cli.rs) is a stub, so a test never starts a real one.
for agent in claude codex gemini opencode cursor-agent agent amp aider copilot qwen goose crush kiro-cli kiro; do
  printf '#!/bin/sh\necho "blocked in test" >&2\nexit 97\n' > "$tmp/stub/$agent"
  chmod +x "$tmp/stub/$agent"
done
for tool in jq python3 lsof; do
  found=$(command -v "$tool" 2>/dev/null) || continue
  case $found in
    /usr/bin/* | /bin/* | /usr/sbin/* | /sbin/*) ;;
    *) ln -s "$found" "$tmp/tools/$tool" ;;
  esac
done
# Run from a cozzle terminal, this shell holds that app's COZZLE_ADDR and COZZLE_TOKEN, and an app keeps
# variables it finds set. Without this the test's `cozzle` commands would drive the user's real app.
for v in $(env | sed -n 's/^\(COZZLE_[A-Z_]*\)=.*/\1/p'); do unset "$v"; done
[ -z "${CHECK_CHROMIUM:-}" ] || export COZZLE_CHROMIUM=1
# Without it cozzle brings its window to the front and takes the user's keyboard (src/main.rs). Only debug builds read it.
export COZZLE_TEST_INPUT="$tmp/input"
export PATH="$tmp/stub:/usr/bin:/bin:/usr/sbin:/sbin:$tmp/tools"
# Stub `cozzle-cli agent-hook` calls run with the real HOME: keep their state files in the test's.
export XDG_STATE_HOME="$tmp/home/.local/state"
# On Linux the web view's site data goes here before HOME, so an inherited value would be the user's own.
export XDG_DATA_HOME="$tmp/home/.local/share"
# When its app has ended, `cozzle-cli` looks for another running app below this folder. Without this it
# finds the user's real app, and the rest of the test drives that one.
export XDG_RUNTIME_DIR="$tmp/run"
export ZDOTDIR="$tmp/zdot" HISTFILE="$tmp/zsh_history" SHELL=/bin/zsh

# check_settings '<json object>': writes the isolated user settings, always with the explicit shell.
check_settings() {
  printf '%s' "$1" | python3 -c 'import json, sys
s = json.load(sys.stdin)
s["terminalShell"] = "/bin/zsh"
print(json.dumps(s))' > "$tmp/home/.config/cozzle/settings.json"
}
check_settings '{}'

# $app_cli: the only way a script may send commands to the app. It runs `cozzle-cli` only when the address
# and the secret token it would use are the ones a live app wrote into this test's own runtime folder.
# Otherwise it sends nothing and ends the whole script, also from a subshell or behind `|| true`.
app_cli=$tmp/app-cli
cat > "$app_cli" <<CLI
#!/bin/sh
tmp='$tmp' script=$$ cli=\${COZZLE_CLI:-'$bin/cozzle-cli'}
CLI
cat >> "$app_cli" <<'CLI'
refuse() {
  echo "app-cli: $1; nothing was sent" >&2
  kill -TERM "$script" 2>/dev/null
  exit 99
}
export XDG_RUNTIME_DIR="$tmp/run"
[ -n "${COZZLE_ADDR:-}" ] && [ -n "${COZZLE_TOKEN:-}" ] || refuse "no test app address"
target=
for file in "$tmp"/run/cozzle/app-*.json; do
  [ -f "$file" ] || continue
  [ "$(jq -r '.addr + " " + .token' "$file")" = "$COZZLE_ADDR $COZZLE_TOKEN" ] && target=$(jq -r .pid "$file")
done
[ -n "$target" ] || refuse "the address is not this test's app"
# An ended app stays a zombie until the script waits for it, so `kill -0` is not enough.
case $(ps -o stat= -p "$target" 2>/dev/null) in
  '' | *Z*) refuse "the test app has ended" ;;
esac
# Also for a script that started another app than the one checked above.
[ "$(uname -s)" != Darwin ] || "$tmp/check-store" "$(ps -o comm= -p "$target")" > /dev/null || refuse "the app uses real site data"
export COZZLE_PID="$target"
exec "$cli" "$@"
CLI
chmod +x "$app_cli"

trap check_cleanup EXIT
# 신호로 끝나도 EXIT 정리가 돌도록 exit로 바꾼다.
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
