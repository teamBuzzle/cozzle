#!/bin/sh
# The checks CI would fail on, run before a push. Run it with the change committed or staged; it
# records the tree it passed, and .githooks/pre-push lets only such a tree through.
#
#   scripts/check-push.sh [--cross]    --cross: Clippy for Windows and Linux even if no Rust file changed
#
# Docs-only changes need no check. Windows and Linux run Clippy only (scripts/cross-cc.sh replaces
# their C compilers); their tests run in CI.
set -eu
cd "$(dirname "$0")/.."
root=$(pwd -P)
fail() { echo "check-push: $1" >&2; exit 1; }
cross=
[ "${1:-}" != --cross ] || cross=1

tree_is_clean() { git diff --quiet && [ -z "$(git ls-files --others --exclude-standard)" ]; }
tree_is_clean || fail "commit, stage or remove these first, so the checked files are the pushed ones:
$(git status --short | grep -v '^[MADRC]  ')"
tree=$(git write-tree)
passed=$(git rev-parse --path-format=absolute --git-common-dir)/check-push
[ ! -e "$passed/$tree" ] || { echo "check-push: this tree already passed"; exit 0; }
base=$(git merge-base HEAD origin/main)
changed=$(git diff --name-only --cached "$base")
changes() { printf '%s\n' "$changed" | grep -Eq "$1"; }

if changes '^\.github/workflows/'; then
  command -v actionlint > /dev/null || fail "actionlint is missing (brew install actionlint shellcheck)"
  echo "== actionlint"
  actionlint
fi
for file in $(printf '%s\n' "$changed" | grep -E '^(scripts/[^/]*\.sh|\.githooks/.*)$' || true); do
  [ ! -f "$file" ] || sh -n "$file"
done

if changes '^scripts/(check-)?package-repo-fetch\.sh$'; then scripts/check-package-repo-fetch.sh; fi
if changes '^scripts/(check-)?install\.sh$'; then scripts/check-install.sh; fi

if [ "$(scripts/code-changed.sh "$base" "$tree")" = true ]; then
  echo "== build directory"
  scripts/check-build-dir.sh
  # Each worktree has its own copy of cozzle's programs in the shared folder; keep them few.
  shared=${CARGO_HOME:-$HOME/.cargo}/build/cozzle
  [ ! -d "$shared" ] || scripts/prune-build-dir.py "$shared"
  export CARGO_INCREMENTAL=0
  free=$(df -Pk "$root" | awk 'NR == 2 { print int($4 / 1048576) }')
  [ "$free" -ge 8 ] || fail "only $free GB of disk left; run scripts/clean-dev.sh"
  # vendor/ is not a workspace member, so worktrees that share a build directory share its build.
  if changes '^vendor/'; then export CARGO_BUILD_BUILD_DIR="$root/target/vendor-build"; fi
  log=$(mktemp)
  trap 'rm -f "$log"' EXIT
  # Runs cargo so that it compiles this checkout's own code, and takes no result that did not.
  cargo_here() {
    echo "== cargo $*"
    find build.rs src tests -name '*.rs' -exec touch {} +
    status=0
    { cargo "$@" 2>&1 || echo "$?" > "$log.status"; } | tee "$log"
    if [ -e "$log.status" ]; then status=$(cat "$log.status"); rm -f "$log.status"; fi
    [ "$status" = 0 ] || fail "cargo $1 failed"
    grep -Eq "(Checking|Compiling) cozzle v[^ ]+ \\($root\\)" "$log" || fail "cargo $1 did not compile $root"
  }
  cargo_here clippy --release --locked --all-targets -- -D warnings
  if [ -n "$cross" ] || changes '^(src/|tests/|vendor/|build\.rs$|Cargo\.(toml|lock)$)'; then
    cc=$root/scripts/cross-cc.sh
    for target in x86_64-pc-windows-msvc x86_64-unknown-linux-gnu; do
      rustup target list --installed | grep -qx "$target" || rustup target add "$target"
      name=$(echo "$target" | tr - _)
      # DOCS_RS: the terminal engine and the GTK crates skip their native parts, as on docs.rs.
      # The dev profile, because a release build of gpui for Windows compiles its shaders there.
      export "CC_$name=$cc" "CXX_$name=$cc" "AR_$name=$cc" "RC_$name=$cc"
      # In a subshell: sh keeps a variable set for a function call, and the tests need the native parts.
      (
        export DOCS_RS=1 PKG_CONFIG="$cc" PKG_CONFIG_ALLOW_CROSS=1
        cargo_here clippy --locked --all-targets --target "$target" -- -D warnings
      )
    done
  fi
  if command -v cargo-nextest > /dev/null; then
    cargo_here nextest run --release --locked --no-fail-fast
  else
    cargo_here test --release --locked --no-fail-fast
  fi
fi

tree_is_clean && [ "$(git write-tree)" = "$tree" ] || fail "files changed while the checks ran; run it again"
mkdir -p "$passed"
: > "$passed/$tree"
echo "check-push: passed, ready to push"
