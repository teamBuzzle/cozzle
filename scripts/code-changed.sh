#!/bin/sh
# Prints `true` when the change from <base> to <head> can affect the build or its tests, else `false`.
# scripts/check-push.sh and .githooks/pre-push decide with it what to run on your machine. CI does not
# use it: every push and pull request runs every check there.
#
#   scripts/code-changed.sh <base> <head>
#
# Markdown under src/ is compiled in (src/agent_guide.md), so only top-level Markdown counts as docs.
set -eu
files=$(git diff --name-only "$1" "$2")
[ -n "$files" ] || { echo true; exit 0; }
if printf '%s\n' "$files" | grep -Ev '^(docs/|assets/screenshots/|packaging/winget/|\.claude/(rules|skills)/|[^/]+\.md$)' \
  | grep -Evq '^\.github/(ISSUE_TEMPLATE/|dependabot\.yml$|workflows/(badges|cflite_batch|cflite_pr|codeql|retry-runners|scorecard|upstream-watch|winget)\.yml$)'; then
  echo true
else
  echo false
fi
