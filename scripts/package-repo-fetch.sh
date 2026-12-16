#!/bin/sh
# Fetches the packages the repository site is built from. Run by the publish workflow of
# teamBuzzle/cozzle-packages before scripts/package-repo.sh, in a step that has no signing secret.
#
#   scripts/package-repo-fetch.sh <new-dir>
#   scripts/package-repo-fetch.sh --newest    prints the highest version with packages, or nothing
#
# Downloads the .deb and .rpm files of the COZZLE_REPO_KEEP (default 2) highest versions that have
# them into <new-dir>, after checking each release's SHA256SUMS.txt signature (the update key in
# scripts/install.sh) and every file's checksum. The signature does not say which release the list is
# of, so a release must also have exactly the packages named after its tag's version, and the newest one
# must not be older than the one the repository serves now (its VERSION file). Writes the newest version,
# now verified, to <new-dir>/VERSION; the site serves that file as its own.
# Two releases keep the site well under the 1 GB limit of GitHub Pages.
# Needs gh (GH_TOKEN), curl, openssl 3 and sha256sum. COZZLE_REPO_URL: where the site is served.
# Tested by scripts/check-package-repo-fetch.sh.
set -eu

REPO=teamBuzzle/cozzle
keep=${COZZLE_REPO_KEEP:-2}
base=${COZZLE_REPO_URL:-https://teambuzzle.github.io/cozzle-packages}

fail() { echo "package-repo-fetch: $*" >&2; exit 1; }

[ $# -eq 1 ] || fail "usage: package-repo-fetch.sh <new-dir> | --newest"
case $keep in *[!0-9]* | "" | 0) fail "COZZLE_REPO_KEEP must be a positive number" ;; esac
root=$(cd "$(dirname "$0")/.." && pwd)

# One API call: published releases that carry packages, the highest version first. Only vX.Y.Z counts, and
# the date does not: a patch of an older line can be the newest release.
tags=$(gh api "repos/$REPO/releases?per_page=30" --jq "[.[] | select((.draft or .prerelease) | not)
  | select(any(.assets[]; .name | test(\"\\\\.(deb|rpm)\$\"))) | .tag_name
  | select(test(\"^v(0|[1-9][0-9]*)([.](0|[1-9][0-9]*)){2}\$\"))]
  | sort_by(.[1:] | split(\".\") | map(tonumber)) | reverse | .[:$keep] | .[]") \
  || fail "could not list the releases"
newest=$(printf '%s\n' "$tags" | head -n 1)
if [ "$1" = --newest ]; then echo "$newest"; exit 0; fi
[ -n "$tags" ] || fail "no release has .deb or .rpm files yet"

mkdir "$1"
out=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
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
  fetch "$tag"
done

# 404 is a repository without a first version. Any other failure stops here, because it could hide a newer one.
code=$(curl -sS --proto '=https' -o "$work/live" -w '%{http_code}' "${base%/}/VERSION") || fail "could not read ${base%/}/VERSION"
case $code in
  200)
    live=$(cat "$work/live")
    printf '%s' "$live" | tr '\n' ' ' | grep -Eqx 'v[0-9]+\.[0-9]+\.[0-9]+' || fail "unexpected version in the repository: $live"
    [ "$(printf '%s\n' "$live" "$newest" | sort -V | tail -n 1)" = "$newest" ] \
      || fail "the newest release $newest is older than $live in the repository"
    ;;
  404) ;;
  *) fail "${base%/}/VERSION answered $code" ;;
esac
echo "$newest" > "$out/VERSION"
