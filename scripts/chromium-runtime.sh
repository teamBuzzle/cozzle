#!/bin/sh
# Puts the optional Chromium engine into a development cozzle.app (macOS). Releases do not have it.
#
#   scripts/chromium-runtime.sh <cozzle.app> <cozzle-chromium-helper> <engine folder>
#     Copies "Chromium Embedded Framework.framework" from <engine folder> into the app's
#     Contents/Frameworks and makes the five helper apps next to it. The app must be signed already:
#     the copies break its resource seal, so signing after this would have to sign them too.
#
# Building the feature needs cmake, ninja and the engine's "minimal" distribution in CEF_PATH:
#   CEF_PATH=<folder> cargo build --features chromium-engine --bins
# Then start the app with COZZLE_CHROMIUM=1 and new browser tabs use the engine.
set -eu

fail() { echo "chromium-runtime: $*" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || fail "macOS only"
[ $# -eq 3 ] || fail "usage: $0 <cozzle.app> <cozzle-chromium-helper> <engine folder>"
app=$1 helper=$2
framework="$3/Chromium Embedded Framework.framework"
root=$(cd "$(dirname "$0")/.." && pwd)

# The version is in src/cef_runtime.rs; the app refuses any other one.
wanted=$(sed -n 's/^pub const VERSION: &str = "\(.*\)";/\1/p' "$root/src/cef_runtime.rs")
[ -n "$wanted" ] || fail "no VERSION in src/cef_runtime.rs"
found=$(plutil -extract CFBundleShortVersionString raw "$framework/Resources/Info.plist") ||
  fail "no engine in $3"
case $found in
  "$wanted" | "$wanted".*) ;;
  *) fail "the engine is $found, but cozzle needs $wanted" ;;
esac
# The two libraries that run unsandboxed code. From the official arm64 "minimal" archive of $wanted.
(cd "$framework" && shasum -a 256 -c - >/dev/null) <<EOF || fail "the engine in $3 is not the official one"
0c76c801e971a114e70e2aad43f545c7ed0eddf34edd0b9a6f8761e22368404c  Chromium Embedded Framework
e950cfd30c3988a3ec15c726ba1a719f61cf59735657c44d32973e864996a2b9  Libraries/libcef_sandbox.dylib
EOF
[ -x "$helper" ] || fail "no helper program at $helper"
[ -f "$app/Contents/Info.plist" ] || fail "no app at $app"
codesign -dv "$app" 2>/dev/null || fail "sign $app first (scripts/bundle-dev.sh does)"

frameworks="$app/Contents/Frameworks"
rm -rf "$frameworks"
mkdir -p "$frameworks"
# -c clones on APFS, so the copy takes no disk space there. A clone keeps the quarantine mark, with
# which macOS refuses to load the engine; the check above is the trust decision here.
cp -Rc "$framework" "$frameworks/"
xattr -dr com.apple.quarantine "$frameworks" 2>/dev/null || true

id=$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist").helper
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
for kind in "" GPU Renderer Plugin Alerts; do
  name="cozzle Helper${kind:+ ($kind)}"
  bundle="$frameworks/$name.app"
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
  codesign --force --sign - "$bundle"
done
echo "$frameworks"
