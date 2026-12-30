#!/bin/sh
# cozzle.app을 만든다(macOS).
#
#   scripts/bundle-dev.sh [debug|release]
#     cargo로 빌드해 target/<debug|release>/cozzle.app을 만들고 ad-hoc 서명해 연다.
#     번들로 돌아야 알림·권한 창·Dock에 cozzle 이름과 아이콘이 보인다. 실행 파일만 띄우면 macOS가
#     아이콘 없는 실행 파일로 권한을 묻고 운영체제 알림은 띄울 수 없다.
#     With CEF_PATH set (scripts/chromium-runtime.sh sdk) the app gets the optional Chromium engine.
#     COZZLE_BUNDLE_ID=test.cozzle.<name> gives the app its own bundle id, which the check scripts ask for: with
#     the normal id it shares cookies and site data with the installed cozzle.
#     COZZLE_BUNDLE_NO_OPEN=1이면 열지 않는다. COZZLE_BUNDLE_OPEN_ARGS로 open 인자(-g 등)를 더한다.
#
#   scripts/bundle-dev.sh sign <cozzle.app> <identity> [codesign options]
#     Signs every part, from the inside out. Releases without a Developer ID are signed with it too.
#
#   scripts/bundle-dev.sh sign-helpers <cozzle.app> <identity> [codesign options]
#     Signs only the helpers for computer use. Before the app, whose signature covers them.
#
#   scripts/bundle-dev.sh assemble <cozzle.app> <버전> <실행 파일 폴더>...
#     폴더마다 있는 cozzle·cozzle-cli를 (여럿이면 lipo로 합쳐) 번들에 넣는다. 서명은 하지 않는다.
#     릴리스(.github/workflows/release.yml)가 유니버설 번들을 만들 때 쓴다.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
fail() { echo "bundle-dev: $*" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || fail "macOS에서만 번들을 만듭니다"

assemble() {
  app=$1 version=$2
  shift 2
  [ $# -ge 1 ] || fail "실행 파일 폴더가 없습니다"
  rm -rf "$app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  for bin in cozzle cozzle-cli cozzle-computer; do
    if [ $# -eq 1 ]; then
      cp "$1/$bin" "$app/Contents/MacOS/$bin"
    else
      inputs=
      for dir in "$@"; do inputs="$inputs $dir/$bin"; done
      # shellcheck disable=SC2086 # 폴더 경로에 공백이 없는 빌드 경로만 받는다.
      lipo -create -output "$app/Contents/MacOS/$bin" $inputs
    fi
  done
  cp "$root/assets/icon/cozzle.icns" "$app/Contents/Resources/cozzle.icns"
  sed "s/__VERSION__/$version/g" "$root/assets/macos/Info.plist" > "$app/Contents/Info.plist"
  plutil -lint "$app/Contents/Info.plist" >/dev/null
  cp -R "$root"/assets/macos/*.lproj "$app/Contents/Resources/"
  # The helpers for computer use: one program with two identities, because macOS keeps a permission for each
  # (src/computer/mac_identity.rs has the names too). The program moves out of Contents/MacOS, so nobody runs it as a
  # part of cozzle itself.
  helper "$app" "cozzle Computer Use" computer "$version"
  helper "$app" "cozzle Computer Use (No Questions)" computer-bypass "$version"
  rm "$app/Contents/MacOS/cozzle-computer"
}

helper() { # <cozzle.app> <name> <end of the bundle id> <version>
  into="$1/Contents/Helpers/$2.app/Contents"
  mkdir -p "$into/MacOS" "$into/Resources"
  cp "$1/Contents/MacOS/cozzle-computer" "$into/MacOS/cozzle-computer"
  cp "$root/assets/icon/cozzle.icns" "$into/Resources/cozzle.icns"
  bid=$(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist")
  sed -e "s/__VERSION__/$4/g" -e "s/__NAME__/$2/g" -e "s/__ID__/$bid.$3/g" "$root/assets/macos/Computer-Info.plist" > "$into/Info.plist"
  plutil -lint "$into/Info.plist" >/dev/null
}

# Hardened runtime: no other program can put its code into the helpers, which hold the permission.
sign_helpers() { # <cozzle.app> <identity> [codesign options]
  bundle=$1 identity=$2
  shift 2
  for helper in "$bundle/Contents/Helpers/"*.app; do
    [ -d "$helper" ] || fail "no computer use helper in $bundle"
    codesign --force --options runtime --sign "$identity" "$@" "$helper"
  done
}

# Hardened runtime for cozzle itself too, so no other program can load its code into it. The app alone may load a
# library with another signature: the optional Chromium engine, which cozzle checks against its own hash first. The
# helpers of that engine compile page scripts while they run, which the hardened runtime forbids, so they go without.
# cozzle-cli starts agents, so it passes the DYLD_ variables of the user on and stands libraries that they name. The
# runtime still keeps debuggers out while it hands a saved SSH password to ssh. Whoever starts it with a library inside
# gets nothing by its name: the app gives such a password only to a child of the one ssh it started itself
# (src/ssh_auth.rs), and macOS takes those variables away on the way through ssh.
sign() { # <cozzle.app> <identity> [codesign options]
  sign_app=$1 sign_as=$2
  shift 2
  sign_id=$(plutil -extract CFBundleIdentifier raw "$sign_app/Contents/Info.plist")
  for helper in "$sign_app/Contents/Frameworks/"*.app; do
    [ ! -d "$helper" ] || codesign --force --sign "$sign_as" "$@" "$helper"
  done
  sign_helpers "$sign_app" "$sign_as" "$@"
  for_app=$(mktemp) for_cli=$(mktemp)
  cp "$root/assets/macos/cozzle.entitlements" "$for_app"
  /usr/libexec/PlistBuddy -c "Add :com.apple.security.cs.disable-library-validation bool true" "$for_app"
  cp "$for_app" "$for_cli"
  /usr/libexec/PlistBuddy -c "Add :com.apple.security.cs.allow-dyld-environment-variables bool true" "$for_cli"
  # The identifier is the bundle id: macOS ties the permissions the user gave to it, and Notification Center does not
  # take an app whose identifier is a name with a hash.
  codesign --force --options runtime --sign "$sign_as" "$@" --identifier "$sign_id.cli" --entitlements "$for_cli" "$sign_app/Contents/MacOS/cozzle-cli"
  codesign --force --options runtime --sign "$sign_as" "$@" --identifier "$sign_id" --entitlements "$for_app" "$sign_app"
  rm "$for_app" "$for_cli"
  signed=$(codesign -dv "$sign_app" 2>&1)
  printf '%s\n' "$signed" | grep -qx "Identifier=$sign_id" || fail "서명 식별자가 번들 id와 다릅니다"
  printf '%s\n' "$signed" | grep -q 'flags=.*runtime' || fail "$sign_app has no hardened runtime"
}

if [ "${1:-}" = sign ]; then
  shift
  sign "$@"
  exit 0
fi
if [ "${1:-}" = assemble ]; then
  shift
  assemble "$@"
  exit 0
fi
if [ "${1:-}" = sign-helpers ]; then
  shift
  sign_helpers "$@"
  exit 0
fi

profile=${1:-debug}
case $profile in
  debug) flag= ;;
  release) flag=--release ;;
  *) fail "debug 또는 release만 받습니다: $profile" ;;
esac
cd "$root"
# shellcheck disable=SC2086
cargo build $flag --bin cozzle --bin cozzle-cli --bin cozzle-computer ${CEF_PATH:+--features chromium-engine --bin cozzle-chromium-helper}
target=${CARGO_TARGET_DIR:-$root/target}/$profile
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
app=$target/cozzle.app
assemble "$app" "$version" "$target"
if [ -n "${COZZLE_BUNDLE_ID:-}" ]; then
  plutil -replace CFBundleIdentifier -string "$COZZLE_BUNDLE_ID" "$app/Contents/Info.plist"
  for helper in "$app/Contents/Helpers/"*.app; do
    old=$(plutil -extract CFBundleIdentifier raw "$helper/Contents/Info.plist")
    plutil -replace CFBundleIdentifier -string "$COZZLE_BUNDLE_ID.${old##*.}" "$helper/Contents/Info.plist"
  done
fi
if [ -n "${CEF_PATH:-}" ]; then
  scripts/chromium-runtime.sh helpers "$app" "$target/cozzle-chromium-helper"
fi
# 권한 사용 목적(엔타이틀먼트)까지 넣어 ad-hoc 서명한다. 서명이 바뀌면 macOS가 권한을 다시 물을 수 있다.
sign "$app" -
echo "$app"
if [ -z "${COZZLE_BUNDLE_NO_OPEN:-}" ]; then
  # shellcheck disable=SC2086
  open ${COZZLE_BUNDLE_OPEN_ARGS:-} "$app"
fi
