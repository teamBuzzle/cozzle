#!/bin/sh
# The optional Chromium engine for builds with the cargo feature `chromium-engine` (Apple silicon).
#
#   scripts/chromium-runtime.sh sdk <folder>
#     Downloads the official engine archive, checks it against the SHA-256 in src/cef_store.rs and
#     unpacks it into the new <folder>. Building the feature needs that folder as CEF_PATH, and cmake
#     and ninja.
#
#   scripts/chromium-runtime.sh ninja <folder>
#     Puts a pinned, checked ninja into <folder>, for build machines that have none.
#
#   scripts/chromium-runtime.sh helpers <cozzle.app> <cozzle-chromium-helper>
#     Makes the engine's five helper apps in Contents/Frameworks. They are part of cozzle and are
#     signed with it, so this comes before signing.
#
#   scripts/chromium-runtime.sh place <cozzle.app> <sdk folder>
#     Puts the engine into a signed development app, as cozzle itself does with a downloaded one.
set -eu

fail() { echo "chromium-runtime: $*" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || fail "macOS only"
root=$(cd "$(dirname "$0")/.." && pwd)
framework="Chromium Embedded Framework.framework"
# The app's own constants, so that there is one place to change them.
constant() { sed -n "s/^const $1: &str = \"\(.*\)\";/\1/p" "$root/src/cef_store.rs"; }

sdk() {
  out=$1
  [ ! -e "$out" ] || fail "$out exists already"
  archive=$(constant ARCHIVE) sum=$(constant ARCHIVE_SHA256) host=$(constant HOST)
  [ -n "$archive" ] && [ -n "$sum" ] && [ -n "$host" ] || fail "no archive constants in src/cef_store.rs"
  mkdir -p "$out"
  url="https://$host/$(printf '%s' "$archive" | sed 's/+/%2B/g').tar.bz2"
  curl -fsS --proto =https --retry 3 -o "$out/engine.tar.bz2" "$url"
  echo "$sum  $out/engine.tar.bz2" | shasum -a 256 -c - >/dev/null || {
    rm -rf "$out"
    fail "the downloaded archive is not the expected one"
  }
  sha1=$(shasum -a 1 "$out/engine.tar.bz2" | cut -d ' ' -f 1)
  tar -xjf "$out/engine.tar.bz2" -C "$out" --strip-components 1
  rm "$out/engine.tar.bz2"
  # The layout the engine crate's build script expects.
  mv "$out/Release/$framework" "$out/"
  printf '{"type":"minimal","name":"%s.tar.bz2","sha1":"%s"}' "$archive" "$sha1" > "$out/archive.json"
}

ninja() {
  mkdir -p "$1"
  curl -fsSL --proto =https --retry 3 -o "$1/ninja.zip" \
    https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-mac.zip
  echo "c99048673aa765960a99cf10c6ddb9f1fad506099ff0a0e137ad8960a88f321b  $1/ninja.zip" \
    | shasum -a 256 -c - >/dev/null || { rm "$1/ninja.zip"; fail "the downloaded ninja is not the expected one"; }
  unzip -q "$1/ninja.zip" ninja -d "$1"
  rm "$1/ninja.zip"
}

helpers() {
  app=$1 helper=$2
  [ -x "$helper" ] || fail "no helper program at $helper"
  [ -f "$app/Contents/Info.plist" ] || fail "no app at $app"
  id=$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist").helper
  version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
  for kind in "" GPU Renderer Plugin Alerts; do
    name="cozzle Helper${kind:+ ($kind)}"
    bundle="$app/Contents/Frameworks/$name.app"
    mkdir -p "$bundle/Contents/MacOS"
    cp "$helper" "$bundle/Contents/MacOS/$name"
    kind_id=$(printf '%s' "$kind" | tr 'A-Z' 'a-z')
    cat > "$bundle/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id${kind_id:+.$kind_id}</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSUIElement</key><true/>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
</dict></plist>
EOF
    plutil -lint "$bundle/Contents/Info.plist" >/dev/null
  done
}

place() {
  app=$1 from=$2
  [ -d "$from/$framework" ] || fail "no engine in $from"
  [ -d "$app/Contents/Frameworks/cozzle Helper.app" ] || fail "$app was built without the feature"
  rm -rf "$app/Contents/Frameworks/$framework"
  # -c clones on APFS, so the copy takes no disk space there. The app checks the copy before it loads it.
  cp -Rc "$from/$framework" "$app/Contents/Frameworks/"
  xattr -dr com.apple.quarantine "$app/Contents/Frameworks/$framework" 2>/dev/null || true
}

usage="usage: $0 sdk <folder> | ninja <folder> | helpers <cozzle.app> <helper> | place <cozzle.app> <sdk folder>"
case "${1:-} $#" in
  "sdk 2") sdk "$2" ;;
  "ninja 2") ninja "$2" ;;
  "helpers 3") helpers "$2" "$3" ;;
  "place 3") place "$2" "$3" ;;
  *) fail "$usage" ;;
esac
