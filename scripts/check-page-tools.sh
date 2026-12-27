#!/bin/sh
# Runs `cozzle browser markdown|find|extract|changes` and `wait --stable` (src/page_reader.js) on a fixture page in
# real web engines, without the app, a window or stored data.
#
#   scripts/check-page-tools.sh [program of a Chromium-based browser]
#     macOS: the system web view, and the browser when one is given. Elsewhere: only the browser.
#     scripts/check-chromium.sh compares the commands in the app itself.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
browser=${1:-}
if [ "$(uname -s)" = Darwin ]; then
  # WebKit names its folders after the program, so it gets a test's name.
  swiftc -o "$tmp/cozzle-test-page-tools" "$root/tests/page_reader.swift"
  node "$root/tests/page_reader.js" webkit "$tmp/cozzle-test-page-tools"
fi
if [ -z "$browser" ]; then
  echo "check-page-tools: chromium skipped, no browser given" >&2
  exit 0
fi
node "$root/tests/page_reader.js" chromium "$browser"
