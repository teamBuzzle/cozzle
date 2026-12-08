#!/bin/sh
# Writes the release version into Cargo.toml and Cargo.lock. A release is a vX.Y.Z tag on a main
# commit, with no version commit, so the version on main stays at an older placeholder and a build
# from a tag must set it first: env!("CARGO_PKG_VERSION") (the updater, crash reports, the macOS
# Info.plist, `cozzle --version`) and the SBOM read it.
#
#   scripts/set-version.sh [VERSION]   # VERSION as 1.2.3 or v1.2.3
#
# Without VERSION it takes the release tag on HEAD (the highest, if a forced release tagged the same
# commit twice) and does nothing when HEAD has none, so scripts/build-release.sh runs it on every
# checkout and a rebuild from a tag matches the release.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
version=${1:-}
if [ -z "$version" ]; then
  version=$(git -C "$root" tag --points-at HEAD --list 'v[0-9]*' --sort=-v:refname 2>/dev/null | head -n 1)
  [ -n "$version" ] || exit 0
fi
version=${version#v}
if ! printf '%s\n' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+'; then
  echo "set-version.sh: not a release version: $version" >&2
  exit 1
fi
perl -0pi -e "s/^version = \"[^\"]+\"/version = \"$version\"/m" "$root/Cargo.toml"
perl -0pi -e "s/(name = \"cozzle\"\r?\nversion = )\"[^\"]+\"/\${1}\"$version\"/" "$root/Cargo.lock"
# A missed pattern would build the old version, or fail later at `cargo build --locked`.
if ! grep -q "^version = \"$version\"" "$root/Cargo.toml" ||
  ! perl -0ne "exit !/name = \"cozzle\"\r?\nversion = \"\Q$version\E\"/" "$root/Cargo.lock"; then
  echo "set-version.sh: could not set $version in Cargo.toml and Cargo.lock" >&2
  exit 1
fi
