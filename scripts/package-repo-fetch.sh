#!/bin/sh
# Fetches the packages the repository site is built from. Run by the publish workflow of
# teamBuzzle/cozzle-packages before scripts/package-repo.sh, in a step that has no signing secret.
#
#   scripts/package-repo-fetch.sh <new-dir>
#
# Downloads the .deb and .rpm files of the newest COZZLE_REPO_KEEP (default 2) releases that have
# them into <new-dir>, after checking each release's SHA256SUMS.txt signature (the update key in
# scripts/install.sh) and every file's checksum.
# Two releases keep the site well under the 1 GB limit of GitHub Pages.
# Needs gh (GH_TOKEN), openssl 3 and sha256sum.
set -eu

REPO=teamBuzzle/cozzle
keep=${COZZLE_REPO_KEEP:-2}

fail() { echo "package-repo-fetch: $*" >&2; exit 1; }

[ $# -eq 1 ] || fail "usage: package-repo-fetch.sh <new-dir>"
case $keep in *[!0-9]* | "" | 0) fail "COZZLE_REPO_KEEP must be a positive number" ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# One API call: published releases, newest first, that carry packages.
tags=$(gh api "repos/$REPO/releases?per_page=30" --jq "[.[] | select((.draft or .prerelease) | not)
  | select(any(.assets[]; .name | test(\"\\\\.(deb|rpm)\$\")))] | .[:$keep] | .[].tag_name") \
  || fail "could not list the releases"
[ -n "$tags" ] || fail "no release has .deb or .rpm files yet"

sed -n '/BEGIN PUBLIC KEY/,/END PUBLIC KEY/p' "$root/scripts/install.sh" > "$work/update-key.pem"
fetch() { # <tag>
  dir="$work/$1"
  gh release download "$1" -R "$REPO" -D "$dir" -p '*.deb' -p '*.rpm' -p SHA256SUMS.txt -p SHA256SUMS.txt.sig \
    || fail "could not download the files of $1"
  openssl pkeyutl -verify -pubin -inkey "$work/update-key.pem" -rawin \
    -in "$dir/SHA256SUMS.txt" -sigfile "$dir/SHA256SUMS.txt.sig" >/dev/null 2>&1 \
    || fail "$1: signature check of SHA256SUMS.txt failed"
  for file in "$dir"/*.deb "$dir"/*.rpm; do
    [ -f "$file" ] || continue
    # Exactly one line of the signed list must name this file, and its hash must match.
    grep -F -x "$(sha256sum "$file" | cut -d' ' -f1)  $(basename "$file")" "$dir/SHA256SUMS.txt" >/dev/null \
      || fail "$1: checksum mismatch for $(basename "$file")"
    cp "$file" "$out/"
  done
  echo "package-repo-fetch: $1 verified"
}
for tag in $tags; do
  case $tag in v[0-9]*) ;; *) fail "unexpected tag: $tag" ;; esac
  fetch "$tag"
done
