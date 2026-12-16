#!/bin/sh
# Fetches the packages the repository site is built from. Run by the publish workflow of
# teamBuzzle/cozzle-packages before scripts/package-repo.sh, in a step that has no signing secret.
#
#   scripts/package-repo-fetch.sh <new-dir>
#
# Downloads the .deb and .rpm files of the newest COZZLE_REPO_KEEP (default 2) releases that have
# them into <new-dir>, after checking each release's SHA256SUMS.txt signature (the update key in
# scripts/install.sh) and every file's checksum. The signature does not say which release the list is
# of, so a release must also have exactly the packages named after its tag's version, and the newest one
# must not be older than the one the repository serves now (its VERSION file).
# Two releases keep the site well under the 1 GB limit of GitHub Pages.
# Needs gh (GH_TOKEN), curl, openssl 3 and sha256sum. COZZLE_REPO_URL: where the site is served.
# Tested by scripts/check-package-repo-fetch.sh.
set -eu

REPO=teamBuzzle/cozzle
keep=${COZZLE_REPO_KEEP:-2}
base=${COZZLE_REPO_URL:-https://teambuzzle.github.io/cozzle-packages}

fail() { echo "package-repo-fetch: $*" >&2; exit 1; }

[ $# -eq 1 ] || fail "usage: package-repo-fetch.sh <new-dir>"
case $keep in *[!0-9]* | "" | 0) fail "COZZLE_REPO_KEEP must be a positive number" ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
check_tag() { printf '%s\n' "$1" | grep -Eqx 'v[0-9]+\.[0-9]+\.[0-9]+' || fail "unexpected version: $1"; }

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
  version=${1#v}
  printf '%s\n' "cozzle-$version-1.aarch64.rpm" "cozzle-$version-1.x86_64.rpm" \
    "cozzle_$version-1_amd64.deb" "cozzle_$version-1_arm64.deb" > "$work/expected"
  # Once each, in the signed list and among the files.
  sed 's/^[0-9a-f]*  //' "$dir/SHA256SUMS.txt" | grep -E '\.(deb|rpm)$' | LC_ALL=C sort | cmp -s - "$work/expected" \
    || fail "$1: the signed list does not name exactly the packages of $version"
  (cd "$dir" && ls) | grep -E '\.(deb|rpm)$' | LC_ALL=C sort | cmp -s - "$work/expected" \
    || fail "$1: the release does not have exactly the packages of $version"
  while read -r name; do
    grep -F -x "$(sha256sum "$dir/$name" | cut -d' ' -f1)  $name" "$dir/SHA256SUMS.txt" >/dev/null \
      || fail "$1: checksum mismatch for $name"
    cp "$dir/$name" "$out/"
  done < "$work/expected"
  echo "package-repo-fetch: $1 verified"
}
for tag in $tags; do
  check_tag "$tag"
  fetch "$tag"
done

# 404 is a repository without a first version. Any other failure stops here, because it could hide a newer one.
code=$(curl -sS --proto '=https' -o "$work/live" -w '%{http_code}' "${base%/}/VERSION") || fail "could not read ${base%/}/VERSION"
case $code in
  200)
    live=$(cat "$work/live")
    check_tag "$live"
    newest=$(printf '%s\n' "$tags" | sort -V | tail -n 1)
    [ "$(printf '%s\n' "$live" "$newest" | sort -V | tail -n 1)" = "$newest" ] \
      || fail "the newest release $newest is older than $live in the repository"
    ;;
  404) ;;
  *) fail "${base%/}/VERSION answered $code" ;;
esac
